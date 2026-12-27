//! Guest checkout. The browser never receives the status token. A fulfilled
//! order still needs normal server activation and local license verification.
use crate::license::{self, Licenses, State};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
type Res<T> = Result<T, String>;
#[derive(Clone)]
pub struct Offer {
    pub family: bool,
    pub id: String,
    pub method: String,
    pub seats: u32,
    pub price: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Pending {
    pub source: String,
    #[serde(default)]
    pub paid: bool,
    no: String,
    token: String,
    pub url: String,
    pub email: String,
    pub created: u64,
    pub family: bool,
}
pub struct Account {
    pub email: String,
    token: String,
    pub items: Vec<Value>,
}
pub enum Reply {
    Catalog(Vec<Offer>),
    Started(Pending),
    Waiting(bool),
    Closed(&'static str),
    Active(State),
    Sent,
    Login(Account),
    SignedOut,
    Devices(Vec<Value>),
}
fn field(v: &Value, k: &str) -> Res<String> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .map(String::from)
        .ok_or_else(|| "Incomplete response. Please retry.".to_string())
}
fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() < 200 && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}
fn stripe(s: &str) -> bool {
    s.starts_with("https://checkout.stripe.com/") && s.len() < 16384 && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}
fn api(route: &str, body: Option<Value>, header: &str) -> Res<Value> {
    #[cfg(windows)]
    {
        let (status, text) = crate::platform::win::gateway_request(
            if body.is_some() { "POST" } else { "GET" },
            &format!("{}/{route}", license::API_BASE),
            &body.map(|b| b.to_string()).unwrap_or_default(),
            header,
        )
        .map_err(|_| "Connection interrupted. Check your email before retrying a purchase.".to_string())?;
        if !(200..300).contains(&status) {
            return Err(match status {
                401 | 403 => "Sign in again or check your code.",
                429 => "Too many requests. Try again in a minute.",
                _ => "Request not confirmed. Check your email before starting another order.",
            }
            .into());
        }
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).map_err(|_| "Invalid server response".into())
    }
    #[cfg(not(windows))]
    {
        let _ = (route, body, header);
        Err("Checkout requires Windows.".into())
    }
}
fn parse_catalog(v: &Value) -> Res<Vec<Offer>> {
    let method = v["payment_methods"]
        .as_array()
        .and_then(|a| a.iter().find(|m| m["provider_type"] == "STRIPE" && m["checkout_type"] == "HOSTED"))
        .ok_or("Card payments unavailable")?;
    let method = field(method, "payment_method_id")?;
    let mut result = vec![];
    for o in v["offers"].as_array().ok_or("Store unavailable")? {
        let p = &o["plan"];
        if o["kind"] != "new" || o["currency"] != "USD" {
            continue;
        }
        let family = match p["code"].as_str() {
            Some("pro") if p["seats"] == 3 => false,
            Some("family") if p["seats"] == 10 => true,
            _ => continue,
        };
        let price = field(o, "amount")?;
        if !price.parse::<f64>().is_ok_and(|n| n.is_finite() && n > 0.) {
            continue;
        }
        result.push(Offer {
            family,
            id: field(o, "id")?,
            method: method.clone(),
            seats: if family { 10 } else { 3 },
            price: format!("${}", price.trim_end_matches(".00")),
        });
    }
    if result.is_empty() {
        return Err("No plans available. Try the website.".into());
    }
    result.sort_by_key(|o| o.family);
    Ok(result)
}
pub fn catalog() -> Res<Reply> {
    parse_catalog(&api("licenses/catalog", None, "")?).map(Reply::Catalog)
}
fn bearer(token: &str) -> String {
    if token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {token}")
    }
}
pub fn buy(offer: Offer, email: String, auth: String, source: &str) -> Res<Reply> {
    let email = email.trim().to_lowercase();
    if !email
        .split_once('@')
        .is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@'))
        || email.chars().any(char::is_whitespace)
    {
        return Err("Enter your purchase email.".into());
    }
    let fresh = parse_catalog(&api("licenses/catalog", None, "")?)?;
    if !fresh
        .iter()
        .any(|f| f.id == offer.id && f.method == offer.method && f.price == offer.price && f.family == offer.family)
    {
        return Err("Offer changed. Close and reopen plans.".into());
    }
    let v = api(
        "licenses/checkout",
        Some(json!({"offer_id":offer.id,"email":email,"provider_type":"STRIPE","payment_method_id":offer.method})),
        &bearer(&auth),
    )?;
    let p = Pending {
        paid: false,
        source: source.into(),
        no: field(&v, "out_trade_no")?,
        token: field(&v, "status_token")?,
        url: field(&v, "checkout_url")?,
        created: license::now_secs(),
        family: offer.family,
        email,
    };
    if !p.valid() {
        return Err("Unexpected checkout. Do not pay. Check your email.".into());
    }
    p.save()?;
    Ok(Reply::Started(p))
}
enum Decision {
    Wait,
    Closed,
    Activate(String),
}
fn decision(p: &Pending, v: &Value) -> Res<Decision> {
    if v["fulfillment_status"] == "fulfilled" {
        if v["license"]["plan"]["code"] != (if p.family { "family" } else { "pro" })
            || v["kind"] != "new"
            || !field(v, "email")?.eq_ignore_ascii_case(&p.email)
            || v["license"]["status"] != "active"
            || v["license"]["seats"] != if p.family { 10 } else { 3 }
        {
            return Err("Check the issued license in your email before activating.".into());
        }
        return Ok(Decision::Activate(field(&v["license"], "license_key")?));
    }
    if !p.paid && matches!(
        v["payment_status"].as_str(),
        Some("CLOSED" | "FAILED" | "EXPIRED" | "CANCELED" | "CANCELLED")
    ) {
        return Ok(Decision::Closed);
    }
    Ok(Decision::Wait)
}
pub fn activate(l: &Licenses, key: &str, email: &str) -> Res<Reply> {
    if l.state().is_pro() {
        return Err("This PC is already activated.".into());
    }
    l.activate(key, email).map(Reply::Active).map_err(|e| e.message())
}
pub fn poll(p: Pending, l: &Licenses) -> Res<Reply> {
    if !p.valid() {
        return Ok(Reply::Closed("order-timeout"));
    }
    let v = api(
        &format!("licenses/checkout/{}", p.no),
        None,
        &format!("X-License-Status-Token: {}", p.token),
    )?;
    match decision(&p, &v)? {
        Decision::Wait => Ok(Reply::Waiting(
            p.paid || matches!(v["payment_status"].as_str(), Some("PAID" | "SUCCESS" | "SUCCEEDED")),
        )),
        Decision::Closed => Ok(Reply::Closed(match v["payment_status"].as_str(){
            Some("FAILED")=>"order-failed",Some("EXPIRED")=>"order-expired",Some("CANCELED"|"CANCELLED")=>"order-canceled",_=>"order-closed"})),
        Decision::Activate(key) => {
            activate(l, &key, &p.email).map_err(|msg| format!("Payment confirmed. {msg} Use Enter key with your receipt if needed."))
        }
    }
}
pub fn send(email: String) -> Res<Reply> {
    api("auth/send-email-login-code", Some(json!({"email":email.trim()})), "")?;
    Ok(Reply::Sent)
}
pub fn login(email: String, code: String) -> Res<Reply> {
    let v = api("auth/login/email-code", Some(json!({"email":email.trim(),"code":code.trim()})), "")?;
    let token = field(&v, "access_token")?;
    let email = field(&v["user"], "email")?;
    Ok(Reply::Login(Account {
        email,
        token,
        items: vec![],
    }))
}
impl Account {
    pub fn auth(&self) -> String {
        self.token.clone()
    }
}
pub fn devices(auth: String, remove: Option<(String, String)>) -> Res<Reply> {
    let h = bearer(&auth);
    if let Some((l, d)) = remove {
        if !valid_id(&l) || !valid_id(&d) {
            return Err("Invalid device".into());
        }
        api(&format!("licenses/mine/licenses/{l}/devices/{d}/remove"), Some(json!({})), &h)?;
    }
    let v = api("licenses/mine", None, &h)?;
    Ok(Reply::Devices(v["items"].as_array().cloned().unwrap_or_default()))
}
pub fn logout(auth: String) -> Res<Reply> {
    let _ = api("auth/logout", Some(json!({})), &bearer(&auth));
    Ok(Reply::SignedOut)
}
const CACHE: &str = "checkout.bin";
fn cache() -> Option<crate::store::Store> {
    let p = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    p.is_absolute().then(|| crate::store::Store::new(p.join("LeanFPS")))
}
impl Pending {
    pub fn valid(&self) -> bool {
        valid_id(&self.no) && valid_id(&self.token) && stripe(&self.url) && license::now_secs().abs_diff(self.created) < 86400
    }
    pub fn clear() {
        if let Some(c) = cache() {
            c.remove(CACHE)
        }
    }
    pub fn load() -> Option<Self> {
        let c = cache()?;
        let bytes = c.load::<Vec<u8>>(CACHE)?;
        let p: Self = serde_json::from_slice(&protect(&bytes, false).ok()?).ok()?;
        if !p.valid() {
            Self::clear();
            return None;
        }
        Some(p)
    }
    pub fn save(&self) -> Res<()> {
        let c = cache().ok_or("Local checkout storage unavailable")?;
        c.save(CACHE, &protect(&serde_json::to_vec(self).map_err(|e| e.to_string())?, true)?)
    }
}
#[cfg(windows)]
fn protect(bytes: &[u8], seal: bool) -> Res<Vec<u8>> {
    use windows::Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::*,
    };
    if bytes.is_empty() || bytes.len() > 65536 {
        return Err("Invalid order cache".into());
    }
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        let result = if seal {
            CryptProtectData(
                &input,
                windows::core::PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        result.map_err(|_| "Windows could not protect this order. No payment opened.".to_string())?;
        let data = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(data)
    }
}
#[cfg(not(windows))]
fn protect(_bytes: &[u8], _: bool) -> Res<Vec<u8>> {
    Err("Windows only".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_flow() {
        let catalog = json!({"payment_methods":[{"provider_type":"STRIPE","checkout_type":"HOSTED","payment_method_id":"m"}],"offers":[
{"kind":"new","id":"f","currency":"USD","amount":"39.00","plan":{"code":"family","seats":10}},
{"kind":"new","id":"p","currency":"USD","amount":"19.00","plan":{"code":"pro","seats":3}}]});
        let offers = parse_catalog(&catalog).unwrap();
        assert_eq!(offers[0].price, "$19");
        assert!(offers[1].family);
        let mut p = Pending {
            paid: false,
            source: "from-game".into(),
            email: "a@example.org".into(),
            family: true,
            no: "A_1".into(),
            token: "B-1".into(),
            created: license::now_secs(),
            url: "https://checkout.stripe.com/c/pay/1".into(),
        };
        assert!(p.valid());
        assert!(matches!(decision(&p, &json!({"payment_status":"PAID"})), Ok(Decision::Wait)));
        assert!(matches!(decision(&p, &json!({"payment_status":"CLOSED"})), Ok(Decision::Closed)));
        let mut v = json!({"fulfillment_status":"fulfilled","kind":"new","email":"A@example.org","license":{"status":"active","seats":10,"plan":{"code":"family"},"license_key":"test"}});
        assert!(matches!(decision(&p,&v),Ok(Decision::Activate(k)) if k=="test"));
        v["license"]["seats"] = json!(3);
        assert!(decision(&p, &v).is_err());
        v["license"]["seats"] = json!(10);
        v["email"] = json!("b@example.org");
        assert!(decision(&p, &v).is_err());
        p.token.push('\n');
        assert!(!p.valid());
        assert!(!stripe("https://checkout.stripe.com.example.org"));
    }
    #[cfg(windows)]
    #[test]
    fn protected_cache() {
        let data = protect(b"order", true).unwrap();
        assert_ne!(data, b"order");
        assert_eq!(protect(&data, false).unwrap(), b"order");
    }
}
