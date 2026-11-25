//! New versions of the app: a check at launch and once a day, the About
//! page's state, the download, and the install, which happens between takes
//! while the window is closed (or at once, when asked for) and ends with the
//! app opening again. The checking, verifying and swapping are wrat-core's
//! `update`; this is when and what it looks like.

use crate::session::{Cmd, Phase};
use crate::studio::Studio;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use wrat_core::update::{self, Found, Product, Release};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where an update stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    /// Not looked yet this run.
    #[default]
    Unchecked,
    Checking,
    UpToDate,
    /// `Update::release` is newer.
    Available,
    /// Bytes so far, and of how many (0: not known).
    Downloading(u64, u64),
    /// Downloaded and its checksum matches: `Update::archive`.
    Ready,
    Installing,
    /// One plain line.
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct Update {
    pub stage: Stage,
    pub release: Option<Release>,
    pub archive: Option<PathBuf>,
    /// Why this copy cannot install an update by itself (an ad-hoc
    /// signature, a folder it may not write): then it says there is one and
    /// opens the download page. Known once an update has been found.
    pub blocker: Option<String>,
    /// Install as soon as the download is in: "Install and relaunch" was
    /// pressed.
    pub asked: bool,
    /// When the last check started, this run.
    pub tried: Option<std::time::Instant>,
}

impl Update {
    /// Why the last attempt failed, in one plain line.
    pub fn failure(&self) -> Option<&str> {
        match &self.stage {
            Stage::Failed(why) => why.lines().next(),
            _ => None,
        }
    }

    /// The line under the version on the About page.
    pub fn line(&self) -> String {
        let newer = self
            .release
            .as_ref()
            .map(|r| r.version.as_str())
            .unwrap_or("");
        match &self.stage {
            Stage::Unchecked => format!("Version {VERSION}"),
            Stage::Checking => "Checking…".into(),
            Stage::UpToDate => format!("Up to date · {VERSION}"),
            Stage::Available => match self.release.as_ref().and_then(|r| r.needs_os.as_deref()) {
                Some(os) => format!("{newer} available · needs macOS {os}"),
                None => format!("{newer} available"),
            },
            Stage::Downloading(done, total) if *total > 0 => {
                format!("Downloading {newer} · {}%", done * 100 / total)
            }
            Stage::Downloading(..) => format!("Downloading {newer}…"),
            Stage::Ready => format!("{newer} ready to install"),
            Stage::Installing => format!("Installing {newer}…"),
            Stage::Failed(_) if self.release.is_some() => format!("{newer} not installed"),
            Stage::Failed(_) => "Could not check".into(),
        }
    }

    /// Working on it: no second check or install meanwhile.
    pub fn busy(&self) -> bool {
        matches!(
            self.stage,
            Stage::Checking | Stage::Downloading(..) | Stage::Installing
        )
    }

    /// There is a newer version and this copy can put it in place.
    pub fn installable(&self) -> bool {
        self.release.as_ref().is_some_and(|r| r.needs_os.is_none()) && self.blocker.is_none()
    }
}

/// Look now. `by_hand`: "Check now" or the menu-bar item, so a failure is
/// shown; the launch and daily checks fail silently.
pub fn check_now(s: &mut Studio, by_hand: bool) {
    if s.update.busy() {
        return;
    }
    let Some(me) = s.me.clone() else { return };
    let before = s.update.stage.clone();
    s.update.stage = Stage::Checking;
    s.update.tried = Some(std::time::Instant::now());
    let bundle = crate::studio::login::bundle();
    std::thread::spawn(move || {
        let found = update::check(Product::App, VERSION);
        // Only worth the codesign call once there is something to install.
        let blocker = match &found {
            Ok(Found::Newer(_)) => update::app_blocker(bundle.as_deref()),
            _ => None,
        };
        me.update(move |s: &mut Studio, _| {
            match found {
                Ok(Found::UpToDate) => {
                    s.update.stage = Stage::UpToDate;
                    s.update.release = None;
                }
                Ok(Found::Newer(release)) => {
                    let same = s
                        .update
                        .release
                        .as_ref()
                        .is_some_and(|r| r.version == release.version);
                    if !same {
                        s.update.archive = None;
                    }
                    s.update.release = Some(release);
                    s.update.blocker = blocker;
                    s.update.stage = if same && s.update.archive.is_some() {
                        Stage::Ready
                    } else {
                        Stage::Available
                    };
                    if let Some(tray) = &s.tray {
                        tray.set_update(s.update.release.as_ref().map(|r| r.version.as_str()));
                    }
                    // Fetched ahead, so the install itself is quick.
                    if s.update.stage == Stage::Available
                        && s.update.installable()
                        && s.cfg.updates.install
                    {
                        download(s);
                    }
                }
                Err(why) if by_hand => s.update.stage = Stage::Failed(capitalized(&why)),
                Err(_) => {
                    s.update.stage = if before == Stage::Checking {
                        Stage::Unchecked
                    } else {
                        before
                    }
                }
            }
        });
    });
}

/// "Install and relaunch".
pub fn install_now(s: &mut Studio) {
    if !s.update.installable() || s.update.busy() {
        return;
    }
    s.update.asked = true;
    match s.update.stage {
        Stage::Ready => install(s),
        _ => download(s),
    }
}

/// "Open download page".
pub fn open_page(s: &Studio) {
    let page = s
        .update
        .release
        .as_ref()
        .map(|r| r.page.clone())
        .unwrap_or_else(|| Product::App.releases_page());
    update::open_page(&page);
}

fn download(s: &mut Studio) {
    let (Some(me), Some(release)) = (s.me.clone(), s.update.release.clone()) else {
        return;
    };
    s.update.stage = Stage::Downloading(0, release.size);
    std::thread::spawn(move || {
        let mut shown = u64::MAX;
        let progress_to = me.clone();
        let got = update::download(&release, &mut |done, total| {
            // A redraw per percent, not per packet.
            let pct = (done * 100).checked_div(total).unwrap_or(done >> 20);
            if pct != shown {
                shown = pct;
                progress_to.update(move |s: &mut Studio, _| {
                    if matches!(s.update.stage, Stage::Downloading(..)) {
                        s.update.stage = Stage::Downloading(done, total);
                    }
                });
            }
        });
        me.update(move |s: &mut Studio, _| match got {
            Ok(archive) => {
                s.update.archive = Some(archive);
                s.update.stage = Stage::Ready;
                if s.update.asked {
                    install(s);
                } else {
                    tick(s);
                }
            }
            Err(why) => {
                s.update.asked = false;
                s.update.stage = Stage::Failed(capitalized(&why));
            }
        });
    });
}

fn install(s: &mut Studio) {
    let (Some(me), Some(release), Some(archive), Some(bundle)) = (
        s.me.clone(),
        s.update.release.clone(),
        s.update.archive.clone(),
        crate::studio::login::bundle(),
    ) else {
        s.update.stage = Stage::Failed("Not running as an app".into());
        return;
    };
    s.update.stage = Stage::Installing;
    std::thread::spawn(move || {
        let done = update::install_app(&archive, &bundle, &release.version);
        if done.is_ok() {
            let _ = std::fs::remove_file(&archive);
        }
        me.update(move |s: &mut Studio, _| match done {
            Ok(()) => {
                if let Err(why) = update::relaunch_after_exit(&bundle) {
                    eprintln!("wrat: {why}");
                }
                wrat_core::daemon::clear_app();
                s.send(Cmd::Quit);
                if let Some(me) = &s.me {
                    me.quit();
                }
            }
            Err(why) => {
                // Refused or failed: the old version is still in place. The
                // download page stays one click away.
                s.update.asked = false;
                s.update.archive = None;
                s.update.blocker = Some(why.clone());
                s.update.stage = Stage::Failed(capitalized(&why));
            }
        });
    });
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Nothing going on that a relaunch would cut short: no take, no file
/// being transcribed, no window open.
fn idle(s: &Studio) -> bool {
    s.status.phase == Phase::Idle && s.status.file.is_none() && !s.open
}

/// Once a minute: the launch and daily checks, and an install that was
/// waiting for a quiet moment.
pub fn tick(s: &mut Studio) {
    if !s.cfg.updates.check || s.update.busy() {
        return;
    }
    // At launch, then daily; never more than hourly, whatever the stamp
    // says (a broken feed writes none).
    let due = match s.update.tried {
        None => true,
        Some(at) => {
            at.elapsed() >= Duration::from_secs(3600)
                && update::due(update::read_stamp(Product::App).as_ref(), now())
        }
    };
    if due
        && matches!(
            s.update.stage,
            Stage::Unchecked | Stage::UpToDate | Stage::Failed(_)
        )
    {
        check_now(s, false);
        return;
    }
    // Automatic installs switched on after the update was found.
    if s.update.stage == Stage::Available && s.cfg.updates.install && s.update.installable() {
        download(s);
        return;
    }
    if s.update.stage == Stage::Ready && s.cfg.updates.install && s.update.installable() && idle(s)
    {
        install(s);
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Start the clock: a first look a few seconds after launch, then `tick`
/// once a minute.
pub fn spawn_daily(me: rune::AppHandle<Studio>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8));
        loop {
            me.update(|s: &mut Studio, _| tick(s));
            std::thread::sleep(Duration::from_secs(60));
        }
    });
}

/// The bundled list of the open-source libraries in the app and their
/// licences, when running from a bundle that has it.
pub fn third_party_file() -> Option<PathBuf> {
    let file = crate::studio::login::bundle()?.join("Contents/Resources/THIRD-PARTY-LICENSES.txt");
    file.is_file().then_some(file)
}

/// A made-up state for previews: "uptodate", "available", "downloading",
/// "failed", "manual" (an update this copy can only point to).
pub fn demo(stage: &str) -> Update {
    let release = Release {
        product: Product::App,
        version: "0.3.1".into(),
        notes: "Updates install themselves between takes.\nThe About page lists every open-source licence.\nFaster first take after launch.".into(),
        date: "2026-12-01".into(),
        page: Product::App.releases_page(),
        url: String::new(),
        sha256: String::new(),
        size: 9_400_000,
        needs_os: None,
    };
    let mut u = Update {
        tried: Some(std::time::Instant::now()),
        ..Update::default()
    };
    match stage {
        "uptodate" => u.stage = Stage::UpToDate,
        "available" | "manual" => {
            u.stage = Stage::Available;
            u.release = Some(release);
            if stage == "manual" {
                u.blocker = Some("This copy is not signed by a developer".into());
            }
        }
        "downloading" => {
            u.stage = Stage::Downloading(4_100_000, 9_400_000);
            u.release = Some(release);
        }
        "failed" => {
            u.stage = Stage::Failed(
                "The update was refused: it is not signed by the developer of this copy".into(),
            );
            u.release = Some(release);
        }
        _ => {}
    }
    u
}

/// `wrat-app --update [--check]`: the same check, download, verification
/// and install as the About page, from a terminal, into the bundle this
/// binary runs from. Does not relaunch.
pub fn cli(only_check: bool) -> i32 {
    println!("Wrat {VERSION}");
    let release = match update::check(Product::App, VERSION) {
        Ok(Found::UpToDate) => {
            println!("up to date");
            return 0;
        }
        Ok(Found::Newer(r)) => r,
        Err(why) => {
            eprintln!("{why}");
            return 1;
        }
    };
    println!("{} available ({})", release.version, release.page);
    if only_check {
        return 0;
    }
    let bundle = crate::studio::login::bundle();
    if let Some(why) = update::app_blocker(bundle.as_deref()) {
        eprintln!("{why}; download it from {}", release.page);
        return 1;
    }
    if let Some(os) = &release.needs_os {
        eprintln!("{} needs macOS {os}", release.version);
        return 1;
    }
    let archive = match update::download(&release, &mut |_, _| {}) {
        Ok(a) => a,
        Err(why) => {
            eprintln!("{why}");
            return 1;
        }
    };
    println!("downloaded, checksum matches");
    let bundle = bundle.unwrap_or_default();
    let result = update::install_app(&archive, &bundle, &release.version);
    let _ = std::fs::remove_file(&archive);
    match result {
        Ok(()) => {
            println!("installed {} at {}", release.version, bundle.display());
            0
        }
        Err(why) => {
            eprintln!("{why}");
            1
        }
    }
}

/// For the menu-bar item: bring up About and look.
pub fn from_menu(me: &rune::AppHandle<Studio>, open_main: &Arc<dyn Fn() + Send + Sync>) {
    open_main();
    me.update(|s: &mut Studio, _| {
        s.go(crate::studio::Tab::About);
        check_now(s, true);
    });
}
