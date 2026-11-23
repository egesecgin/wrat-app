//! The main window: record, read back, and make it yours. Everything the
//! terminal app spreads over settings, look, clean-up and history screens,
//! as one window with real controls: pickers that open a menu, switches you
//! click, a shortcut recorder that hears the keys a terminal never sees.

use crate::capsule::srgb;
use crate::session::{Cmd, FileStage, Phase, Status, PREVIEW};
use crate::viz;
use rune::tok::{self, motion, radius, space, type_, TextStyle, Theme};
use rune::{col, el, row, text, text_input, Color, Cx, El, Key, KeyEvent, Pixels, PopupMenu, ScrollSpec, TextEdit, Tx};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;
use wrat_core::config::Config;
use wrat_core::hotkeys::{self, Listener};
use wrat_core::onboard::Combo;
use wrat_core::access::{self, Pane, State};
use wrat_core::{audio, engine, history, polish};

mod cleanup;
mod controls;
mod history_page;
mod home;
pub mod login;
mod look;
mod permissions;
mod recorder;
mod shortcuts;
mod speech;
#[cfg(test)]
mod tests;

use cleanup::*;
use history_page::*;
use home::*;
use look::*;
use permissions::*;
pub use recorder::{on_key, poll};
use shortcuts::*;
use speech::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    History,
    Look,
    Engine,
    Shortcuts,
    Cleanup,
    Access,
}

const TABS: [(Tab, &str, &str); 7] = [
    (Tab::Home, "home", "Dictate"),
    (Tab::History, "history", "History"),
    (Tab::Look, "look", "Look"),
    (Tab::Engine, "engine", "Speech"),
    (Tab::Shortcuts, "shortcuts", "Shortcuts"),
    (Tab::Cleanup, "cleanup", "Post-processing"),
    (Tab::Access, "access", "Permissions"),
];

/// The four hotkeys, in config order.
const SLOTS: [(&str, &str); 4] = [
    ("Dictate", "the source set under Speech"),
    ("System audio", "what the computer is playing"),
    ("Mic + system", "both at once"),
    ("Voice command", "an instruction for the selected text"),
];

pub struct Studio {
    pub cfg: Config,
    pub status: Status,
    pub tab: Tab,
    /// wrat opens when you log in.
    pub at_login: bool,
    /// The microphone's answer and whether Accessibility is given, as last read.
    pub access: (State, bool),
    /// The .app this runs from: what gets dragged into a list in System Settings.
    pub bundle: Option<std::path::PathBuf>,
    /// The main window is open, on screen (not hidden, minimised or covered
    /// whole), and the one with the keyboard.
    pub open: bool,
    pub shown: bool,
    pub focused: bool,
    pub history: Vec<history::Entry>,
    /// The main window's living graph, and how wide it was laid out.
    pub preview: Pixels,
    preview_w: f32,
    pub tx: Option<Sender<Cmd>>,
    /// Push the look to the capsule and the menu after a change.
    pub apply: Option<Arc<dyn Fn(&Config) + Send + Sync>>,
    pub listener: Option<Listener>,
    pub devices: Vec<String>,
    pub models: Vec<engine::ModelInfo>,
    pub api_key: TextEdit,
    pub instructions: TextEdit,
    /// Which hotkey is being recorded, if any, and the modifiers seen so far.
    pub capturing: Option<usize>,
    capture_mods: u64,
    /// One line of feedback under whatever was just changed.
    pub note: String,
    pub usage: (u64, usize),
    /// The history row that was just copied (it says so for a moment).
    pub copied: Option<usize>,
    pub show_raw: bool,
    /// The take's running clock, shared with the capsule.
    pub clock: rune::LiveText,
    /// Bring this window forward (the app was opened again while running).
    pub open_main: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The menu-bar item.
    pub tray: Option<crate::tray::Tray>,
    /// A handle on this very window, for work that reports back from a thread.
    pub me: Option<rune::AppHandle<Studio>>,
    /// What the clean-up backend offers, and whether that is being asked.
    pub polish_models: Vec<String>,
    pub polish_loading: bool,
    /// The backend has answered (or failed to) since it was chosen.
    pub polish_asked: bool,
    /// OpenRouter's list shows only its no-cost models.
    pub free_only: bool,
    /// The saved key's field is open for a new one.
    pub key_editing: bool,
    /// A speech model on its way down, or being loaded for the first time.
    pub download: Option<Arc<engine::Download>>,
    pub warm: Option<wrat_core::onboard::InstallJob>,
    /// What "Try it" came back with.
    pub trial: Option<Result<String, String>>,
    pub trial_running: bool,
    pub base_url: TextEdit,
    capture_keys: Vec<&'static str>,
    /// Reads the microphone's answer and whether Accessibility is given.
    /// The system's, except under test.
    pub probe_access: fn() -> (State, bool),
    /// Files are being dragged over the window.
    pub drop_over: bool,
}

fn system_access() -> (State, bool) {
    (access::microphone(), access::accessibility())
}

impl Studio {
    pub fn new(cfg: Config, preview: Pixels, clock: rune::LiveText) -> Studio {
        let mut s = Studio {
            api_key: TextEdit::new(""),
            instructions: TextEdit::new(cfg.polish.instructions.clone()),
            cfg,
            status: Status::default(),
            tab: Tab::Home,
            at_login: login::on(),
            access: system_access(),
            bundle: login::bundle(),
            open: false,
            shown: true,
            focused: true,
            history: Vec::new(),
            preview,
            preview_w: PREVIEW.0,
            tx: None,
            apply: None,
            listener: None,
            devices: Vec::new(),
            models: Vec::new(),
            capturing: None,
            capture_mods: 0,
            note: String::new(),
            usage: (0, 0),
            copied: None,
            show_raw: false,
            clock,
            open_main: None,
            tray: None,
            me: None,
            polish_models: Vec::new(),
            polish_loading: false,
            polish_asked: false,
            free_only: true,
            key_editing: false,
            download: None,
            warm: None,
            trial: None,
            trial_running: false,
            base_url: TextEdit::new(""),
            capture_keys: Vec::new(),
            probe_access: system_access,
            drop_over: false,
        };
        s.base_url = TextEdit::new(s.cfg.polish.base_url.clone());
        s.reload();
        s
    }

    /// Re-read what lives outside the config: devices, models, history.
    /// The speech engine in use: the one chosen, or (none chosen, or one
    /// this version doesn't know) the one wrat picks, the same pick a take
    /// makes.
    pub fn engine_id(&self) -> String {
        engine::resolve(&self.cfg)
    }

    pub fn reload(&mut self) {
        // Not the microphones: asking the system for them takes a third of a
        // second, and the picker asks when it is opened.
        self.models = engine::models(&self.engine_id());
        self.history = history::load();
        self.usage = history::recordings_usage();
    }

    /// The permissions this setup needs and does not have, by name.
    pub fn access_missing(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if !cfg!(target_os = "macos") {
            return missing;
        }
        if self.access.0 != State::Allowed && self.cfg.source() != "desktop" {
            missing.push("Microphone");
        }
        if self.cfg.auto_paste && !self.access.1 {
            missing.push("Accessibility");
        }
        missing
    }

    pub fn refresh_access(&mut self) -> bool {
        let now = (self.probe_access)();
        let changed = now != self.access;
        self.access = now;
        changed
    }

    /// The page in front has the sample graph on it: only then is it drawn.
    pub fn shows_graph(&self) -> bool {
        matches!(self.tab, Tab::Home | Tab::Look)
    }

    /// Draw the preview only while someone can be looking at it: the window
    /// is open, on screen, in front, and on a page with the graph.
    pub fn sync_preview(&self) {
        self.send(Cmd::Preview(self.open && self.shown && self.focused && self.shows_graph()));
    }

    /// The preview was laid out this wide: draw it at that width.
    fn preview_laid_out(&mut self, w: f32) {
        if (w - self.preview_w).abs() > 0.5 {
            self.preview_w = w;
            self.send(Cmd::PreviewWidth(w));
        }
    }

    pub fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    /// Ask the clean-up backend what models it has, off the UI thread.
    pub fn refresh_polish_models(&mut self) {
        self.polish_models.clear();
        if self.cfg.polish.backend.is_empty() {
            self.polish_loading = false;
            return;
        }
        let Some(me) = self.me.clone() else { return };
        self.polish_loading = true;
        self.polish_asked = false;
        let setup = polish::Setup::from_cfg(&self.cfg, None);
        let backend = self.cfg.polish.backend.clone();
        std::thread::spawn(move || {
            let models = polish::list_models(&setup);
            me.update(move |s: &mut Studio, _| {
                if s.cfg.polish.backend != backend {
                    return;
                }
                s.polish_loading = false;
                s.polish_asked = true;
                // Nothing chosen yet for this backend: start with a quick one
                // it really has, rather than a default it may not.
                if !s.cfg.polish.models.contains_key(&backend) && !models.iter().any(|m| m == polish::default_model(&backend)) {
                    if let Some(quick) = polish::pick_quick(&models) {
                        s.cfg.polish.models.insert(backend, quick);
                        s.changed();
                    }
                }
                s.polish_models = models;
            });
        });
    }

    /// Run the clean-up on a sample sentence and show what comes back.
    fn try_polish(&mut self) {
        let Some(me) = self.me.clone() else { return };
        if self.trial_running {
            return;
        }
        self.trial_running = true;
        self.trial = None;
        let mut setup = polish::Setup::from_cfg(&self.cfg, None);
        // What is in the field, saved or not: that is what is being tried.
        setup.instructions = self.instructions.text.trim().to_string();
        std::thread::spawn(move || {
            let (text, warning) = polish::run(TRIAL, &setup);
            me.update(move |s: &mut Studio, _| {
                s.trial_running = false;
                s.trial = Some(match warning {
                    Some(why) => Err(why),
                    None => Ok(text),
                });
            });
        });
    }

    /// A model was picked: use it, fetching it first if it isn't here.
    fn pick_model(&mut self, id: &str, tx: &mut Tx) {
        let Some(model) = self.models.iter().find(|m| m.id == id).cloned() else { return };
        let engine = self.engine_id();
        match model.status {
            engine::ModelStatus::NeedsDownload { url, dest } => {
                if self.download.is_none() {
                    self.download = Some(engine::Download::start(&engine, id, url, dest));
                    self.note.clear();
                    tx.wake_after(Duration::from_millis(120));
                }
            }
            engine::ModelStatus::AutoDownload => {
                self.cfg.models.insert(engine.clone(), id.to_string());
                self.changed();
                self.warm = Some(wrat_core::onboard::spawn_warm(engine, id.to_string()));
                self.note.clear();
                tx.wake_after(Duration::from_millis(300));
            }
            _ => {
                self.cfg.models.insert(engine, id.to_string());
                self.changed();
            }
        }
    }

    /// Transcribe these files (dropped anywhere, picked, opened with the
    /// app). The Dictate page shows them going through.
    pub fn transcribe_files(&mut self, files: &[std::path::PathBuf]) {
        if files.is_empty() {
            return;
        }
        self.send(Cmd::Files(files.to_vec()));
        self.tab = Tab::Home;
        self.note.clear();
        self.end_capture();
        self.sync_preview();
    }

    /// A setting changed: write it, tell the recorder, restyle the capsule.
    pub fn changed(&mut self) {
        self.cfg.save();
        self.send(Cmd::ConfigChanged);
        if let Some(apply) = &self.apply {
            apply(&self.cfg);
        }
    }

    /// (Re)register the global hotkeys from the config. Main thread only.
    pub fn listen(&mut self) {
        self.listener = None;
        self.send(Cmd::Hold(false));
        let Some(tx) = self.tx.clone() else { return };
        // The terminal app's daemon already holds these keys and passes them
        // on to us (see wrat-core's daemon). Listening as well would fire twice.
        if wrat_core::daemon::daemon_alive() {
            return;
        }
        match hotkeys::listen(&self.cfg, move |fired| {
            let _ = tx.send(Cmd::Fired(fired));
        }) {
            Ok(listener) => {
                if let Some(skipped) = listener.skipped.first() {
                    self.note = format!("Could not register {skipped}");
                }
                self.listener = Some(listener);
            }
            Err(e) if self.cfg.hotkeys().is_empty() => {
                let _ = e;
                self.note = "No shortcut set".into();
            }
            Err(e) => self.note = e,
        }
    }

    /// The daemon came or went: whoever holds the hotkeys now, hand them
    /// over. Not in the middle of recording a shortcut; that ends with a
    /// `listen` of its own.
    pub fn relisten(&mut self) {
        if self.capturing.is_none() {
            self.listen();
        }
    }

    /// Stop recording a shortcut, if one is being recorded: the shortcuts
    /// work again.
    pub fn end_capture(&mut self) {
        if self.capturing.take().is_some() {
            self.listen();
        }
    }

    fn slot(&self, i: usize) -> &Option<String> {
        match i {
            1 => &self.cfg.hotkey_desktop,
            2 => &self.cfg.hotkey_both,
            3 => &self.cfg.hotkey_command,
            _ => &self.cfg.hotkey,
        }
    }

    fn slot_mut(&mut self, i: usize) -> &mut Option<String> {
        match i {
            1 => &mut self.cfg.hotkey_desktop,
            2 => &mut self.cfg.hotkey_both,
            3 => &mut self.cfg.hotkey_command,
            _ => &mut self.cfg.hotkey,
        }
    }

    fn set_slot(&mut self, i: usize, combo: Option<Combo>) {
        let text = combo.as_ref().map(Combo::canonical);
        // One combo, one job: binding it here takes it away from wherever else
        // it was, or two hotkeys would fight over the same keys.
        if let Some(t) = &text {
            for other in 0..SLOTS.len() {
                if self.slot(other).as_deref() == Some(t.as_str()) {
                    *self.slot_mut(other) = None;
                }
            }
        }
        *self.slot_mut(i) = text;
        self.note = match &combo {
            Some(c) => format!("{} is now {}", SLOTS[i].0, crate::capsule::pretty(c)),
            None => format!("{} has no shortcut", SLOTS[i].0),
        };
        self.capturing = None;
        self.changed();
        self.listen();
    }

    fn dark(&self, cx: &Cx<Studio>) -> bool {
        match self.cfg.desk.appearance.as_str() {
            "dark" => true,
            "light" => false,
            _ => cx.system_dark(),
        }
    }
}

/// The native file picker, for one audio or video file to transcribe.
pub fn pick_file(tx: &mut Tx) {
    let options = rune::FileDialogOptions { title: "Transcribe a file".into(), ..Default::default() }.filter("Audio or video", &wrat_core::media::extensions());
    tx.open_file(options, |s: &mut Studio, picked, _| match picked {
        Ok(Some(path)) => s.transcribe_files(&[path]),
        Ok(None) => {}
        Err(e) => s.note = e.to_string(),
    });
}

/// The folder kept recordings go to, in Finder.
pub fn open_recordings() {
    let dir = history::recordings_dir();
    let _ = std::fs::create_dir_all(&dir);
    history::reveal(&dir);
}

/// The settings file, in the text editor: it is plain JSON, made to be
/// edited by hand.
pub fn open_settings(cfg: &mut Config) {
    let Some(path) = Config::path() else { return };
    if !path.exists() {
        cfg.save();
    }
    wrat_core::paste::open_file(&path);
}

/// Everything a control needs to paint itself.
#[derive(Clone, Copy)]
struct Ink {
    t: Theme,
    accent: Color,
    hair: f32,
    dark: bool,
}

pub fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let dark = s.dark(cx);
    let pal = wrat_core::palette::by_name(&s.cfg.theme);
    let p = Ink {
        t: tok::theme(dark),
        accent: srgb(pal.rgb(if dark { 0.72 } else { 0.62 })),
        hair: 1.0 / cx.env().scale,
        dark,
    };
    let page = match s.tab {
        Tab::Home => home(s, p),
        Tab::History => history_page(s, p),
        Tab::Look => look(s, p),
        Tab::Engine => speech(s, p),
        Tab::Shortcuts => shortcuts(s, p),
        Tab::Cleanup => cleanup(s, p),
        Tab::Access => access_page(s, p),
    };
    row()
        .key("window")
        .role("window")
        .w_full()
        .h_full()
        .fill(p.t.bg)
        // A file dropped anywhere, on any page, is transcribed.
        .on_drop_files(|s: &mut Studio, files, _| s.transcribe_files(files))
        .on_drop_hover(|s: &mut Studio, over, _| s.drop_over = over)
        .border(if s.drop_over { 2.0 } else { 0.0 }, p.accent)
        .child(sidebar(s, p))
        .child(
            col().key("page").grow(1.0).h_full().min_h(0.0).child(
                col()
                    .key("scroll")
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(col().key(format!("content-{:?}", s.tab)).px(space::S6).pt(22.0).pb(space::S6).gap(18.0).child(page)),
            ),
        )
}

fn sidebar(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let mut nav = col().key("nav").role("list").gap(2.0);
    for (tab, key, title) in TABS {
        let on = s.tab == tab;
        nav = nav.child(
            row()
                .key(key)
                .role("tab")
                .label(title)
                .checked(on)
                .focusable(true)
                .h(30.0)
                .px(10.0)
                .center_y()
                .radius(radius::MD)
                .fill(if on { t.hover } else { Color::TRANSPARENT })
                .hover(t.hover)
                .on_press_tx(move |s: &mut Studio, tx: &mut Tx| {
                    s.tab = tab;
                    s.refresh_access();
                    s.sync_preview();
                    // Walked away mid-recording: the shortcuts work again.
                    s.end_capture();
                    s.note.clear();
                    if tab == Tab::History {
                        s.history = history::load();
                        s.usage = history::recordings_usage();
                    }
                    if tab == Tab::Cleanup {
                        s.instructions = TextEdit::new(s.cfg.polish.instructions.clone());
                        s.base_url = TextEdit::new(s.cfg.polish.base_url.clone());
                        s.refresh_polish_models();
                    }
                    if tab == Tab::Engine {
                        s.models = engine::models(&s.engine_id());
                    }
                    tx.color_motion(motion::SNAPPY);
                })
                .child(text(title).font(if on { type_::TITLE } else { type_::BODY }).color(if on { t.text } else { t.text_secondary })),
        );
    }
    let (dot, state) = match &s.status.phase {
        Phase::Recording => (rune::oklch(0.66, 0.22, 25.0), "Recording".to_string()),
        Phase::Transcribing { .. } => (p.accent, "Transcribing".to_string()),
        Phase::Failed(_) => (rune::oklch(0.8, 0.15, 80.0), "Something went wrong".to_string()),
        _ if s.status.file.is_some() => (p.accent, "Transcribing a file".to_string()),
        _ => (rune::oklch(0.74, 0.17, 150.0), "Ready".to_string()),
    };
    col()
        .key("sidebar")
        .w(176.0)
        .h_full()
        .px(space::S3)
        .pt(46.0)
        .pb(space::S3)
        .gap(space::S3)
        .border_sides([0.0, p.hair, 0.0, 0.0], t.separator)
        .child(
            row().key("brand").px(10.0).gap(8.0).center_y().child(crate::capsule::mark(p.accent, 17.0)).child(
                text("wrat").font(TextStyle::new(15.0, 650.0)).color(t.text),
            ),
        )
        .child(nav)
        .child(el().key("fill").grow(1.0))
        .child(
            row()
                .key("state")
                .px(10.0)
                .gap(8.0)
                .center_y()
                .child(el().key("state-dot").size(7.0, 7.0).radius(3.5).fill(dot))
                .child(text(state).key("state-text").font(type_::LABEL).color(t.text_secondary)),
        )
}

/// The speech model by the name the model list gives it, the same on every
/// page.
fn model_label(s: &Studio) -> String {
    let id = s.cfg.model_for(&s.engine_id());
    match s.models.iter().find(|m| m.id == id) {
        Some(m) => m.label.clone(),
        None => id.rsplit('/').next().unwrap_or(&id).to_string(),
    }
}
