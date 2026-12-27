# LeanFPS

**[Website](https://leanfps.com/) · [Download](https://leanfps.com/download/) · [Pro](https://leanfps.com/pro/) · [GTA 6 & open-world guide](https://leanfps.com/gta-6/) · [Compare 8 game optimizers](https://leanfps.com/game-optimizer-comparison/) · [Radiant Optimizer alternatives](https://leanfps.com/radiant-optimizer-alternative/)**

**Free, open source and tiny.** LeanFPS is a game performance optimizer for Windows 10/11
written in Rust, the free and lightweight alternative to Radiant Optimizer, Hone, Razer
Cortex, Tier1Suite and Process Lasso. One native executable: no installer required,
no .NET, no WebView, no Overwolf, no account.

LeanFPS recognizes the game you are playing, applies [tweaks that have a real mechanism
behind them](https://leanfps.com/optimizations/) (power plan, core parking, process priority, V-Cache placement on X3D CPUs,
[genre-specific settings](https://leanfps.com/games/)) and **[measures your real FPS and 1% lows every session](https://leanfps.com/fps-measurement/)**, so you
can see whether a change actually helped. Every change saves the real previous value first
and can be [undone one at a time, all at once, or automatically after a crash](https://leanfps.com/safety/). It never
touches Defender, Memory Integrity, the firewall, Windows Update or CPU mitigations.

![LeanFPS window in dark and light themes](docs/ui-preview.png)

## Getting smoother play in 0.4.0

- **Games** lets you preview Balanced or FPS settings for Fortnite, PUBG, Marvel Rivals, Dead by Daylight and Minecraft Java (default folder). Close the game, preview existing supported keys and choose Back up and apply. Lower settings stay lower. Restore from Games or turn optimization off. Later edits to individual values are kept. Backups are local to the Windows profile.
- **Settings → Cloud uploads** optionally caps each of OneDrive, Dropbox and Google Drive during play. Start below your measured upstream capacity and compare in-game latency while syncing the same files. Temporary Windows QoS policies require the NetQos module. They end on exit or pause. Restart Windows if cleanup fails. Limits affect matching apps across the PC, not downloads or other devices. Default off.
- **Performance** shows busiest-adapter throughput, system TCPv4 retransmissions and stutter bursts. These counters cannot measure the game server's ping or UDP loss. No external probes by default. Compare the same scene with and without background traffic.
- **Connection test** in Settings sends one optional ICMP echo about every two seconds during gameplay. Use a known IPv4 endpoint or Cloudflare 1.1.1.1. Probe timeout rate and mean absolute step between replies describe that path only. Unresponsive endpoints are not scored as 100% loss. Loaded and quiet RTT each require five replies. This passive comparison suggests possible queueing and does not saturate your link.
- **Adaptive** caps supported cloud clients at 1 Mbps each for the rest of the game after poor probe results coincide with repeated sync traffic. Other PCs and Internet routing remain outside this PC’s control.
- **Manage launcher downloads** requests a visible English or Chinese pause/resume downloads button via Windows UI Automation for Steam, Epic or Battle.net. Open Downloads first. If no unique button is exposed, use the launcher's controls. Verify and resume there after play. Process groups use local Windows ETW byte counts, with no packet content or remote addresses saved.
- **Laptop protection** can switch a LeanFPS performance override to Balanced on battery or after sustained high platform temperature and falling CPU clocks. ACPI zones may be unavailable and are not CPU core temperatures.
- **Quiet background apps** restores priorities on focus loss or after about 30 quiet seconds. Standby release requires three consecutive checks with under 2 GB available, under 1 GB truly free and at least 1 GB cached standby.

## Open source, with an optional Pro

The full source is here under the MIT license. Build it, read it, change it, ship your own
version. If you'd rather not bother, [LeanFPS Pro](https://leanfps.com/pro/) unlocks everything in the
official build and supports the project. Lost your key or changed PCs? Use the
[license page](https://leanfps.com/license/). Questions: [contact](https://leanfps.com/contact/).

## LeanFPS vs Radiant Optimizer, Hone, Razer Cortex, Tier1Suite, Process Lasso and WinUtil

Three things set LeanFPS apart: it is **free and open source**, it is **small** (one ~6.5 MB
exe), and it is **native Rust**, so it starts fast and uses next to no memory or CPU while
you play. Facts about the others come from each maker's own pages (read 2026-10-10); the
full table follows, and the [game optimizer comparison](https://leanfps.com/game-optimizer-comparison/)
on leanfps.com has charts.

- **LeanFPS vs Radiant Optimizer**: Radiant Optimizer ships a 194 MB installer (v7.0.4) and
  is closed source. LeanFPS is open source, about 30 times smaller, and measures your FPS
  and 1% lows every session. See [LeanFPS vs Radiant Optimizer](https://leanfps.com/leanfps-vs-radiant-optimizer/)
  and [7 Radiant Optimizer alternatives](https://leanfps.com/radiant-optimizer-alternative/).
- **LeanFPS vs Hone**: Hone is delivered through Overwolf and needs a sign-in. LeanFPS is a
  standalone native exe with no account and no extra platform.
- **LeanFPS vs Razer Cortex**: Razer Cortex comes inside the Cortex launcher with deals and
  rewards, and Booster Prime shows a predicted FPS. LeanFPS is just the optimizer, and
  measures the FPS you actually get.
- **LeanFPS vs Tier1Suite**: Tier1Suite is a 75 MB installer and its Pro catalog offers turning
  off VBS and Memory Integrity. LeanFPS is a fraction of the size and never weakens Windows security.
- **LeanFPS vs Process Lasso**: Process Lasso is a process manager with an always-on
  service and no FPS measurement. LeanFPS's background check is optional and only looks
  at the foreground window every 2 s.
- **LeanFPS vs WinUtil**: Chris Titus WinUtil is free and MIT like LeanFPS, but it is a
  PowerShell script, its optional "Disable Updates" tweak also stops security updates, and it
  has no game detection or FPS measurement.
- **LeanFPS vs Windows Game Mode**: keep Game Mode on (LeanFPS turns it on for you); LeanFPS
  adds per-game tuning, FPS measurement and undo on top.

## How it compares

| | **LeanFPS** | **Radiant Optimizer** | **Hone** | **Razer Cortex** | **Tier1Suite** | **Process Lasso** | **WinUtil** | **Windows Game Mode** |
|---|---|---|---|---|---|---|---|---|
| **Free and open** | | | | | | | | |
| What is free | ✅ Detection, FPS measurement, core tweaks; no time limit | ✅ 8 starter tweaks; profiles only as a preview | 🟡 10 optimizations (15 with referrals), with ads | ✅ No paid tier shown | ✅ 20 of 43 catalog entries | ✅ Free edition | ✅ Free, MIT license | ✅ Built in |
| **Size and footprint** | | | | | | | | |
| Download size | ✅ One executable | ❌ 194 MB installer (v7.0.4) | 🟡 3 MB Overwolf stub, downloads more | 🟡 15 MB web installer, downloads more | ❌ 75 MB installer | ✅ 3 MB installer | ✅ 0.9 MB PowerShell script | ✅ Nothing to install |
| No account needed | ✅ No account; Pro is a license key | 🟡 Free: no. Premium: account and motherboard-locked licence | ❌ “Do I need to sign in? Yes.” | ❔ Not stated | ✅ No account | ✅ Pro needs an activation code | ✅ No account; run as administrator | ✅ No account |
| No extra platform <br><sub>Overwolf, launchers, stores</sub> | ✅ Standalone | ✅ Standalone | ❌ Delivered through Overwolf | ❌ Part of the Razer Cortex launcher, deals and rewards app | ✅ Standalone | ✅ Standalone | ✅ Script | ✅ Part of Windows |
| In the background | 🟡 Optional: checks the foreground window every 2 s, about 10 MB | ❔ Not stated | 🟡 Manages processes while you play | 🟡 Kicks in when a game launches | 🟡 Optional tray automation (Pro) | ❌ Always-on background service | ✅ Only runs when you start it | 🟡 Built into Windows |
| **Proof it works** | | | | | | | | |
| Measures your real FPS | ✅ Every session, from Windows event tracing; no overlay | 🟡 Premium “Live FPS overlay”, method not stated; home page demo is simulated | ❔ Not stated | 🟡 FPS counter; Booster Prime gives a predicted FPS | 🟡 Latency benchmark; per-game frame time “not measured” | ❌ No FPS measurement stated | ❌ None | ❔ Not stated |
| 1% lows saved per session <br><sub>To see whether a tweak really helped</sub> | ✅ Average, 1% and 0.1% lows, compared with your usual | ❔ Not stated | ❔ Not stated | ❔ Not stated | ❌ Not measured | ❌ | ❌ | ❔ Not stated |
| Per-game or per-genre profiles | ✅ 8 genres, detected automatically | 🟡 Premium only | 🟡 Presets “where available” | 🟡 Booster Prime: 7 games | 🟡 1 free, unlimited in Pro | ✅ Per-process rules | ❌ | ❌ |
| **Safety** | | | | | | | | |
| Never weakens security <br><sub>Defender, Memory Integrity, Windows Update, firewall, mitigations</sub> | ✅ None of these are in the tweak list | ❔ Not stated | ❔ Not stated | ❔ Not stated | 🟡 Offers turning off VBS / Memory Integrity (opt-in, Pro) | ❔ Not stated | 🟡 Optional “Disable Updates” stops security updates | ✅ Only holds back driver installs and restart prompts |
| Undo one change at a time | ✅ Real previous value saved before each change | 🟡 “Supported settings” have backup or undo | 🟡 Supported registry tweaks | 🟡 Restores after gaming; Booster Prime has Revert | ✅ Per-tweak revert and revert all | ✅ No changes left after uninstall | ✅ “Undo Selected Tweaks” | ✅ One switch |
| Recovers after a crash | ✅ Journal on disk; next start reverses an open session | 🟡 Restore point before every change | ❔ Not stated | ❔ Not stated | 🟡 Restore point before changes | ❔ Not stated | 🟡 Optional restore point | ❔ Not stated |
| Anti-cheat | ✅ No injection, no overlay; uses Windows launch priority when blocked | 🟡 Says compatible, “not responsible for any bans” | ❔ Not stated | 🟡 Booster Prime “is not a cheat” | ✅ No injection, no kernel driver | ✅ “Will not cause bans” | ❔ Not stated | ✅ Part of Windows |
| **Privacy and support** | | | | | | | | |
| Sends nothing from your PC | ✅ Optional usage events off by default | ❌ Registered users “cannot opt out” of usage data | ❌ May collect hardware, BIOS settings, installed games | ❔ Not stated | 🟡 Update check; usage data only if you opt in | ✅ Only activation and update checks | ❔ Not stated | ❔ Not stated |
| Open source | ✅ MIT | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ MIT | ❌ |
| Support | ✅ Email: contact@leanfps.com | 🟡 Discord only | ✅ Contact page, Discord | ✅ Razer support | ✅ Contact form | ✅ Forum, contact form | ✅ GitHub issues, Discord | ✅ Microsoft support |

✅ yes · 🟡 partly · ❌ no · ❔ not stated by the maker. Competitor facts come only from each maker's own pages, read on 2026-10-10; anything they don't state is marked as not stated.

Sources:

- Radiant Optimizer: <https://radiantoptimizer.com/plans.html>, <https://radiantoptimizer.com/refund-policy.html>, <https://radiantoptimizer.com/terms.html>, <https://radiantoptimizer.com/privacy.html>
- Hone: <https://hone.gg/>, <https://hone.gg/premium>, <https://hone.gg/download>, <https://hone.gg/privacy>, <https://hone.gg/refund-policy>
- Razer Cortex: <https://www.razer.com/cortex>, <https://www.razer.com/cortex/booster>, <https://www.razer.com/cortex/booster-prime>
- Tier1Suite: <https://tier1settings.com/tier1suite/>, <https://tier1settings.com/privacy/>
- Process Lasso: <https://bitsum.com/>, <https://bitsum.com/get-lasso-pro/>, <https://bitsum.com/process-lasso-faq/>, <https://bitsum.com/privacy-policy/>
- WinUtil: <https://github.com/ChrisTitusTech/winutil>
- Windows Game Mode: <https://support.xbox.com/en-US/help/games-apps/game-setup-and-play/use-game-mode-gaming-on-pc>

## What it does

- **[System tweaks](https://leanfps.com/optimizations/)** (persistent): power plan, core parking, Game Mode, background recording,
  Windows 11 optimizations for windowed games, plus advanced opt-ins (HAGS, MPO). The real previous value is saved before every change and
  restored on undo, one tweak at a time or all at once.
- **While gaming** (session): when a game is in the foreground LeanFPS raises its priority,
  opts it out of power throttling, keeps the PC awake and, during bursts of stutter or sustained load, lowers normal-priority background apps (including
  Rockstar Games Launcher and `SocialClubHelper.exe`, matched safely by path). On Ryzen
  X3D CPUs with two dies the game runs on the V-Cache die (Windows CPU sets). Everything
  is undone when the game exits, and after a crash on the next start.
- **[Game profiles](https://leanfps.com/games/)**: the game is identified (built-in database with
  FiveM wildcards, Steam/Epic/GOG/Battle.net/Ubisoft/Rockstar libraries,
  or fullscreen fallback), its icon is shown, and genre-specific tweaks run (e.g. mouse
  acceleration off for shooters, true standby-memory purge for open-world games like GTA V
  Enhanced, FiveM, and Red Dead Redemption 2).
- **[Open-world & GTA 6 readiness](https://leanfps.com/gta-6/)**: read-only local check for GPU
  VRAM (DXGI), RAM headroom, SSD/NVMe seek penalty, HAGS for frame generation, and Windows
  gaming basics—without fake FPS guesses or turning off security features.
- Never: Defender, HVCI/VBS, firewall, Windows Update, CPU mitigations, game injection or
  overlays.

## Safety rules

More on the [safety page](https://leanfps.com/safety/).

- **Record first, then modify.** Every change reads the current value and writes it to the
  undo journal on disk (flushed) before touching the system. If the journal can't be saved,
  nothing is changed. If a change fails half-way, what was done is undone.
- **Nothing is forgotten.** A value that can't be restored stays in the journal (or
  `session.json`) and is retried by the next start or **Restore all**. A journal file that
  can't be read is moved aside as `*.corrupt-<time>`, never overwritten.
- **Exact restore.** Registry values of any type are restored byte for byte.
- **Game configuration changes require confirmation.** Preview supported values before applying.
  No disk cleanup, game binary edits, driver changes or service changes.
- **No freezes.** Priority goes up to High at most, never Realtime. Windows processes
  (`dwm.exe`, `csrss.exe`, `audiodg.exe`, `explorer.exe`, ...) are never slowed down; the
  catalog is rejected if it lists one. Mouse changes live in memory only, so a reboot always
  resets them.

## Layout

```
data/tweaks.toml      tweak catalog (what, why, risk, sources, actions)
data/games.toml       known games: exe -> name, genre; tips per genre
src/catalog.rs        catalog types + validation
src/engine.rs         apply / revert with a journal of real prior values
src/session.rs        per-game session tweaks, crash recovery
src/watcher.rs        background thread: foreground game detection every 2 s
src/games/            game database, Steam/Epic library scan, classification
src/platform/         Platform trait; win.rs = Win32, mock.rs = tests and Linux dev
src/ui.rs             egui window (380 x 660), light and dark themes from the icon colors
src/selftest.rs       `--selftest`: apply/verify/revert everything on a real system
```

## Build and test

```bash
cargo test                      # any OS, uses the mock platform
cargo build --release           # on Windows: target/release/leanfps.exe
# cross-compile from Linux (needs mingw-w64 and `rustup target add x86_64-pc-windows-gnu`)
cargo build --release --target x86_64-pc-windows-gnu
```

On Linux `cargo run` opens the window against a demo mock (CS2 "running") for UI work.
Data goes to `%ProgramData%\LeanFPS` (override with `LEANFPS_DATA_DIR`).

## Build on your own Windows PC

1. Install **Visual Studio Build Tools 2022** with the workload "Desktop development with C++"
   (MSVC compiler + Windows SDK).
2. Install Rust from https://rustup.rs (default toolchain `stable-x86_64-pc-windows-msvc`).
3. In a new terminal:

   ```powershell
   git clone https://github.com/Jamailar/leanfps
   cd leanfps
   cargo test
   cargo build --release
   ```

   The result is `target\release\leanfps.exe` (single file). The first build
   downloads dependencies and takes a few minutes.
4. Double-click `leanfps.exe`. Windows asks for administrator rights (needed for power plans
   and process priority). The exe is not code-signed yet, so SmartScreen may show
   "Windows protected your PC": choose *More info* > *Run anyway*.

Or install it: CI also builds `LeanFPS-Setup-<version>.exe` from `installer/leanfps.iss`
(Inno Setup). It installs to Program Files, adds a Start menu entry and a desktop shortcut,
and its uninstaller runs `--restore-all` before removing the program.

If the window does not open, LeanFPS shows the reason and writes it to
`C:\ProgramData\LeanFPS\leanfps.log`. It draws with OpenGL and falls back to Direct3D 12
(GPU or Windows' software renderer) on PCs without a usable OpenGL driver, such as virtual
machines.

Undo everything at any time with the **Restore all** button or `leanfps.exe --restore-all`.
Settings and the undo journal are in `C:\ProgramData\LeanFPS`. Do not run `--selftest` on your
own PC: it is meant for throwaway test machines and refuses to run unless `CI=true` or
`LEANFPS_SELFTEST=1` is set.

Command line:

```
leanfps                 open the window
leanfps --restore-all   undo every change, then exit (used by uninstall)
leanfps --selftest      apply, verify and undo every tweak; writes leanfps-selftest.log
```

`--selftest` changes real system settings. Run it only on a throwaway machine; CI runs it on
the GitHub Windows runner (`.github/workflows/ci.yml`), which also enforces a 12 MB
size budget.

## Game database

Executable names in `data/games.toml` come from public sources and still need checking on real
installs. A wrong entry only means the game is detected through the Steam/Epic library or the
fullscreen fallback instead.

## Status

Done: engine, catalog, detection (Steam/Epic/GOG/Battle.net/Ubisoft/Rockstar + FiveM),
sessions, ETW frametime + 0.1% low + stutter tracking, open-world/GTA 6 readiness check,
window, selftest, CI, Pro license key activation. Next: code signing.

## Pro license

Buy Pro ($19 for 3 PCs) or Family ($39 for 10 PCs) in the app without signing in.
Stripe handles payment. Windows DPAPI protects the pending order for up to 24 hours.
Reopening the app resumes verification and activation. Optional email sign-in supports
linked licenses and device removal. Promotional reminders can be disabled in Settings.

Pro is also available on [leanfps.com/pro](https://leanfps.com/pro/). The buyer gets a key by email and
enters it with **Enter key** (footer) or *Settings > License*. `src/license.rs` activates it
through the license server (`https://api.hyperchaos.dev/leanfps/v1/licenses/...`) and saves the signed file as `license.json` in
the data folder. Every start verifies it offline (Ed25519, public keys in `PUBLIC_KEYS`);
a background refresh runs when the file asks for one. Network errors never remove the file;
only a definite refusal from the server (refunded, device removed) does.
Buyers find their key and remove PCs on the [license page](https://leanfps.com/license/).
`tools/license_fixture.mjs` regenerates the signed test fixture.

## Icons

Sources are SVG in `res/icon/` (`app.svg` large, `app-small.svg` for 16-32 px, `tray-idle.svg`,
`tray-active.svg`). `res/icon/build-icons.sh` regenerates `res/leanfps.ico`,
`res/tray-*.ico` and `res/window-64.rgba`. Preview: `docs/icons-preview.png`.

The window uses Inter (SIL Open Font License, `res/fonts/OFL.txt`), subset to Latin to keep
the exe small. Window preview in both themes: `docs/ui-preview.png`.

## FAQ

**Is LeanFPS a free Radiant Optimizer alternative?** Yes. The source is MIT and you can build
it yourself, and the free version has no time limit. More options:
[Radiant Optimizer alternatives](https://leanfps.com/radiant-optimizer-alternative/).

**Is it better than Hone or Razer Cortex?** It is free, open source and much smaller, written in
native Rust, needs no account or launcher,
and shows your measured FPS and 1% lows so you can judge for yourself. See the
[comparison](https://leanfps.com/game-optimizer-comparison/).

**How do I test a change?** Start in measurement mode. Enable optimization when ready. Use Performance to record a baseline and repeat the same scene and graphics settings. Hardware counters depend on driver support. The local history includes resource measurements and a comparison key for the game and PC setup. The three Pro trial sessions count on game exit with at least five measured minutes, 600 frames and an applied Pro optimization.

**Does it send data?** Optional ICMP probes contact the selected IPv4 during play. The destination sees your source address. Usage events are off by default. Opt in to share app opens, first optimization, trial and upgrade events. Game names and measurements stay local. Pro activation and refresh use the network. Clicking Check for updates requests https://leanfps.com/version.txt. See the
[privacy policy](https://leanfps.com/privacy/).

**Is it safe with anti-cheat?** No injection and no overlay; details on the
[safety page](https://leanfps.com/safety/).

## License

MIT, see `LICENSE`. The Inter fonts in `res/fonts/` are under the SIL Open Font License.

Website: [leanfps.com](https://leanfps.com/) · [About](https://leanfps.com/about/) · [Terms](https://leanfps.com/terms/)

## Compare two runs (0.5.0)

In Performance, start a test. Record the same route twice, first off, then on.
Exit after each run with at least 600 frames and 60 measured seconds. Within
24 hours LeanFPS matches executable path, GPU, desktop resolution and power
source. Match scene, graphics settings and FPS cap yourself. The report shows
both directions of change, including regressions. The top bar is off, the
bottom bar on, scaled independently per metric. P99 uses the 1% low frame
time bucket. RAM availability and CPU usage cover the whole PC. Optional
1.1.1.1 probes need five replies per run and cannot measure game packet loss.
The copy button only writes the comparison to your clipboard.

## Single-session feedback (0.5.1)

Home shows the last completed session. Performance also shows a running
snapshot after about ten seconds, updated about once per minute. The game
process must exit to finalize a run. Short or interrupted captures stay in
the latest snapshot only, separate from benchmarks and trial accounting.
If no frames arrive, the app reports available system samples and explains
why FPS is missing. The latest snapshot is stored locally in latest-session.json.
Using Settings to opt in enables anonymous build, report-stage and checkout
diagnostics. A first opted-in open can be an existing user updating the app.

## GPU, PSU & cable check (0.6.0)

Performance → GPU, PSU & cable compatibility. The optional local checker compares user-selected part numbers and measured clearances, even offline. No hardware inventory leaves the device. A match covers only the published checks. No wiring advice, electrical testing or automatic power changes. Open the manufacturer links before purchase.

The dated snapshot in data/compatibility.json is also shipped by the LeanFPS site (src/content/compatibility.json). Keep both snapshots identical. Review manufacturer manuals and product pages together before changing a part. Only reviewed Corsair direct cable families 4 and 5 are handled. Check the explicit exceptions for 5090 and 5070 and run the parts test and the site compatibility tests together.

## Local hardware suggestions (0.7.0)

Performance → GPU, PSU & cable compatibility. The Windows snapshot uses DXGI to list hardware adapters, local CPU information and optional SMBIOS system, board, chassis and power supply hints. It never treats a chipset or a wattage as proof of an exact part. An unreported PSU or case must be identified by its label. No serial, asset tag or UUID is decoded. Local saving is explicit, stores only selected catalog keys and never restores connection or clearance confirmations.

The two sites of evaluation use the same dated file. 70 graphics cards, 67 power supplies, 25 cable variants and 38 cases have different depths of coverage. Unverified paths stay open for review. No cross-brand cable approval. Recheck the manufacturer references before buying or installing. The case limit is an upper bound, never an automatic fit result.
