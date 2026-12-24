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
use wrat_core::update::{self, Found, Product, Release, Unchecked};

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
    /// The check got no answer, and no newer version is known. Why is in
    /// `Update::missed`.
    Failed,
}

#[derive(Clone, Default)]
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
    /// A check nobody asked for is running: what shows stays as it is.
    pub quiet: bool,
    /// The version that would not install. It is not tried again by itself.
    pub refused: Option<String>,
    /// What went wrong with the last download or install, kept until one
    /// works or a newer version comes out.
    pub trouble: Option<String>,
    /// Why the last check got no answer, until one does: whether there is a
    /// newer version than the known one cannot be told.
    pub missed: Option<String>,
    /// This copy came from Homebrew, so Homebrew updates it.
    pub brew: bool,
    /// Homebrew at work on it.
    pub brewing: Option<Arc<wrat_core::onboard::InstallJob>>,
    /// The new version is in place here, and opens once nothing would be cut
    /// short by it.
    pub reopen: Option<PathBuf>,
}

/// What updates a copy that came from Homebrew.
pub const BREW: &str = "brew upgrade --cask wrat-app";

impl Update {
    /// Why the last download or install failed, in one plain line.
    pub fn failure(&self) -> Option<&str> {
        self.trouble.as_deref().and_then(|t| t.lines().next())
    }

    /// The version that is out and not here yet: what the marks in the
    /// sidebar and the menu bar stand for.
    pub fn newer(&self) -> Option<&str> {
        self.release.as_ref().map(|r| r.version.as_str())
    }

    /// This very version has been refused before.
    fn was_refused(&self) -> bool {
        self.refused.is_some() && self.refused.as_deref() == self.newer()
    }

    /// The line under the version on the About page.
    pub fn line(&self) -> String {
        let newer = self
            .release
            .as_ref()
            .map(|r| r.version.as_str())
            .unwrap_or("");
        match &self.stage {
            _ if self.reopen.is_some() => format!("{newer} is installed. It opens after this"),
            Stage::Unchecked => format!("Version {VERSION}"),
            Stage::Checking => "Checking…".into(),
            Stage::UpToDate => format!("Up to date · {VERSION}"),
            _ if self.brewing.is_some() => format!("Homebrew is installing {newer}…"),
            Stage::Available if self.trouble.is_some() => format!("{newer} is not installed"),
            Stage::Available => match self.release.as_ref().and_then(|r| r.needs_os.as_deref()) {
                Some(os) => format!("{newer} is out · needs macOS {os}"),
                None => format!("{newer} is out"),
            },
            Stage::Downloading(done, total) if *total > 0 => {
                format!("Downloading {newer} · {}%", done * 100 / total)
            }
            Stage::Downloading(..) => format!("Downloading {newer}…"),
            Stage::Ready => format!("{newer} is ready to install"),
            Stage::Installing => format!("Installing {newer}…"),
            Stage::Failed => "Could not check".into(),
        }
    }

    /// Working on it: no second check or install meanwhile.
    pub fn busy(&self) -> bool {
        self.quiet
            || self.brewing.is_some()
            || self.reopen.is_some()
            || matches!(
                self.stage,
                Stage::Checking | Stage::Downloading(..) | Stage::Installing
            )
    }

    /// There is a newer version and this copy can put it in place.
    pub fn installable(&self) -> bool {
        self.release
            .as_ref()
            .is_some_and(|r| r.needs_os.is_none() && !r.url.is_empty())
            && self.blocker.is_none()
            && !self.brew
            && !self.was_refused()
    }

    /// What the last check of an earlier run found, so the mark is there
    /// from the start. Only the version is known until the first check.
    pub fn remembered() -> Update {
        match update::known_newer(Product::App, VERSION) {
            Some(version) => Update {
                stage: Stage::Available,
                release: Some(only_known(version)),
                ..Update::default()
            },
            None => Update::default(),
        }
    }

    /// The answer of a check goes in. `before` is what showed before it.
    fn found(&mut self, found: Result<Found, Unchecked>, before: Stage) {
        self.missed = None;
        match found {
            Ok(Found::UpToDate) => {
                self.stage = Stage::UpToDate;
                self.release = None;
                self.archive = None;
                self.trouble = None;
            }
            Ok(Found::Newer(release)) => {
                let same = self.newer() == Some(release.version.as_str());
                if !same {
                    self.archive = None;
                    self.trouble = None;
                }
                self.release = Some(release);
                self.stage = if same && self.archive.is_some() {
                    Stage::Ready
                } else {
                    Stage::Available
                };
            }
            // An update that is known stays known.
            Err(Unchecked { why, known }) => {
                self.missed = Some(unanswered(&why));
                self.stage = match (&self.release, known) {
                    (Some(_), _) => before,
                    (None, Some(version)) => {
                        self.release = Some(only_known(version));
                        Stage::Available
                    }
                    (None, None) => Stage::Failed,
                };
            }
        }
    }

    /// An install that was refused or broke off: the old version is still in
    /// place, and this one is left to the person from now on.
    fn install_failed(&mut self, why: &str) {
        self.asked = false;
        self.archive = None;
        self.refused = self.newer().map(str::to_string);
        self.trouble = Some(capitalized(why));
        self.stage = Stage::Available;
    }

    fn download_failed(&mut self, why: &str) {
        self.asked = false;
        self.trouble = Some(capitalized(why));
        self.stage = Stage::Available;
    }
}

/// Why a check got no answer, in a few words. The name lookup is the first
/// thing to fail on a Mac that is offline, and says so in its own terms.
fn unanswered(why: &str) -> String {
    let low = why.to_lowercase();
    if ["dns", "connection", "network", "unreachable"]
        .iter()
        .any(|w| low.contains(w))
    {
        "No connection".into()
    } else {
        capitalized(why)
    }
}

/// A version an earlier check found, of which nothing but the number is kept.
fn only_known(version: String) -> Release {
    Release {
        product: Product::App,
        version,
        notes: String::new(),
        date: String::new(),
        page: Product::App.releases_page(),
        url: String::new(),
        sha256: String::new(),
        size: 0,
        needs_os: None,
    }
}

/// Whether Homebrew put this bundle here: its Caskroom has the cask, and
/// the cask's app is this one.
fn from_homebrew(bundle: Option<&std::path::Path>) -> bool {
    let Some(bundle) = bundle else { return false };
    let real = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    ["/opt/homebrew/Caskroom", "/usr/local/Caskroom"]
        .iter()
        .filter_map(|room| std::fs::read_dir(format!("{room}/wrat-app")).ok())
        .flat_map(|dir| dir.flatten())
        .any(|version| real(&version.path().join("Wrat.app")) == real(bundle))
}

/// Where the `brew` command is; an app does not get a shell's PATH.
fn brew_command() -> Option<&'static str> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .into_iter()
        .find(|b| std::path::Path::new(b).exists())
}

/// Find out what this copy can do about an update before there is one: the
/// switch on the About page says so.
pub fn look_at_self(s: &mut Studio) {
    let look = || {
        let bundle = crate::studio::login::bundle();
        (
            update::app_blocker(bundle.as_deref()),
            from_homebrew(bundle.as_deref()),
        )
    };
    match s.me.clone() {
        // Reading the signature takes a moment.
        Some(me) => drop(std::thread::spawn(move || {
            let found = look();
            me.update(move |s: &mut Studio, _| {
                (s.update.blocker, s.update.brew) = found;
            });
        })),
        None => (s.update.blocker, s.update.brew) = look(),
    }
}

/// Look now. `by_hand`: "Check now" or the menu-bar item, which show that it
/// is at work; the launch and daily checks do not.
pub fn check_now(s: &mut Studio, by_hand: bool) {
    if s.update.busy() {
        return;
    }
    let Some(me) = s.me.clone() else { return };
    let before = s.update.stage.clone();
    if by_hand {
        s.update.stage = Stage::Checking;
    } else {
        s.update.quiet = true;
    }
    s.update.tried = Some(std::time::Instant::now());
    let bundle = crate::studio::login::bundle();
    std::thread::spawn(move || {
        let found = update::check(Product::App, VERSION);
        // What this copy can do about an update, known before there is one:
        // the switch on the About page says so.
        let blocker = update::app_blocker(bundle.as_deref());
        let brew = from_homebrew(bundle.as_deref());
        me.update(move |s: &mut Studio, _| {
            s.update.quiet = false;
            s.update.blocker = blocker;
            s.update.brew = brew;
            s.update.found(found, before);
            mark(s);
            // Fetched ahead, so the install itself is quick.
            if s.update.stage == Stage::Available && s.update.installable() && s.cfg.updates.install
            {
                download(s);
            }
        });
    });
}

/// The menu-bar item says there is a newer version, or stops saying it.
pub fn mark(s: &Studio) {
    if let Some(tray) = &s.tray {
        tray.set_update(s.update.newer());
    }
}

/// "Update with Homebrew": run the upgrade, then open the new version.
pub fn brew_now(s: &mut Studio) {
    if s.update.busy() {
        return;
    }
    let (Some(me), Some(brew), Some(bundle)) =
        (s.me.clone(), brew_command(), crate::studio::login::bundle())
    else {
        s.update.trouble = Some("Homebrew was not found. Run the command in Terminal".into());
        return;
    };
    s.update.trouble = None;
    let args: Vec<String> = BREW.split(' ').skip(1).map(str::to_string).collect();
    let job = Arc::new(wrat_core::onboard::spawn_install(
        BREW.into(),
        brew.into(),
        args,
    ));
    s.update.brewing = Some(job.clone());
    std::thread::spawn(move || {
        let done = loop {
            if let Some(done) = job.finished() {
                break done;
            }
            std::thread::sleep(Duration::from_millis(300));
        };
        // Homebrew is content when it has nothing newer: then nothing
        // changed here, and saying it worked would be wrong.
        let here = update::bundle_version(&bundle).unwrap_or_default();
        let done = done.map_err(|why| {
            job.log
                .lock()
                .ok()
                .and_then(|l| l.iter().rev().find(|l| !l.trim().is_empty()).cloned())
                .unwrap_or(why)
        });
        let done = done.and_then(|()| {
            if update::is_newer(&here, VERSION) {
                Ok(())
            } else {
                Err("Homebrew does not have this version yet".to_string())
            }
        });
        me.update(move |s: &mut Studio, _| {
            s.update.brewing = None;
            match done {
                Ok(()) => installed(s, bundle),
                Err(why) => s.update.trouble = Some(capitalized(&why)),
            }
        });
    });
}

/// The new version is in place. Installing took a while, and a take or a
/// meeting may have begun meanwhile: it opens after that.
fn installed(s: &mut Studio, bundle: PathBuf) {
    s.update.reopen = Some(bundle);
    settle(s);
}

/// Something may just have ended: open the version that waits for it.
pub fn settle(s: &mut Studio) {
    if at_rest(s)
        && let Some(bundle) = s.update.reopen.take()
    {
        reopen(s, &bundle);
    }
}

/// Leave, and open the bundle that is in place now.
fn reopen(s: &mut Studio, bundle: &std::path::Path) {
    if !cfg!(test)
        && let Err(why) = update::relaunch_after_exit(bundle)
    {
        eprintln!("wrat: {why}");
    }
    wrat_core::daemon::clear_app();
    s.send(Cmd::Quit);
    if let Some(me) = &s.me {
        me.quit();
    }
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
    s.update.trouble = None;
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
            Err(why) => s.update.download_failed(&why),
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
        s.update.install_failed("not running as an app");
        return;
    };
    s.update.stage = Stage::Installing;
    std::thread::spawn(move || {
        let done = update::install_app(&archive, &bundle, &release.version);
        if done.is_ok() {
            let _ = std::fs::remove_file(&archive);
        }
        me.update(move |s: &mut Studio, _| match done {
            Ok(()) => installed(s, bundle),
            Err(why) => {
                s.update.install_failed(&why);
                mark(s);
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

/// Nothing going on that a relaunch would cut short: no take, no file being
/// transcribed, no meeting being recorded, written up or summed up.
fn at_rest(s: &Studio) -> bool {
    let meetings = &s.status.meetings;
    s.status.phase == Phase::Idle
        && s.status.file.is_none()
        && meetings.recording.is_none()
        && meetings.writing.is_empty()
        && s.held.summing.is_none()
}

/// At rest, and no window open: an update may install itself.
fn idle(s: &Studio) -> bool {
    at_rest(s) && !s.open
}

/// Once a minute: the launch and daily checks, and an install that was
/// waiting for a quiet moment.
pub fn tick(s: &mut Studio) {
    s.tend_models();
    settle(s);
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
    // Whatever is known already: a version found last week may have been
    // followed by another.
    if due {
        check_now(s, false);
        return;
    }
    // Automatic installs switched on after the update was found. One that
    // failed waits for the next check.
    if s.update.trouble.is_none()
        && s.update.stage == Stage::Available
        && s.cfg.updates.install
        && s.update.installable()
    {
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
        // What the last look found is known before this run looks again.
        me.update(|s: &mut Studio, _| {
            if s.update.release.is_none() {
                s.update = Update::remembered();
                mark(s);
            }
        });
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
/// "failed", "offline" (no answer from the last check), "manual" (an update this copy can only point to), "brew" (one
/// Homebrew installs).
pub fn demo(stage: &str) -> Update {
    let release = Release {
        product: Product::App,
        version: "9.9.0".into(),
        notes: "### New\n- Words show on the overlay while you talk\n- Meetings: your microphone and the call in one transcript\n### Fixed\n- The first take after a restart no longer waits for the model".into(),
        date: "2026-12-01".into(),
        page: Product::App.releases_page(),
        url: "https://github.com/egesecgin/wrat-app/releases/download/v9.9.0/Wrat.zip".into(),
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
        "available" | "manual" | "brew" => {
            u.stage = Stage::Available;
            u.release = Some(release);
            if stage == "manual" {
                u.blocker = Some("This copy is not signed by a developer".into());
            }
            u.brew = stage == "brew";
        }
        "downloading" => {
            u.stage = Stage::Downloading(4_100_000, 9_400_000);
            u.release = Some(release);
        }
        "failed" => {
            u.release = Some(release);
            u.install_failed(
                "the update was refused: it is not signed by the developer of this copy",
            );
        }
        "offline" => {
            u.stage = Stage::Failed;
            u.missed = Some("No connection".into());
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
        s.setup = None;
        s.go(crate::studio::Tab::About);
        // Already known: go straight to it.
        if s.update.newer().is_none() {
            check_now(s, true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline(known: Option<&str>) -> Unchecked {
        Unchecked {
            why: "no connection".into(),
            known: known.map(str::to_string),
        }
    }

    #[test]
    fn a_check_without_an_answer_is_not_up_to_date() {
        let mut u = Update::default();
        u.found(Err(offline(None)), Stage::Unchecked);
        assert_eq!((&u.stage, u.newer()), (&Stage::Failed, None));
        assert_eq!(u.line(), "Could not check");
        assert_eq!(unanswered("Dns Failed"), "No connection");
        assert_eq!(unanswered("server said 503"), "Server said 503");
        // What an earlier run found is known all the same.
        u.found(Err(offline(Some("9.0.0"))), Stage::Failed);
        assert_eq!((&u.stage, u.newer()), (&Stage::Available, Some("9.0.0")));
        assert_eq!(u.missed.as_deref(), Some("No connection"));
    }

    fn newer(version: &str) -> Result<Found, Unchecked> {
        let mut r = demo("available").release.expect("a made-up release");
        r.version = version.into();
        Ok(Found::Newer(r))
    }

    /// The owner's copy sat two versions behind: found, refused, and gone
    /// from sight again. Once found, a version stays on show until it is
    /// here.
    #[test]
    fn a_version_that_is_out_stays_on_show() {
        let mut u = Update::default();
        assert_eq!(u.newer(), None);
        u.found(newer("9.0.0"), Stage::Unchecked);
        assert_eq!(u.newer(), Some("9.0.0"));
        // Offline the next day: still known, and why it could not look.
        let before = u.stage.clone();
        u.found(Err(offline(None)), before);
        assert_eq!((u.newer(), u.failure()), (Some("9.0.0"), None));
        assert_eq!(u.missed.as_deref(), Some("No connection"));
        assert_eq!(u.stage, Stage::Available);
        // A later one takes its place, with a clean slate.
        u.found(newer("9.1.0"), Stage::Available);
        assert_eq!((u.newer(), u.failure()), (Some("9.1.0"), None));
        assert_eq!(u.missed, None);
        // Installed by hand: nothing left to say.
        u.found(Ok(Found::UpToDate), Stage::Available);
        assert_eq!((u.newer(), &u.stage), (None, &Stage::UpToDate));
    }

    #[test]
    fn a_refused_install_leaves_a_trace_and_is_not_tried_again() {
        let mut u = Update::default();
        u.found(newer("9.0.0"), Stage::Unchecked);
        assert!(u.installable());
        u.install_failed("the update was refused: signed by someone else");
        assert_eq!(
            u.failure(),
            Some("The update was refused: signed by someone else")
        );
        assert_eq!(u.newer(), Some("9.0.0"), "the mark stays");
        assert!(!u.installable());
        // The next daily check finds the same one: still refused, still said.
        u.found(newer("9.0.0"), Stage::Available);
        assert!(!u.installable() && u.failure().is_some());
        // The one after it may well be fine.
        u.found(newer("9.0.1"), Stage::Available);
        assert!(u.installable() && u.failure().is_none());
    }

    #[test]
    fn a_download_that_broke_off_can_be_tried_again() {
        let mut u = Update::default();
        u.found(newer("9.0.0"), Stage::Unchecked);
        u.download_failed("the connection was lost");
        assert_eq!(u.failure(), Some("The connection was lost"));
        assert!(u.installable());
    }

    #[test]
    fn only_a_copy_homebrew_put_here_is_homebrews() {
        assert!(!from_homebrew(None));
        assert!(!from_homebrew(Some(std::path::Path::new(
            "/nowhere/Wrat.app"
        ))));
    }

    fn studio() -> Studio {
        crate::test_home();
        Studio::new(
            wrat_core::config::Config::default(),
            rune::Pixels::new(),
            rune::LiveText::new("0:00"),
        )
    }

    /// An update never installs itself while a meeting is recorded or
    /// written up.
    #[test]
    fn a_meeting_keeps_an_update_waiting() {
        let mut s = studio();
        s.open = false;
        assert!(idle(&s));
        for flag in ["meeting", "writing"] {
            s.status.meetings = Default::default();
            crate::session::demo_meeting(&mut s.status.meetings, &[flag]);
            assert!(!idle(&s), "{flag}");
        }
    }

    /// A take begun while the update was being installed is finished first;
    /// then the new version opens, whether or not the window is.
    #[test]
    fn a_take_begun_during_the_install_is_finished_first() {
        let mut s = studio();
        let (tx, rx) = std::sync::mpsc::channel();
        s.tx = Some(tx);
        s.open = true;
        let quit = || rx.try_iter().any(|cmd| matches!(cmd, Cmd::Quit));
        s.status.phase = Phase::Recording;
        installed(&mut s, "/Applications/Wrat.app".into());
        assert!(!quit() && s.update.busy());
        let mut status = s.status.clone();
        status.phase = Phase::Idle;
        crate::session::demo_meeting(&mut status.meetings, &["meeting"]);
        s.set_status(status.clone());
        assert!(!quit(), "a meeting goes on");
        status.meetings = Default::default();
        s.set_status(status);
        assert!(quit());
        assert_eq!(s.update.reopen, None);
    }
}
