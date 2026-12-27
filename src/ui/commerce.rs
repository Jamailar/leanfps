use super::*;
use crate::{
    license::now_secs,
    shop::{self, Account, Offer, Pending, Reply},
};
use std::sync::mpsc::Receiver;
const WEEK: u64 = 7 * 86400;
#[derive(Default, Clone, Copy, PartialEq)]
pub(super) enum Panel {
    #[default]
    None,
    Plans,
    Account,
    Trial,
    Weekly,
    Success,
}
#[derive(Default)]
pub(super) struct Commerce {
    pub panel: Panel,
    offers: Vec<Offer>,
    family: bool,
    email: String,
    code: String,
    sent: bool,
    account: Option<Account>,
    job: Option<Receiver<Result<Reply, String>>>,
    polling: bool,
    pub pending: Option<Pending>,
    next: Option<Instant>,
    message: String,
    confirm: Option<(String, String)>,
    dismiss: bool,
    start: Option<Instant>,
    source: &'static str,
    pub defer_sync: bool,
    pub intro: Option<Instant>,
    pub report: Option<Instant>,
    pub pending_noted: bool,
}
impl Commerce {
    pub fn load() -> Self {
        Self {
            pending: Pending::load(),
            ..Default::default()
        }
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn animate(ui: &mut Ui, at: Option<Instant>) -> f32 {
        let t = at.map(|v| v.elapsed().as_secs_f32() / 0.7).unwrap_or(1.).min(1.);
        if t < 1. {
            ui.ctx().request_repaint();
        }
        1. - (1. - t).powi(3)
    }
    fn show(&mut self, p: Panel) {
        self.panel = p;
        self.start = Some(Instant::now());
        self.dismiss = false;
        self.confirm = None;
    }
}
fn due(c: &Config, now: u64, earliest: Option<u64>, recent: bool) -> Panel {
    if c.no_prompts || c.pro {
        return Panel::None;
    }
    if c.sessions_played > c.trial_seen && c.trial_last > 0 {
        return Panel::Trial;
    }
    if recent
        && c.tier() == Tier::Free
        && earliest.is_some_and(|t| now.saturating_sub(t) >= WEEK)
        && now.saturating_sub(c.weekly_seen) >= WEEK
    {
        return Panel::Weekly;
    }
    Panel::None
}
impl App {
    pub(super) fn track(&self, name: &'static str) {
        self.config.lock().unwrap().event(name)
    }
    fn shop_job(&mut self, job: impl FnOnce(&Licenses) -> Result<Reply, String> + Send + 'static) {
        if self.shop.busy() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let l = self.licenses.clone();
        if !self.shop.polling {
            self.shop.message.clear();
        }
        self.shop.job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(job(&l));
        });
    }
    pub(super) fn plans(&mut self, source: &'static str) {
        self.track("upgrade-click");
        self.track(source);
        self.shop.source = source;
        self.shop.show(Panel::Plans);
        if self.shop.pending.is_none() && !self.shop.busy() {
            self.shop.offers.clear();
            self.shop_job(|_| shop::catalog());
        }
    }
    fn refresh_account(&mut self, remove: Option<(String, String)>) {
        if let Some(a) = &self.shop.account {
            let token = a.auth();
            self.shop_job(move |_| shop::devices(token, remove));
        }
    }
    pub(super) fn shopping(&mut self, ctx: &egui::Context) {
        if self.shop.defer_sync && self.shared.lock().unwrap().session.is_none() {
            self.shop.defer_sync = false;
            if let Err(e) = self.sync() {
                self.notify(e, false);
            }
        }
        if let Some(rx) = &self.shop.job {
            ctx.request_repaint_after(Duration::from_millis(250));
            let res = match rx.try_recv() {
                Ok(r) => r,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                _ => Err("Could not confirm the result. Check your email.".into()),
            };
            self.shop.job = None;
            let polling = std::mem::take(&mut self.shop.polling);
            match res {
                Err(msg) => {
                    if !polling {
                        self.track("store-error");
                    }
                    let paid = msg.starts_with("Payment confirmed");
                    if polling && self.shop.message!=msg {self.track(if paid{"activation-error"}else{"order-check-error"});}
                    if paid {
                        self.payment_received();
                    }
                    self.shop.message = msg;
                    if polling {
                        self.shop.next = Some(Instant::now() + Duration::from_secs(if paid { 180 } else { 30 }));
                    }
                }
                Ok(Reply::Catalog(offers)) => {
                    self.shop.offers = offers;
                    self.track("plans-ready");
                }
                Ok(Reply::Started(p)) => {
                    self.track("desktop-checkout-start");
                    self.track(attribution(&p.source, false));
                    self.track(if p.family { "checkout-family" } else { "checkout-pro" });
                    self.shop.next = Some(Instant::now() + Duration::from_secs(3));
                    if self.shop.panel == Panel::Plans && !self.shared.lock().unwrap().session.is_some() {
                        self.open_payment(&p.url);
                    }
                    self.shop.pending = Some(p);
                }
                Ok(Reply::Waiting(paid)) => {
                    if paid {
                        self.payment_received();
                    }
                    let age = self
                        .shop
                        .pending
                        .as_ref()
                        .map(|p| now_secs().saturating_sub(p.created))
                        .unwrap_or(0);
                    self.shop.next = Some(
                        Instant::now()
                            + Duration::from_secs(if age < 300 {
                                5
                            } else if age < 1800 {
                                30
                            } else {
                                180
                            }),
                    );
                }
                Ok(Reply::Closed(reason)) => {
                    self.track(reason);
                    self.track("desktop-checkout-closed");
                    Pending::clear();
                    self.shop.pending = None;
                    self.shop.message = "Order tracking ended. If charged, use the key in your email before buying again.".into();
                }
                Ok(Reply::Active(state)) => {
                    if let Some(p) = &self.shop.pending {
                        self.track(attribution(&p.source, true));
                    }
                    self.track(if polling { "auto-activated" } else { "account-activated" });
                    self.track("activated");
                    self.shop.pending = None;
                    Pending::clear();
                    self.activation = None;
                    self.set_license(state);
                    self.shop.show(Panel::Success);
                }
                Ok(Reply::Sent) => {
                    self.shop.sent = true;
                    self.shop.message = "Check your inbox for the code.".into();
                }
                Ok(Reply::Login(a)) => {
                    self.shop.email = a.email.clone();
                    self.shop.code.clear();
                    self.shop.account = Some(a);
                    self.refresh_account(None);
                }
                Ok(Reply::Devices(items)) => {
                    if let Some(a) = &mut self.shop.account {
                        a.items = items;
                    }
                }
                Ok(Reply::SignedOut) => {
                    self.shop.sent = false;
                    self.shop.email.clear();
                    self.shop.code.clear();
                }
            }
        }
        if self.shop.busy() {
            return;
        }
        if let Some(p) = self.shop.pending.clone() {
            if self.license.is_pro() {
                self.shop.pending = None;
                Pending::clear();
                return;
            }
            if self.activation.is_none() && self.shop.next.is_none_or(|t| Instant::now() >= t) {
                self.shop.polling = true;
                self.shop_job(move |l| shop::poll(p, l));
                ctx.request_repaint_after(Duration::from_millis(250));
            }
            ctx.request_repaint_after(Duration::from_secs(2));
        }
    }
    pub(super) fn commerce_settings(&mut self, ui: &mut Ui, cfg: &Config) {
        if ghost_button(
            ui,
            if self.shop.account.is_some() {
                "Account & devices"
            } else {
                "Sign in with email · optional"
            },
        )
        .clicked()
        {
            self.shop.show(Panel::Account);
        }
        let mut tips = !cfg.no_prompts;
        if check(ui, &mut tips, "Show trial reminders and weekly summaries").clicked() {
            let mut c = self.config.lock().unwrap();
            c.no_prompts = !tips;
            if !tips {
                c.trial_seen = c.sessions_played;
            }
            drop(c);
            self.save_config();
        }
        ui.separator();
    }
    pub(super) fn storefront(&mut self, ctx: &egui::Context, playing: bool) {
        if self.activation.is_some() {
            return;
        }
        let cfg = self.config.lock().unwrap().clone();
        if self.shop.panel == Panel::None
            && !playing
            && ctx.input(|i| i.focused)
            && self.shop.pending.is_none()
            && matches!(self.reports.test, Test::Idle)
        {
            let now = now_secs();
            let panel = {
                let sh = self.shared.lock().unwrap();
                due(
                    &cfg,
                    now,
                    sh.history.first().map(|r| r.started),
                    sh.history.last().is_some_and(|r| now.saturating_sub(r.started) <= WEEK),
                )
            };
            if panel != Panel::None {
                self.shop.show(panel);
                self.track(if panel == Panel::Weekly {
                    "weekly-view"
                } else {
                    match cfg.sessions_played {
                        1 => "trial-one-view",
                        2 => "trial-two-view",
                        _ => "trial-three-view",
                    }
                });
            }
        }
        let panel = self.shop.panel;
        if panel == Panel::None || playing && matches!(panel, Panel::Trial | Panel::Weekly | Panel::Success) {
            return;
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("lean-store")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 50.).clamp(240., 344.));
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 58.).max(180.))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    match panel {
                        Panel::Plans => self.plan_body(ui),
                        Panel::Account => self.account_body(ui),
                        Panel::Success => {
                            let t = Commerce::animate(ui, self.shop.start);
                            ui.add(egui::ProgressBar::new(t));
                            ui.heading("✓  Pro is active");
                            if let Some(p) = self.license.payload() {
                                ui.label(format!("{} · {} PCs · {}", p.plan_name, p.seats, p.email_hint));
                            }
                            ui.label("This PC is ready. Your key is also in your purchase email.");
                        }
                        Panel::Trial | Panel::Weekly => self.summary_body(ui, &cfg, panel),
                        Panel::None => {}
                    }
                    if self.shop.busy() && !self.shop.polling {
                        ui.spinner();
                        ctx.request_repaint_after(Duration::from_millis(200));
                    }
                    if !self.shop.message.is_empty() && matches!(panel, Panel::Account | Panel::Plans) {
                        ui.label(&self.shop.message);
                    }
                    ui.add_space(8.);
                    let label = match panel {
                        Panel::Trial if cfg.sessions_played == 3 => "Continue with Free",
                        Panel::Trial => "Continue trial",
                        Panel::Success => "Done",
                        _ => "Close",
                    };
                    if ghost_button(ui, label).clicked() {
                        close = true;
                    }
                });
        });
        if close || modal.should_close() {
            self.shop.panel = Panel::None;
        }
        if self.shop.panel != panel && matches!(panel, Panel::Trial | Panel::Weekly) {
            let mut c = self.config.lock().unwrap();
            c.trial_seen = c.sessions_played;
            c.weekly_seen = now_secs();
            drop(c);
            self.save_config();
        }
    }
    fn open_payment(&mut self,url:&str){
        #[cfg(windows)]
        let opened=crate::platform::win::launch_url(url);
        #[cfg(not(windows))]
        let opened={open_url(url);true};
        self.track(if opened{"checkout-browser-requested"}else{"checkout-browser-failed"});
        if !opened{self.shop.message="Browser could not open. Check your default browser and use Continue in Stripe to retry this order.".into();}
    }
    fn payment_received(&mut self) {
        if let Some(p) = &mut self.shop.pending {
            if !p.paid {
                p.paid = true;
                let _ = p.save();
                self.track("payment-received");
            }
        }
    }
    fn plan_body(&mut self, ui: &mut Ui) {
        if let Some(p) = self.shop.pending.clone() {
            ui.heading(if p.paid { "Payment confirmed" } else { "Complete your purchase" });
            ui.label(format!("{} · {}", if p.family { "Pro Family" } else { "Pro" }, p.email));
            if p.paid {
                ui.label("Waiting for activation. Do not pay again. You can close this panel.");
            } else {
                ui.label(
                "Complete payment in Stripe. LeanFPS checks the order and activates this PC automatically. You can close this panel.",
            );
            }
            if !p.paid {
                ui.small("Payment methods depend on your region. If charged, check your inbox before trying again. Support: contact@leanfps.com");
            }
            if !p.paid
                && !self.shop.message.starts_with("Payment confirmed")
                && p.valid()
                && primary_button(ui, "Continue in Stripe ↗").clicked()
            {
                self.track("checkout-resume");
                self.open_payment(&p.url);
            }
            if ui.add_enabled(!self.shop.busy(), egui::Button::new("Check payment now")).clicked() {
                self.shop.next = None;
            }
            if ui.link("I have a key").clicked() && !self.shop.busy() {
                self.shop.panel = Panel::None;
                self.activation = Some(Activation {
                    email: p.email,
                    ..Default::default()
                });
            }
            if !self.shop.dismiss {
                if ui.link("Stop tracking this order").clicked() {
                    self.shop.dismiss = true
                }
            } else {
                ui.small("This does not cancel a payment. If you pay later, use your emailed key.");
                if ui
                    .add_enabled(!self.shop.busy(), egui::Button::new("Stop automatic activation"))
                    .clicked()
                {
                    Pending::clear();
                    self.shop.pending = None;
                    self.shop.panel = Panel::None;
                    self.track("checkout-abandoned");
                }
            }
            return;
        }
        ui.heading("Choose your plan");
        ui.label("One payment · No renewal · 14-day refund");
        ui.small("Game presets, adaptive cloud limits, background controls and laptop protection.");
        ui.add_space(8.);
        for o in self.shop.offers.clone() {
            let name = if o.family { "Pro Family" } else { "Pro" };
            if ui
                .add_enabled(
                    !self.shop.busy(),
                    egui::Button::new(format!("{name}     {} PCs     {}", o.seats, o.price))
                        .selected(self.shop.family == o.family)
                        .min_size(Vec2::new(ui.available_width(), 38.)),
                )
                .clicked()
            {
                self.shop.family = o.family;
                self.track(if o.family { "select-family" } else { "select-pro" });
            }
        }
        ui.add_space(8.);
        ui.label("Email for your license key");
        if self.shop.account.is_some() {
            ui.label(&self.shop.email);
        } else {
            ui.add(
                egui::TextEdit::singleline(&mut self.shop.email)
                    .hint_text("you@example.com")
                    .desired_width(f32::INFINITY),
            );
        }
        ui.small("Stripe opens in your browser. After payment, LeanFPS sends this PC’s device details to activate it.");
        if let Some(o) = self.shop.offers.iter().find(|o| o.family == self.shop.family).cloned() {
            if !self.shop.busy() && primary_button(ui, &format!("Continue to Stripe · {}", o.price)).clicked() {
                self.track("desktop-checkout-submit");
                let email = self.shop.email.clone();
                let auth = self.shop.account.as_ref().map(Account::auth).unwrap_or_default();
                let source = self.shop.source;
                self.shop_job(move |_| shop::buy(o, email, auth, source));
            }
        } else if !self.shop.busy() && ui.button("Reload plans").clicked() {
            self.shop_job(|_| shop::catalog());
        }
        if !self.shop.busy() {
            if ui
                .link(if self.shop.account.is_none() {
                    "Optional · sign in with email"
                } else {
                    "Account and devices"
                })
                .clicked()
            {
                self.shop.show(Panel::Account);
            }
            if ui.link("Buy on the website instead · manual activation ↗").clicked() {
                open_url(crate::license::BUY_URL);
            }
        }
    }
    fn account_body(&mut self, ui: &mut Ui) {
        ui.heading("Account & devices");
        if let Some(a) = &self.shop.account {
            let token = a.auth();
            let email = a.email.clone();
            let items = a.items.clone();
            ui.label(&email);
            if items.is_empty() {
                ui.small("No linked licenses loaded. Guest purchases can be activated with Enter key.");
            }
            for item in items {
                ui.separator();
                ui.strong(format!(
                    "{} · {} / {} PCs",
                    item["plan"]["name"].as_str().unwrap_or("License"),
                    item["seats_used"],
                    item["seats"]
                ));
                if let Some(k) = item["license_key"]
                    .as_str()
                    .filter(|_| item["status"] == "active" && !self.license.is_pro() && self.shop.pending.is_none())
                {
                    if !self.shop.busy() && ui.button("Activate this PC").clicked() {
                        let (k, e) = (k.to_owned(), email.clone());
                        self.shop_job(move |l| shop::activate(l, &k, &e));
                    }
                }
                for d in item["devices"].as_array().into_iter().flatten().filter(|d| d["status"] == "active") {
                    let pair = (
                        item["id"].as_str().unwrap_or_default().to_string(),
                        d["id"].as_str().unwrap_or_default().to_string(),
                    );
                    let confirm = self.shop.confirm.as_ref() == Some(&pair);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(d["device_name"].as_str().unwrap_or("Windows PC"));
                        if !self.shop.busy() && ui.small_button(if confirm { "Confirm removal" } else { "Remove" }).clicked() {
                            if confirm {
                                self.shop.confirm = None;
                                self.refresh_account(Some(pair));
                            } else {
                                self.shop.confirm = Some(pair);
                            }
                        }
                    });
                }
            }
            if !self.shop.busy() {
                if ui.button("Refresh linked licenses").clicked() {
                    self.refresh_account(None);
                }
                if ui.link("Sign out").clicked() {
                    self.shop.account = None;
                    self.shop_job(move |_| shop::logout(token));
                }
            }
        } else {
            ui.small("Sign in for this session to recover linked purchases. No password required.");
            ui.text_edit_singleline(&mut self.shop.email);
            let e = self.shop.email.clone();
            if !self.shop.busy() && ui.button("Send email code").clicked() {
                self.shop_job(move |_| shop::send(e));
            }
            if self.shop.sent {
                ui.label("Email code");
                ui.text_edit_singleline(&mut self.shop.code);
                let (e, c) = (self.shop.email.clone(), self.shop.code.clone());
                if !self.shop.busy() && primary_button(ui, "Sign in").clicked() {
                    self.shop_job(move |_| shop::login(e, c));
                }
            }
        }
        if !self.license.is_pro() && !self.shop.busy() && ui.link("View plans").clicked() {
            self.plans("from-account");
        }
    }
    fn summary_body(&mut self, ui: &mut Ui, cfg: &Config, panel: Panel) {
        let week = panel == Panel::Weekly;
        let n = cfg.sessions_played;
        ui.heading(if week {
            "Your last 7 days"
        } else {
            match n {
                1 => "Your first Pro session",
                2 => "One Pro session left",
                _ => "Your Pro trial is complete",
            }
        });
        let t = Commerce::animate(ui, self.shop.start);
        let history = self.shared.lock().unwrap().history.clone();
        if week {
            let rows: Vec<_> = history.iter().filter(|r| now_secs().saturating_sub(r.started) <= WEEK).collect();
            ui.label(format!(
                "{} measured sessions · {:.0} minutes · {} stutters",
                rows.len(),
                rows.iter().map(|r| r.minutes).sum::<f64>(),
                rows.iter().map(|r| r.stutters).sum::<u64>()
            ));
        } else {
            ui.add(egui::ProgressBar::new(t * (n as f32 / 3.)).text(format!("{n} of 3 sessions")));
            ui.label(format!(
                "{:.0} measured trial minutes · {} recorded changes",
                cfg.trial_minutes, cfg.trial_actions
            ));
        }
        let r = if week {
            history.last()
        } else {
            history.iter().find(|r| r.started == cfg.trial_last)
        };
        if let Some(r) = r {
            ui.strong(&r.name);
            ui.label(format!(
                "{:.0} avg FPS · {:.0} 1% low · {} stutters",
                r.avg_fps,
                r.low1_fps,
                r.stutters
            ));
            if let Some(b) = r.reference(&history) {
                super::reports::compare_runs(ui, b, r);
            } else {
                ui.small("No matching baseline. Repeat one scene with optimization off and on.");
                if ui.button("Set up a comparison").clicked(){
                    self.reports.tab=1;
                    self.shop.panel=Panel::None;
                    self.track("comparison-intent");
                }
            }
        }
        ui.label("Keep game presets, background controls and adaptive upload limits. Free measurements stay available.");
        if primary_button(ui, "Compare plans · from $19 once").clicked() {
            self.plans(if week {
                "from-weekly"
            } else {
                match n {
                    1 => "from-trial-one",
                    2 => "from-trial-two",
                    _ => "from-trial-three",
                }
            });
        }
        if ui.link("Turn off these reminders").clicked() {
            self.config.lock().unwrap().no_prompts = true;
            self.shop.panel = Panel::None;
        }
    }
}
#[test]
fn summary_frequency() {
    let mut cfg = Config {
        sessions_played: 3,
        trial_last: 5,
        ..Default::default()
    };
    assert!(due(&cfg, 2 * WEEK, Some(1), true) == Panel::Trial);
    cfg.trial_seen = 3;
    assert!(due(&cfg, 2 * WEEK, Some(1), true) == Panel::Weekly);
    cfg.weekly_seen = 2 * WEEK;
    assert!(due(&cfg, 2 * WEEK + 1, Some(1), true) == Panel::None);
    cfg.no_prompts = true;
    assert!(due(&cfg, 5 * WEEK, Some(1), true) == Panel::None);
}

fn attribution(source: &str, active: bool) -> &'static str {
    match (source, active) {
        ("from-trial-one", true) => "activated-trial-one",
        ("from-trial-one", false) => "order-trial-one",
        ("from-trial-two", true) => "activated-trial-two",
        ("from-trial-two", false) => "order-trial-two",
        ("from-trial-three", true) => "activated-trial-three",
        ("from-trial-three", false) => "order-trial-three",
        ("from-weekly", true) => "activated-weekly",
        ("from-weekly", false) => "order-weekly",
        ("from-summary", true) => "activated-summary",
        ("from-summary", false) => "order-summary",
        ("from-locked", true) => "activated-locked",
        ("from-locked", false) => "order-locked",
        ("from-game", true) => "activated-game",
        ("from-game", false) => "order-game",
        ("from-network", true) => "activated-network",
        ("from-network", false) => "order-network",
        ("from-footer", true) => "activated-footer",
        ("from-footer", false) => "order-footer",
        ("from-account", true) => "activated-account",
        ("from-account", false) => "order-account",
        ("from-home", true) => "activated-home",
        ("from-home", false) => "order-home",
        ("from-key", true) => "activated-key",
        ("from-key", false) => "order-key",
        _ => "store-other",
    }
}
