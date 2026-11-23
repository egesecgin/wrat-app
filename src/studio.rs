//! The main window: record, read back, and make it yours. Everything the
//! terminal app spreads over settings, look, clean-up and history screens,
//! as one window with real controls: pickers that open a menu, switches you
//! click, a shortcut recorder that hears the keys a terminal never sees.

use crate::capsule::srgb;
use crate::session::{Cmd, Phase, Status, STAGE};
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
    /// The main window is open.
    pub open: bool,
    pub history: Vec<history::Entry>,
    pub stage: Pixels,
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
    /// Whatever must stay alive as long as the app does (the menu-bar item).
    pub keep: Vec<Box<dyn std::any::Any>>,
    /// A handle on this very window, for work that reports back from a thread.
    pub me: Option<rune::AppHandle<Studio>>,
    /// What the clean-up backend offers, and whether that is being asked.
    pub polish_models: Vec<String>,
    pub polish_loading: bool,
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
}

impl Studio {
    pub fn new(cfg: Config, stage: Pixels, clock: rune::LiveText) -> Studio {
        let mut s = Studio {
            api_key: TextEdit::new(""),
            instructions: TextEdit::new(cfg.polish.instructions.clone()),
            cfg,
            status: Status::default(),
            tab: Tab::Home,
            at_login: login::on(),
            access: (access::microphone(), access::accessibility()),
            bundle: login::bundle(),
            open: false,
            history: Vec::new(),
            stage,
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
            keep: Vec::new(),
            me: None,
            polish_models: Vec::new(),
            polish_loading: false,
            free_only: true,
            key_editing: false,
            download: None,
            warm: None,
            trial: None,
            trial_running: false,
            base_url: TextEdit::new(""),
            capture_keys: Vec::new(),
        };
        s.base_url = TextEdit::new(s.cfg.polish.base_url.clone());
        s.reload();
        s
    }

    /// Re-read what lives outside the config: devices, models, history.
    pub fn reload(&mut self) {
        // Not the microphones: asking the system for them takes a third of a
        // second, and the picker asks when it is opened.
        self.models = engine::models(&self.cfg.engine);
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
        let now = (access::microphone(), access::accessibility());
        let changed = now != self.access;
        self.access = now;
        changed
    }

    /// The page in front has the sample graph on it: only then is it drawn.
    pub fn shows_graph(&self) -> bool {
        matches!(self.tab, Tab::Home | Tab::Look)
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
        let setup = polish::Setup::from_cfg(&self.cfg, None);
        let backend = self.cfg.polish.backend.clone();
        std::thread::spawn(move || {
            let models = polish::list_models(&setup);
            me.update(move |s: &mut Studio, _| {
                if s.cfg.polish.backend != backend {
                    return;
                }
                s.polish_loading = false;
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
        let engine = self.cfg.engine.clone();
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

    fn slot(&self, i: usize) -> &Option<String> {
        match i {
            1 => &self.cfg.hotkey_desktop,
            2 => &self.cfg.hotkey_both,
            3 => &self.cfg.hotkey_command,
            _ => &self.cfg.hotkey,
        }
    }

    fn set_slot(&mut self, i: usize, combo: Option<Combo>) {
        let text = combo.as_ref().map(Combo::canonical);
        // One combo, one job: binding it here takes it away from wherever else
        // it was, or two hotkeys would fight over the same keys.
        if let Some(t) = &text {
            for slot in [&mut self.cfg.hotkey, &mut self.cfg.hotkey_desktop, &mut self.cfg.hotkey_both, &mut self.cfg.hotkey_command] {
                if slot.as_deref() == Some(t.as_str()) {
                    *slot = None;
                }
            }
        }
        match i {
            1 => self.cfg.hotkey_desktop = text,
            2 => self.cfg.hotkey_both = text,
            3 => self.cfg.hotkey_command = text,
            _ => self.cfg.hotkey = text,
        }
        self.note = match &combo {
            Some(c) => format!("{} is now {}", SLOTS[i].0, crate::capsule::pretty(c)),
            None => format!("{} has no shortcut", SLOTS[i].0),
        };
        self.capturing = None;
        self.changed();
        self.listen();
        // A daemon from the terminal app would answer the same keys.
        if wrat_core::service::is_installed() {
            let _ = wrat_core::service::restart();
        }
    }

    fn dark(&self, cx: &Cx<Studio>) -> bool {
        match self.cfg.desk.appearance.as_str() {
            "dark" => true,
            "light" => false,
            _ => cx.system_dark(),
        }
    }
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
                    s.send(Cmd::Preview(s.shows_graph()));
                    if s.capturing.take().is_some() {
                        // Walked away mid-recording: the shortcuts work again.
                        s.listen();
                    }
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
                        s.models = engine::models(&s.cfg.engine);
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

// ── pages ───────────────────────────────────────────────────────────────────

fn heading(p: Ink, title: &str, aside: &str) -> El {
    col()
        .key("heading")
        .gap(3.0)
        .child(text(title).key("title").font(TextStyle::new(20.0, 650.0)).color(p.t.text))
        .children((!aside.is_empty()).then(|| text(aside.to_string()).key("aside").font(type_::BODY).color(p.t.text_secondary).wrap()))
}

fn home(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let recording = s.status.phase == Phase::Recording;
    let busy = matches!(s.status.phase, Phase::Transcribing { .. });
    let hint = s.cfg.hotkey.as_deref().and_then(Combo::parse).map(|c| crate::capsule::pretty(&c)).unwrap_or_default();
    let label = match &s.status.phase {
        Phase::Recording => "Stop".to_string(),
        Phase::Transcribing { polishing: true } => "Cleaning up…".to_string(),
        Phase::Transcribing { .. } => "Transcribing…".to_string(),
        _ if hint.is_empty() => "Start dictation".to_string(),
        _ => format!("Start dictation  ·  {hint}"),
    };
    // The stage is always dark, like the capsule: the graphs are light on dark.
    let stage = col()
        .key("stage")
        .w_full()
        .radius(16.0)
        .fill(rune::oklch(0.16, 0.012, 285.0))
        .border(p.hair, Color::WHITE.alpha(0.08))
        .py(18.0)
        .gap(14.0)
        .items_center()
        .child(el().key("stage-graph").size(STAGE.0, STAGE.1).pixels(&s.stage))
        .child(
            row()
                .key("record")
                .role("button")
                .label(label.clone())
                .focusable(true)
                .h(38.0)
                .px(20.0)
                .gap(9.0)
                .center()
                .radius(19.0)
                .fill(if recording { rune::oklch(0.6, 0.21, 25.0) } else { p.accent })
                .opacity(if busy { 0.6 } else { 1.0 })
                .press(Color::BLACK.alpha(0.12))
                .on_press(|s: &mut Studio| s.send(Cmd::Toggle(None)))
                .child(el().key("record-dot").size(9.0, 9.0).radius(if recording { 2.0 } else { 4.5 }).fill(Color::WHITE))
                .child(text(label).key("record-label").font(TextStyle::new(13.5, 600.0)).color(Color::WHITE))
                .children(recording.then(|| {
                    text("0:00").key("record-clock").live_text(&s.clock).font(TextStyle::new(13.5, 600.0).features("'tnum' 1")).color(Color::WHITE.alpha(0.85))
                })),
        );

    let engine_line = format!(
        "{}  ·  {}  ·  {}",
        engine::label(&s.cfg.engine),
        short_model(&s.cfg),
        match s.cfg.source() {
            "desktop" => "system audio".to_string(),
            "both" => "mic + system audio".to_string(),
            _ => s.cfg.device.clone().unwrap_or_else(|| "default microphone".into()),
        }
    );

    let mut page = col().key("home").gap(16.0).child(stage).child(
        text(engine_line).key("engine-line").font(type_::LABEL).color(t.text_secondary),
    );
    let missing = s.access_missing();
    if !missing.is_empty() {
        let tint = rune::oklch(0.8, 0.15, 80.0);
        page = page.child(
            row()
                .key("access-needed")
                .w_full()
                .px(space::S3)
                .py(8.0)
                .gap(space::S2)
                .center_y()
                .radius(radius::LG)
                .fill(tint.alpha(if p.dark { 0.12 } else { 0.16 }))
                .border(p.hair, tint.alpha(0.4))
                .child(text(format!("Not allowed yet: {}", missing.join(", "))).font(TextStyle::new(12.5, 450.0).lh(18.0)).color(t.text).grow(1.0))
                .child(button(p, "fix-access", "Set up", |s: &mut Studio| {
                    s.tab = Tab::Access;
                    s.send(Cmd::Preview(false));
                })),
        );
    }
    if let Phase::Failed(why) = &s.status.phase {
        page = page.child(banner(p, "error", why, rune::oklch(0.8, 0.15, 80.0)));
    } else if let Some(notice) = &s.status.notice {
        page = page.child(banner(p, "notice", notice, p.accent));
    }
    if let Some(warning) = &s.status.warning {
        page = page.child(banner(p, "warning", warning, rune::oklch(0.8, 0.15, 80.0)));
    }
    if let Err(why) = engine::available(&s.cfg.engine, s.cfg.api_key_for(&s.cfg.engine).as_deref()) {
        page = page.child(banner(p, "engine-missing", &format!("{}: {why}", engine::label(&s.cfg.engine)), rune::oklch(0.8, 0.15, 80.0)));
    }
    if let Some(last) = &s.status.last {
        let showing = if s.show_raw { s.status.raw.as_deref().unwrap_or(last) } else { last };
        let mut actions = row().key("last-actions").gap(space::S2).child(button(p, "copy-last", "Copy again", |s: &mut Studio| {
            if let Some(t) = &s.status.last {
                let _ = wrat_core::clipboard::copy(t);
                s.note = "Copied".into();
            }
        }));
        if s.status.raw.is_some() {
            actions = actions.child(button(p, "raw", if s.show_raw { "Show cleaned up" } else { "Show what I said" }, |s: &mut Studio| {
                s.show_raw = !s.show_raw
            }));
        }
        page = page.child(
            card(p, "last")
                .padding(14.0)
                .gap(12.0)
                .child(text("Last take").font(type_::SECTION).color(t.text_secondary))
                .child(text(showing.to_string()).key("last-text").font(TextStyle::new(14.0, 400.0).lh(21.0)).color(t.text).wrap().selectable(true))
                .child(actions),
        );
    } else {
        page = page.child(
            text("Press the shortcut to start, press it again to finish. Hold it to record only while it is held.")
                .key("intro")
                .font(TextStyle::new(13.0, 400.0).lh(20.0))
                .color(t.text_secondary)
                .wrap(),
        );
    }
    page.children((!s.note.is_empty()).then(|| note(p, &s.note)))
}

fn history_page(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let mut list = col().key("entries").gap(space::S2);
    if s.history.is_empty() {
        list = list.child(text("Nothing yet. Your transcripts will collect here.").font(type_::BODY).color(t.text_secondary));
    }
    // The newest hundred: history is for "what did I say this morning", and a
    // year of takes as one flat list helps nobody.
    for (i, entry) in s.history.iter().take(100).enumerate() {
        let text_owned = entry.text.clone();
        let copied = s.copied == Some(i);
        list = list.child(
            col()
                .key(format!("entry{i}"))
                .role("button")
                .label("Copy this transcript")
                .focusable(true)
                .padding(12.0)
                .gap(5.0)
                .radius(radius::LG)
                .fill(t.card)
                .border(p.hair, if copied { p.accent } else { t.card_border })
                .hover(t.hover)
                .on_press(move |s: &mut Studio| {
                    if wrat_core::clipboard::copy(&text_owned).is_ok() {
                        s.copied = Some(i);
                    }
                })
                .child(
                    row()
                        .key("meta")
                        .justify_between()
                        .child(text(when(entry.timestamp)).font(type_::LABEL).color(t.text_secondary))
                        .child(text(if copied { "Copied".to_string() } else { engine::label(&entry.engine).to_string() }).font(type_::LABEL).color(if copied { p.accent } else { t.text_secondary })),
                )
                .child(text(entry.text.clone()).key("text").font(TextStyle::new(13.0, 400.0).lh(19.0)).color(t.text).wrap().max_lines(3)),
        );
    }
    let (bytes, files) = s.usage;
    let keep = match s.cfg.keep_days {
        0 => "forever",
        7 => "7",
        _ => "30",
    };
    col()
        .key("history")
        .gap(16.0)
        .child(heading(p, "History", ""))
        .child(section(
            p,
            "recordings",
            "Recordings",
            vec![
                setting(p, "keep", "Keep recordings", "", toggle(p, s.cfg.keep_recordings), Some(|s: &mut Studio| {
                    s.cfg.keep_recordings = !s.cfg.keep_recordings;
                    s.changed();
                })),
                setting(p, "keep-for", "Keep them for", &format!("{files} files, {}", size(bytes)), segmented(p, "keep-for", &[("7", "7 days"), ("30", "30 days"), ("forever", "Forever")], keep, |s, v| {
                    s.cfg.keep_days = v.parse().unwrap_or(0);
                    s.changed();
                    if s.cfg.keep_days > 0 {
                        let gone = history::prune_recordings(s.cfg.keep_days);
                        s.usage = history::recordings_usage();
                        s.note = format!("Removed {gone} recordings older than {} days", s.cfg.keep_days);
                    }
                }), None),
                setting(p, "folder", "Recordings folder", "", button(p, "open-folder", "Show in Finder", |_: &mut Studio| {
                    let dir = history::recordings_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    history::reveal(&dir);
                }), None),
            ],
        ))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(list)
}

fn look(s: &Studio, p: Ink) -> El {
    let d = &s.cfg.desk;
    let stage = col()
        .key("look-stage")
        .w_full()
        .radius(16.0)
        .fill(rune::oklch(0.16, 0.012, 285.0))
        .border(p.hair, Color::WHITE.alpha(0.08))
        .py(14.0)
        .items_center()
        .child(el().key("stage-graph").size(STAGE.0, STAGE.1).pixels(&s.stage));
    let mut swatches = row().key("swatches").role("radiogroup").gap(8.0);
    for pal in wrat_core::palette::PALETTES.iter() {
        let name = pal.name;
        let on = s.cfg.theme == name;
        swatches = swatches.child(
            el().key(name)
                .role("radio")
                .label(name)
                .checked(on)
                .focusable(true)
                .size(34.0, 22.0)
                .radius(11.0)
                .linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, srgb(pal.rgb(0.3))), (0.55, srgb(pal.rgb(0.7))), (1.0, srgb(pal.rgb(0.97)))])
                .outline(if on { 2.0 } else { 0.0 }, 2.0, p.t.text)
                .on_press(move |s: &mut Studio| {
                    s.cfg.theme = name.to_string();
                    s.cfg.randomize = false;
                    s.changed();
                }),
        );
    }
    // Twelve views don't fit a segmented control: a block of chips instead.
    let mut views = row().key("views").role("radiogroup").flex_wrap().gaps(6.0, 6.0);
    for (id, title) in viz::VIEWS {
        let on = d.viz == id;
        views = views.child(
            row()
                .key(id)
                .role("radio")
                .label(title)
                .checked(on)
                .focusable(true)
                .h(26.0)
                .px(11.0)
                .center()
                .radius(13.0)
                .fill(if on { p.accent } else { p.t.control_track })
                .hover(if on { Color::TRANSPARENT } else { p.t.hover })
                .on_press(move |s: &mut Studio| {
                    s.cfg.desk.viz = id.to_string();
                    s.cfg.randomize = false;
                    s.changed();
                })
                .child(text(title).font(type_::LABEL).color(if on { Color::WHITE } else { p.t.text })),
        );
    }
    let done_title = match d.done.as_str() {
        "off" => "Off".to_string(),
        id => viz::DONE_FX.iter().find(|(fx, _)| *fx == id).map(|(_, name)| name.to_string()).unwrap_or_else(|| "Random".into()),
    };
    let mut page = col()
        .key("look")
        .gap(16.0)
        .child(heading(p, "Look", ""))
        .child(stage)
        .child(section(
            p,
            "graph",
            "Graph",
            vec![
                col().key("view").px(space::S3).py(10.0).gap(8.0).child(text("View").font(type_::BODY).color(p.t.text)).child(views),
                setting(p, "colors", "Colors", "", swatches, None),
                setting(p, "split", "Mic and system audio", "when both are recorded", segmented(p, "split", &[("one", "One graph"), ("two", "Side by side")], if s.cfg.desk.split { "two" } else { "one" }, |s, v| {
                    s.cfg.desk.split = v == "two";
                    s.changed();
                }), None),
                setting(p, "surprise", "Surprise me", "a different view and colors for every take", toggle(p, s.cfg.randomize), Some(|s: &mut Studio| {
                    s.cfg.randomize = !s.cfg.randomize;
                    s.changed();
                })),
                setting(p, "done", "When a take lands", "", picker(p, "done-pick", &done_title, |s: &mut Studio, tx: &mut Tx| {
                    let mut options = vec![("random".to_string(), "Random".to_string()), ("off".to_string(), "Off".to_string())];
                    options.extend(viz::DONE_FX.iter().map(|(id, name)| (id.to_string(), name.to_string())));
                    let current = s.cfg.desk.done.clone();
                    tx.popup_menu(PopupMenu::picker(options, &current), "done-pick", |s: &mut Studio, picked, _| {
                        if let Some(id) = picked {
                            s.cfg.desk.done = id.to_string();
                            s.changed();
                        }
                    });
                }), None),
            ],
        ))
        .child(section(
            p,
            "shape",
            "Shape",
            vec![setting(p, "mode", "Shown as", "", segmented(p, "mode", &[("pill", "Capsule"), ("stage", "Display")], &d.mode, |s, v| {
                s.cfg.desk.mode = v.to_string();
                s.changed();
            }), None)],
        ));
    let display = d.mode == "stage";
    let mut place = vec![if display {
        setting(p, "display-size", "Size", "", segmented(p, "display-size", &[("small", "Small"), ("medium", "Medium"), ("large", "Large")], display_id(d.stage), |s, v| {
            s.cfg.desk.stage = DISPLAYS.iter().find(|(id, _)| *id == v).map(|(_, size)| *size).unwrap_or(DISPLAYS[1].1);
            s.changed();
        }), None)
    } else {
        setting(p, "size", "Size", "", segmented(p, "size", &[("small", "Small"), ("medium", "Medium"), ("large", "Large")], &d.size, |s, v| {
            s.cfg.desk.size = v.to_string();
            s.changed();
        }), None)
    }];
    place.push(setting(p, "edge", "Edge", "", segmented(p, "edge", &[("top", "Top"), ("bottom", "Bottom")], &d.edge, |s, v| {
        s.cfg.desk.edge = v.to_string();
        s.changed();
    }), None));
    place.push(setting(p, "align", "Position", "", segmented(p, "align", &[("left", "Left"), ("center", "Center"), ("right", "Right")], &d.align, |s, v| {
        s.cfg.desk.align = v.to_string();
        s.changed();
    }), None));
    if !display {
        place.push(setting(p, "show", "Visible", "", segmented(p, "show", &[("recording", "While recording"), ("always", "Always")], &d.show, |s, v| {
            s.cfg.desk.show = v.to_string();
            s.changed();
        }), None));
    }
    page = page.child(section(p, "capsule", if display { "Display" } else { "Capsule" }, place));
    page.child(section(
        p,
        "window",
        "Appearance",
        vec![setting(p, "appearance", "Theme", "", segmented(p, "appearance", &[("system", "System"), ("light", "Light"), ("dark", "Dark")], &d.appearance, |s, v| {
            s.cfg.desk.appearance = v.to_string();
            s.changed();
        }), None)],
    ))
    .child(section(p, "app", "App", {
        let mut rows = vec![setting(p, "private", "Hide from screen sharing", "keeps it out of recordings and shared screens", toggle(p, d.private), Some(|s: &mut Studio| {
            s.cfg.desk.private = !s.cfg.desk.private;
            s.changed();
        }))];
        if cfg!(target_os = "macos") {
            rows.insert(0, setting(p, "login", "Open at login", "", toggle(p, s.at_login), Some(|s: &mut Studio| {
                match login::set(!s.at_login) {
                    Ok(()) => s.at_login = !s.at_login,
                    Err(why) => s.note = why,
                }
            })));
        }
        rows
    }))
    .children((!s.note.is_empty()).then(|| note(p, &s.note)))
}

/// Opening at login: a launch agent that opens the app, there or not.
mod login {
    use std::path::PathBuf;

    const LABEL: &str = "dev.wrat.desk.login";

    fn plist() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
    }

    pub fn on() -> bool {
        plist().is_some_and(|p| p.exists())
    }

    /// The .app this binary runs from, if it runs from one.
    pub fn bundle() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from)
    }

    pub fn set(on: bool) -> Result<(), String> {
        let path = plist().ok_or("No home folder to put the login item in")?;
        if !on {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let app = bundle().ok_or("Open at login needs wrat to run as an app")?;
        let app = app.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;");
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{LABEL}</string>\n  <key>ProgramArguments</key>\n  <array><string>/usr/bin/open</string><string>-g</string><string>{app}</string></array>\n  <key>RunAtLoad</key><true/>\n</dict>\n</plist>\n"
        );
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, body).map_err(|e| e.to_string())
    }
}

/// The display's sizes, in points.
const DISPLAYS: [(&str, (f32, f32)); 3] = [("small", (280.0, 210.0)), ("medium", (380.0, 290.0)), ("large", (540.0, 400.0))];

fn display_id(size: (f32, f32)) -> &'static str {
    match size.0 {
        w if w < 330.0 => "small",
        w if w < 460.0 => "medium",
        _ => "large",
    }
}

/// One line per model for the picker: its name, what it is, and whether it is
/// here yet.
fn model_line(m: &engine::ModelInfo) -> String {
    let state = match &m.status {
        engine::ModelStatus::NeedsDownload { .. } => "  ·  download",
        engine::ModelStatus::AutoDownload => "  ·  downloads on first use",
        _ => "",
    };
    if m.detail.is_empty() { format!("{}{state}", m.label) } else { format!("{}  ·  {}{state}", m.label, m.detail) }
}

fn speech(s: &Studio, p: Ink) -> El {
    let cloud = engine::is_cloud(&s.cfg.engine);
    let ready = engine::available(&s.cfg.engine, s.cfg.api_key_for(&s.cfg.engine).as_deref());
    let model = s.models.iter().find(|m| m.id == s.cfg.model_for(&s.cfg.engine)).map(|m| m.label.clone()).unwrap_or_else(|| short_model(&s.cfg));
    let mut engine_rows = vec![
        setting(p, "engine", "Engine", if cloud { "cloud" } else { "on this device" }, picker(p, "engine-pick", engine::label(&s.cfg.engine), |s: &mut Studio, tx: &mut Tx| {
            let options: Vec<(String, String)> = engine::ENGINES
                .iter()
                .map(|id| (id.to_string(), format!("{}  ·  {}", engine::label(id), if engine::is_cloud(id) { "cloud" } else { "on device" })))
                .collect();
            tx.popup_menu(PopupMenu::picker(options, &s.cfg.engine), "engine-pick", |s: &mut Studio, picked, _| {
                if let Some(id) = picked {
                    s.cfg.engine = id.to_string();
                    s.models = engine::models(&s.cfg.engine);
                    s.api_key = TextEdit::new("");
                    s.note.clear();
                    s.changed();
                }
            });
        }), None),
        setting(p, "model", "Model", "", picker(p, "model-pick", &model, |s: &mut Studio, tx: &mut Tx| {
            s.models = engine::models(&s.cfg.engine);
            let options: Vec<(String, String)> = s.models.iter().map(|m| (m.id.clone(), model_line(m))).collect();
            let current = s.cfg.model_for(&s.cfg.engine);
            tx.popup_menu(PopupMenu::picker(options, &current), "model-pick", |s: &mut Studio, picked, tx| {
                if let Some(id) = picked {
                    s.pick_model(id, tx);
                }
            });
        }), None),
    ];
    if let Some(dl) = &s.download {
        let done = dl.progress().unwrap_or(0.0) as f32;
        engine_rows.push(
            col()
                .key("download")
                .px(space::S3)
                .py(10.0)
                .gap(7.0)
                .child(
                    row()
                        .key("download-words")
                        .justify_between()
                        .child(text(format!("Downloading {}", dl.model_id)).font(type_::LABEL).color(p.t.text))
                        .child(text(format!("{:.0}%", done * 100.0)).font(TextStyle::new(12.0, 500.0).features("'tnum' 1")).color(p.t.text_secondary)),
                )
                .child(
                    el().key("track").w_full().h(4.0).radius(2.0).fill(p.t.control_track).child(
                        el().key("fill").h(4.0).w((STAGE.0 * done).max(4.0)).max_w(STAGE.0).radius(2.0).fill(p.accent),
                    ),
                ),
        );
    } else if s.warm.is_some() {
        engine_rows.push(hint_row(p, "warm", "Getting the model ready. The first time takes a few minutes."));
    }
    if let Err(why) = &ready {
        if cloud {
            engine_rows.push(key_row(p, "key-row", &s.api_key, "API key", |s: &mut Studio| &mut s.api_key, |s: &mut Studio| {
                let key = s.api_key.text.trim().to_string();
                if key.is_empty() {
                    return;
                }
                let engine = s.cfg.engine.clone();
                s.cfg.api_keys.insert(engine, key);
                s.api_key = TextEdit::new("");
                s.note = "Key saved".into();
                s.changed();
            }));
        } else if s.download.is_none() && s.warm.is_none() {
            engine_rows.push(hint_row(p, "why", why));
        }
    }
    let lang = s.cfg.language_label().to_string();
    col()
        .key("speech")
        .gap(16.0)
        .child(heading(p, "Speech", ""))
        .child(section(p, "engine", "Engine", engine_rows))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(
            p,
            "input",
            "Input",
            vec![
                setting(p, "source", "Source", "", segmented(p, "source", &[("mic", "Microphone"), ("desktop", "System audio"), ("both", "Both")], s.cfg.source(), |s, v| {
                    s.cfg.source = v.to_string();
                    s.changed();
                }), None),
                setting(p, "mic", "Microphone", "", picker(p, "mic-pick", s.cfg.device.as_deref().unwrap_or("System default"), |s: &mut Studio, tx: &mut Tx| {
                    s.devices = audio::list_devices().unwrap_or_default();
                    let mut options = vec![(String::new(), "System default".to_string())];
                    options.extend(s.devices.iter().map(|d| (d.clone(), d.clone())));
                    let current = s.cfg.device.clone().unwrap_or_default();
                    tx.popup_menu(PopupMenu::picker(options, &current), "mic-pick", |s: &mut Studio, picked, _| {
                        if let Some(id) = picked {
                            s.cfg.device = (!id.is_empty()).then(|| id.to_string());
                            s.changed();
                        }
                    });
                }), None),
                setting(p, "language", "Language", "", picker(p, "lang-pick", &lang, |s: &mut Studio, tx: &mut Tx| {
                    let options: Vec<(String, String)> = wrat_core::config::LANGS.iter().map(|l| (l.to_string(), l.to_string())).collect();
                    let current = s.cfg.language_label().to_string();
                    tx.popup_menu(PopupMenu::picker(options, &current), "lang-pick", |s: &mut Studio, picked, _| {
                        if let Some(id) = picked {
                            s.cfg.language = (id != "auto").then(|| id.to_string());
                            s.changed();
                        }
                    });
                }), None),
            ],
        ))
        .child(section(
            p,
            "output",
            "Output",
            vec![setting(p, "paste", "Paste into the active app", &paste_state(), toggle(p, s.cfg.auto_paste), Some(|s: &mut Studio| {
                s.cfg.auto_paste = !s.cfg.auto_paste;
                s.changed();
                #[cfg(target_os = "macos")]
                if s.cfg.auto_paste && !access::ask_accessibility() {
                    s.refresh_access();
                    s.tab = Tab::Access;
                }
            }))],
        ))
}

fn paste_state() -> String {
    #[cfg(target_os = "macos")]
    {
        if wrat_core::paste::can_post_keys() { String::new() } else { "needs Accessibility permission".to_string() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        String::new()
    }
}

/// A text field with a button beside it.
fn key_row(p: Ink, key: &str, edit: &TextEdit, placeholder: &str, field: fn(&mut Studio) -> &mut TextEdit, save: fn(&mut Studio)) -> El {
    row()
        .key(key)
        .h(48.0)
        .px(space::S3)
        .gap(space::S2)
        .center_y()
        .child(
            el().key("field")
                .grow(1.0)
                .h(30.0)
                .px(space::S2)
                .radius(radius::MD)
                .fill(p.t.bg)
                .border(p.hair, p.t.card_border)
                .center_y()
                .child(text_input(edit, type_::BODY).key("input").label(placeholder).placeholder(placeholder, p.t.text_secondary.alpha(0.6)).single_line().color(p.t.text).on_edit(field).on_submit(move |s: &mut Studio, _: &mut Tx| save(s))),
        )
        .child(button(p, "save", "Save", save))
}

fn shortcuts(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let mut rows = Vec::new();
    for (i, (title, what)) in SLOTS.into_iter().enumerate() {
        let capturing = s.capturing == Some(i);
        let shown = if capturing {
            "Press keys…".to_string()
        } else {
            s.slot(i).as_deref().and_then(Combo::parse).map(|c| crate::capsule::pretty(&c)).unwrap_or_else(|| "Not set".into())
        };
        let set = s.slot(i).is_some();
        let chip = row()
            .key(format!("recorder{i}"))
            .role("button")
            .label(format!("Change the {title} shortcut"))
            .focusable(true)
            .h(28.0)
            .min_w(104.0)
            .px(space::S3)
            .center()
            .radius(radius::MD)
            .fill(if capturing { p.accent.alpha(0.18) } else { t.control_track })
            .border(p.hair, if capturing { p.accent } else { t.card_border })
            .hover(t.hover)
            .on_press_tx(move |s: &mut Studio, tx: &mut Tx| {
                if s.capturing == Some(i) {
                    s.capturing = None;
                    s.listen();
                    return;
                }
                // The shortcuts go quiet while one is being recorded, or
                // pressing the current one would start a take.
                s.listener = None;
                s.send(Cmd::Hold(true));
                s.capturing = Some(i);
                s.capture_mods = 0;
                s.capture_keys.clear();
                s.note.clear();
                tx.wake_after(Duration::from_millis(30));
            })
            .child(text(shown).font(TextStyle::new(12.5, 550.0)).color(if set || capturing { t.text } else { t.text_secondary }));
        let mut control = row().key("control").gap(6.0).center_y().child(chip);
        // The main shortcut can be changed but not removed.
        if set && i > 0 && !capturing {
            control = control.child(
                el().key(format!("clear{i}"))
                    .role("button")
                    .label(format!("Remove the {title} shortcut"))
                    .focusable(true)
                    .size(22.0, 22.0)
                    .radius(11.0)
                    .center()
                    .hover(t.hover)
                    .on_press(move |s: &mut Studio| s.set_slot(i, None))
                    .child(text("✕").font(TextStyle::new(10.0, 600.0)).color(t.text_secondary)),
            );
        }
        rows.push(setting(p, &format!("slot{i}"), title, what, control, None));
    }
    col()
        .key("shortcuts")
        .gap(16.0)
        .child(heading(p, "Shortcuts", ""))
        .child(section(p, "hotkeys", "Global shortcuts", rows))
        .children(s.capturing.map(|_| note(p, "Esc to cancel")))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(
            p,
            "ptt",
            "Hold",
            vec![setting(p, "hold", "Hold to talk", "records while the shortcut is held", toggle(p, s.cfg.push_to_talk()), Some(|s: &mut Studio| {
                s.cfg.push_to_talk = Some(!s.cfg.push_to_talk());
                s.changed();
                s.listen();
            }))],
        ))
        .children(cfg!(target_os = "macos").then(|| {
            section(
                p,
                "cues",
                "Sound",
                vec![setting(p, "sounds", "Start and stop sounds", "", toggle(p, s.cfg.desk.sounds), Some(|s: &mut Studio| {
                    s.cfg.desk.sounds = !s.cfg.desk.sounds;
                    s.changed();
                }))],
            )
        }))
}

/// A word in a rounded tint: where a permission stands.
fn pill(key: &str, words: &str, tint: Color) -> El {
    row().key(key).h(22.0).px(9.0).center().radius(11.0).fill(tint.alpha(0.18)).child(text(words.to_string()).font(TextStyle::new(11.5, 600.0)).color(tint))
}

fn access_page(s: &Studio, p: Ink) -> El {
    let (mic, ax) = s.access;
    let (good, warn, quiet) = (rune::oklch(0.72, 0.17, 150.0), rune::oklch(0.78, 0.15, 75.0), p.t.text_secondary);
    let stand = |key: &str, state: State| match state {
        State::Allowed => pill(key, "Allowed", good),
        State::Denied => pill(key, "Turned off", warn),
        State::NotAsked => pill(key, "Not asked yet", quiet),
    };
    let side = |key: &str, state: El, act: Option<El>| row().key(key).gap(space::S2).center_y().child(state).children(act);

    let mic_act = match mic {
        State::Allowed => None,
        // Never asked: macOS shows its own prompt, and lists wrat by itself.
        State::NotAsked => Some(button(p, "allow-mic", "Allow", |_: &mut Studio| access::ask_microphone())),
        State::Denied => Some(button(p, "open-mic", "Open Settings", |_: &mut Studio| access::open_pane(Pane::Microphone))),
    };
    let ax_act = (!ax).then(|| {
        button(p, "allow-ax", "Allow", |s: &mut Studio| {
            // Not allowed, so nothing is lost by clearing what an older build
            // may have left behind. Then macOS puts wrat in the list, switched
            // off, and the page opens on it.
            let _ = access::reset_one("Accessibility", crate::session::BUNDLE_ID);
            if !access::ask_accessibility() {
                access::open_pane(Pane::Accessibility);
            }
            s.refresh_access();
        })
    });
    let rows = vec![
        setting(p, "mic", "Microphone", "hears what you say", side("mic-side", stand("mic-state", mic), mic_act), None),
        setting(
            p,
            "ax",
            "Accessibility",
            "pastes the text where you were typing",
            side("ax-side", stand("ax-state", if ax { State::Allowed } else { State::Denied }), ax_act),
            None,
        ),
        setting(
            p,
            "sys",
            "System audio",
            "records what the computer plays",
            row()
                .key("sys-side")
                .gap(space::S2)
                .center_y()
                .child(button(p, "allow-sys", "Ask", |_: &mut Studio| access::ask_system_audio()))
                .child(button(p, "open-sys", "Open Settings", |_: &mut Studio| access::open_pane(Pane::SystemAudio))),
            None,
        ),
    ];

    let mut by_hand = Vec::new();
    if s.bundle.is_some() {
        let tile = row()
            .key("app-tile")
            .role("button")
            .label("Drag wrat into a list in System Settings")
            .h(40.0)
            .px(12.0)
            .gap(9.0)
            .center_y()
            .radius(10.0)
            .fill(rune::oklch(0.16, 0.012, 285.0))
            .border(p.hair, Color::WHITE.alpha(0.14))
            .child(crate::capsule::mark(p.accent, 16.0))
            .child(text("Wrat").font(TextStyle::new(13.0, 600.0)).color(Color::WHITE))
            .drag_out(|s: &Studio| s.bundle.as_ref().map(|app| rune::DragItem::new().file(app)));
        by_hand.push(setting(
            p,
            "drag",
            "Drag into a list",
            "drop it on the list in System Settings",
            row().key("drag-side").gap(space::S2).center_y().child(tile).child(button(p, "reveal-app", "Show in Finder", |s: &mut Studio| {
                if let Some(app) = &s.bundle {
                    history::reveal(app);
                }
            })),
            None,
        ));
    }
    by_hand.push(setting(
        p,
        "reset",
        "Start over",
        "forgets every answer so each one is asked again",
        button(p, "reset-access", "Reset", |s: &mut Studio| {
            s.note = match access::reset(crate::session::BUNDLE_ID) {
                Ok(()) => "Permissions reset".to_string(),
                Err(why) => why,
            };
            s.refresh_access();
        }),
        None,
    ));

    col()
        .key("access")
        .gap(16.0)
        .child(heading(p, "Permissions", ""))
        .child(section(p, "needs", "What wrat needs", rows))
        .child(section(p, "by-hand", "By hand", by_hand))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
}

fn cleanup(s: &Studio, p: Ink) -> El {
    let c = &s.cfg.polish;
    let on = !c.backend.is_empty();
    let style = if c.style.is_empty() { "clean".to_string() } else { c.style.clone() };
    let style_says = polish::STYLES.iter().find(|(id, ..)| *id == style).map(|(.., says)| *says).unwrap_or("");
    let model = polish::model_for(&s.cfg, &c.backend);
    let needs_key = on && polish::needs_key(&c.backend) && s.cfg.api_key_for(&c.backend).is_none();

    // Every place it can run, in sight and grouped by what it costs: one
    // click turns the rewrite on.
    let pick = |s: &mut Studio, id: &'static str| {
        s.cfg.polish.backend = id.to_string();
        s.trial = None;
        s.note.clear();
        s.key_editing = false;
        s.api_key = TextEdit::new("");
        s.changed();
        s.refresh_polish_models();
    };
    let group = |key: &str, title: &str, ids: &[&'static str]| {
        let options: Vec<(&'static str, &'static str)> = ids.iter().map(|id| (*id, polish::backend(id).map_or("Off", |b| b.name))).collect();
        row()
            .key(key)
            .gap(space::S3)
            .child(text(title.to_string()).key("group-title").font(TextStyle::new(12.0, 500.0).lh(26.0)).color(p.t.text_secondary).w(78.0))
            .child(el().key("group-chips").grow(1.0).min_w(0.0).child(chips(p, "run-on", &options, &c.backend, pick)))
    };
    let mut rewrite = vec![
        col()
            .key("backend")
            .px(space::S3)
            .py(10.0)
            .gap(8.0)
            .child(
                row()
                    .key("runs-on")
                    .center_y()
                    .child(text("Runs on").font(type_::BODY).color(p.t.text).grow(1.0))
                    .child(chips(p, "run-on", &[("", "Off")], &c.backend, pick)),
            )
            .child(group("on-mac", "On this Mac", &["ollama", "mlx", "custom"]))
            .child(group("free-tier", "Free tier", &["groq", "gemini", "openrouter", "nvidia", "mistral"]))
            .child(group("paid", "Paid", &["openai", "xai", "fireworks"])),
    ];
    let mut voice: Vec<El> = Vec::new();
    if on {
        if c.backend == "custom" {
            rewrite.push(key_row(p, "url-row", &s.base_url, "http://localhost:1234/v1", |s: &mut Studio| &mut s.base_url, |s: &mut Studio| {
                s.cfg.polish.base_url = s.base_url.text.trim().to_string();
                s.changed();
                s.refresh_polish_models();
            }));
        }
        if let Some(b) = polish::backend(&c.backend).filter(|b| !b.key_url.is_empty()) {
            rewrite.push(api_key_row(s, p, b));
        }
        let shown = if s.polish_loading && s.polish_models.is_empty() { "Looking…".to_string() } else { model.clone() };
        rewrite.push(setting(p, "polish-model", "Model", "", picker(p, "polish-model-pick", &shown, |s: &mut Studio, tx: &mut Tx| {
            let current = polish::model_for(&s.cfg, &s.cfg.polish.backend);
            let free_only = s.free_only && s.cfg.polish.backend == "openrouter";
            let mut options: Vec<(String, String)> =
                s.polish_models.iter().filter(|m| !free_only || polish::is_free_model(m)).map(|m| (m.clone(), m.clone())).collect();
            // Whatever is set stays choosable even when the list can't be read.
            if !options.iter().any(|(id, _)| *id == current) {
                options.insert(0, (current.clone(), current.clone()));
            }
            tx.popup_menu(PopupMenu::picker(options, &current), "polish-model-pick", |s: &mut Studio, picked, _| {
                if let Some(id) = picked {
                    let backend = s.cfg.polish.backend.clone();
                    s.cfg.polish.models.insert(backend, id.to_string());
                    s.trial = None;
                    s.changed();
                }
            });
        }), None));
        if c.backend == "openrouter" {
            rewrite.push(setting(p, "free-only", "Free models only", "", toggle(p, s.free_only), Some(|s: &mut Studio| s.free_only = !s.free_only)));
        }
        if !s.polish_loading && s.polish_models.is_empty() && !needs_key {
            rewrite.push(hint_row(p, "no-models", match c.backend.as_str() {
                "ollama" => "No models found. Start Ollama and pull one: ollama pull gemma3:4b",
                "mlx" => "No chat models in the Hugging Face cache yet. Install with: uv tool install mlx-lm",
                "custom" => "No models listed at that address.",
                _ => "Could not list models.",
            }));
        }
    }
    {
        let styles: Vec<(&'static str, &'static str)> = polish::STYLES.iter().map(|(id, name, _)| (*id, *name)).collect();
        voice.push(
            col()
                .key("style")
                .px(space::S3)
                .py(10.0)
                .gap(8.0)
                .child(text("Style").font(type_::BODY).color(p.t.text))
                .child(chips(p, "style", &styles, &style, |s: &mut Studio, id| {
                    s.cfg.polish.style = id.to_string();
                    s.trial = None;
                    s.changed();
                }))
                .child(text(style_says.to_string()).key("style-says").font(TextStyle::new(12.0, 400.0).lh(18.0)).color(p.t.text_secondary).wrap()),
        );
        let translate = if c.translate.is_empty() { "Off".to_string() } else { c.translate.clone() };
        voice.push(setting(p, "translate", "Translate to", "", picker(p, "translate-pick", &translate, |s: &mut Studio, tx: &mut Tx| {
            let mut options = vec![(String::new(), "Off".to_string())];
            options.extend(polish::TRANSLATE.iter().map(|l| (l.to_string(), l.to_string())));
            let current = s.cfg.polish.translate.clone();
            tx.popup_menu(PopupMenu::picker(options, &current), "translate-pick", |s: &mut Studio, picked, _| {
                if let Some(id) = picked {
                    s.cfg.polish.translate = id.to_string();
                    s.trial = None;
                    s.changed();
                }
            });
        }), None));
        let dirty = s.instructions.text.trim() != c.instructions.trim();
        // A text input is a text element: in a row it is only as wide as what
        // it holds (a few points when empty), so it must be told to fill.
        let field = text_input(&s.instructions, type_::BODY)
            .key("instructions")
            .label("Instructions")
            .w_full()
            .placeholder("British spelling. Keep it short.", p.t.text_secondary.alpha(0.6))
            .color(p.t.text)
            .on_edit(|s: &mut Studio| &mut s.instructions);
        let save = |s: &mut Studio| {
            s.cfg.polish.instructions = s.instructions.text.trim().to_string();
            s.trial = None;
            s.changed();
        };
        voice.push(
            col()
                .key("instructions-block")
                .px(space::S3)
                .py(10.0)
                .gap(8.0)
                .child(text("Instructions").font(type_::BODY).color(p.t.text))
                .child(
                    col()
                        .key("instructions-field")
                        .role("group")
                        .w_full()
                        .px(10.0)
                        .py(8.0)
                        .radius(radius::MD)
                        .fill(p.t.bg)
                        .border(p.hair, if s.instructions.focused { p.accent } else { p.t.card_border })
                        // The padding and the empty lines under the text are the field too.
                        .on_press_tx(|_: &mut Studio, tx: &mut Tx| tx.focus("instructions", false))
                        // Three lines to start, growing to eight, then scrolling.
                        .child(rune::auto_grow(field, 3, 8)),
                )
                .child(
                    row()
                        .key("instructions-actions")
                        .gap(space::S2)
                        .center_y()
                        .child(if dirty { primary_button(p, "save-instructions", "Save", save) } else { quiet_button(p, "save-instructions", "Saved") })
                        .children(on.then(|| button(p, "try", if s.trial_running { "Trying…" } else { "Try it" }, |s: &mut Studio| s.try_polish()))),
                ),
        );
        if let Some(result) = &s.trial {
            voice.push(match result {
                Ok(out) => col()
                    .key("trial")
                    .px(space::S3)
                    .py(10.0)
                    .gap(6.0)
                    .child(text(TRIAL.to_string()).font(TextStyle::new(12.0, 400.0).lh(18.0)).color(p.t.text_secondary).wrap())
                    .child(text(out.clone()).font(TextStyle::new(13.0, 500.0).lh(19.0)).color(p.t.text).wrap().selectable(true)),
                Err(why) => hint_row(p, "trial", why),
            });
        }
    }

    col()
        .key("cleanup")
        .gap(16.0)
        .child(heading(p, "Post-processing", ""))
        .child(section(p, "rewrite", "Rewrite with AI", rewrite))
        .children((!voice.is_empty()).then(|| section(p, "voice", "How it writes", voice)))
        .child(section(
            p,
            "quick",
            "Fillers",
            vec![setting(p, "fillers", "Remove um and uh", "", toggle(p, c.fillers), Some(|s: &mut Studio| {
                s.cfg.polish.fillers = !s.cfg.polish.fillers;
                s.changed();
            }))],
        ))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(
            p,
            "words",
            "Vocabulary",
            vec![
                setting(p, "dictionary", "Dictionary", "names, terms and corrections", button(p, "open-dictionary", "Open", |_: &mut Studio| wrat_core::paste::open_file(&polish::dictionary_path())), None),
                setting(p, "snippets", "Snippets", "spoken cues that expand to saved text", button(p, "open-snippets", "Open", |_: &mut Studio| wrat_core::paste::open_file(&polish::snippets_path())), None),
                setting(p, "app-styles", "Style per app", "", button(p, "open-styles", "Open", |_: &mut Studio| wrat_core::paste::open_file(&polish::app_styles_path())), None),
            ],
        ))
}

/// A hosted backend's key: a field while there is none (or a new one is
/// going in), otherwise where it comes from; and the provider's key page.
fn api_key_row(s: &Studio, p: Ink, b: &'static polish::Backend) -> El {
    let get = button_tx(p, "get-key", "Get a key", |s: &mut Studio, tx: &mut Tx| {
        if let Some(b) = polish::backend(&s.cfg.polish.backend) {
            let _ = tx.open_url(b.key_url);
        }
    });
    let from_env = std::env::var(b.env_key).is_ok_and(|k| !k.is_empty());
    let has_key = s.cfg.api_key_for(b.id).is_some();
    if has_key && !s.key_editing {
        let about = if from_env { b.env_key } else { "saved" };
        let change = button(p, "change-key", "Replace", |s: &mut Studio| {
            s.key_editing = true;
            s.api_key = TextEdit::new("");
        });
        return row()
            .key("polish-key-set")
            .min_h(52.0)
            .px(space::S3)
            .gap(space::S2)
            .center_y()
            .child(
                col()
                    .key("words")
                    .gap(1.0)
                    .grow(1.0)
                    .child(text("API key").font(type_::BODY).color(p.t.text))
                    .child(text(about.to_string()).key("about").font(TextStyle::new(11.5, 400.0)).color(p.t.text_secondary)),
            )
            .children((!from_env).then_some(change))
            .child(get);
    }
    let save = |s: &mut Studio| {
        let key = s.api_key.text.trim().to_string();
        if key.is_empty() {
            return;
        }
        let backend = s.cfg.polish.backend.clone();
        s.cfg.api_keys.insert(backend, key);
        s.api_key = TextEdit::new("");
        s.key_editing = false;
        s.changed();
        s.refresh_polish_models();
    };
    let typed = !s.api_key.text.trim().is_empty();
    row()
        .key("polish-key-row")
        .h(48.0)
        .px(space::S3)
        .gap(space::S2)
        .center_y()
        .child(
            el().key("field")
                .grow(1.0)
                .min_w(0.0)
                .h(30.0)
                .px(space::S2)
                .radius(radius::MD)
                .fill(p.t.bg)
                .border(p.hair, if s.api_key.focused { p.accent } else { p.t.card_border })
                .center_y()
                .on_press_tx(|_: &mut Studio, tx: &mut Tx| tx.focus("input", false))
                .child(
                    text_input(&s.api_key, type_::BODY)
                        .key("input")
                        .label("API key")
                        .w_full()
                        .secure()
                        .placeholder(format!("{} API key", b.name), p.t.text_secondary.alpha(0.6))
                        .single_line()
                        .color(p.t.text)
                        .on_edit(|s: &mut Studio| &mut s.api_key)
                        .on_submit(move |s: &mut Studio, _: &mut Tx| save(s)),
                ),
        )
        .child(if typed { primary_button(p, "save-key", "Save", save) } else { quiet_button(p, "save-key", "Save") })
        .child(get)
}

/// A block of choices, all in sight, one of them on.
fn chips(p: Ink, key: &str, options: &[(&'static str, &'static str)], current: &str, set: fn(&mut Studio, &'static str)) -> El {
    let mut block = row().key(format!("{key}-chips")).role("radiogroup").flex_wrap().gaps(6.0, 6.0);
    for &(id, title) in options {
        let on = current == id;
        block = block.child(
            row()
                .key(format!("{key}-{}", if id.is_empty() { "off" } else { id }))
                .role("radio")
                .label(title)
                .checked(on)
                .focusable(true)
                .h(26.0)
                .px(11.0)
                .center()
                .radius(13.0)
                .fill(if on { p.accent } else { p.t.control_track })
                .hover(if on { Color::TRANSPARENT } else { p.t.hover })
                .on_press(move |s: &mut Studio| set(s, id))
                .child(text(title).font(type_::LABEL).color(if on { Color::WHITE } else { p.t.text })),
        );
    }
    block
}

/// What "Try it" cleans up.
const TRIAL: &str = "um so the the meeting is on tuesday at two actually no at three and we need to uh bring first the slides second the budget and third the contract";

// ── key handling: the shortcut recorder ─────────────────────────────────────

/// The name a key goes by in a shortcut.
fn key_name(ev: &KeyEvent, tx: &Tx) -> Option<String> {
    Some(match &ev.key {
        Key::Function(n) => format!("f{n}"),
        Key::Enter => "enter".into(),
        Key::Tab => "tab".into(),
        Key::Backspace => "backspace".into(),
        Key::Delete => "delete".into(),
        Key::Left => "left".into(),
        Key::Right => "right".into(),
        Key::Up => "up".into(),
        Key::Down => "down".into(),
        Key::Home => "home".into(),
        Key::End => "end".into(),
        Key::PageUp => "pageup".into(),
        Key::PageDown => "pagedown".into(),
        Key::Insert => "insert".into(),
        Key::Text(_) | Key::Command(_) => {
            // The key itself, not what it types with modifiers held.
            let base = tx.key_base().or(match &ev.key {
                Key::Command(c) => Some(*c),
                Key::Text(t) => t.chars().next(),
                _ => None,
            })?;
            match base {
                ' ' => "space".into(),
                '-' => "minus".into(),
                '=' => "equal".into(),
                ',' => "comma".into(),
                '.' => "period".into(),
                '/' => "slash".into(),
                '`' => "backquote".into(),
                ';' => "semicolon".into(),
                '\'' => "quote".into(),
                '\\' => "backslash".into(),
                '[' => "bracketleft".into(),
                ']' => "bracketright".into(),
                c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase().to_string(),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// A key reached the window. While a shortcut is being recorded, it is the
/// shortcut.
pub fn on_key(s: &mut Studio, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(slot) = s.capturing else {
        if matches!(ev.key, Key::Command('w')) {
            tx.close_window();
            return true;
        }
        return false;
    };
    if ev.key == Key::Escape {
        s.capturing = None;
        s.listen();
        return true;
    }
    let Some(name) = key_name(ev, tx) else { return true };
    let m = ev.mods;
    let combo = Combo {
        cmd: if cfg!(target_os = "macos") { m.cmd } else { m.logo },
        ctrl: m.ctrl,
        alt: m.alt,
        shift: m.shift,
        key: name,
    };
    s.set_slot(slot, Some(combo));
    true
}

/// Runs between frames: follows a download, and while a shortcut is being
/// recorded watches the modifier keys directly, which is how a bare ⌃⇧ or a
/// single right ⌥ can be a shortcut.
pub fn poll(s: &mut Studio, _now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    // An answer given in System Settings shows here by itself.
    if s.open && matches!(s.tab, Tab::Access | Tab::Home) && cfg!(target_os = "macos") {
        tx.wake_after(Duration::from_millis(900));
        changed |= s.refresh_access();
    }
    if let Some(dl) = s.download.clone() {
        tx.wake_after(Duration::from_millis(120));
        changed = true;
        if let Some(result) = dl.finished() {
            s.download = None;
            match result {
                Ok(()) => {
                    s.cfg.models.insert(dl.engine.clone(), dl.model_id.clone());
                    s.note = format!("{} is ready", dl.model_id);
                    s.changed();
                }
                Err(e) => s.note = e,
            }
            s.models = engine::models(&s.cfg.engine);
        }
    }
    if let Some(done) = s.warm.as_ref().map(|job| job.finished()) {
        tx.wake_after(Duration::from_millis(300));
        if let Some(result) = done {
            s.warm = None;
            s.models = engine::models(&s.cfg.engine);
            s.note = match result {
                Ok(()) => "The model is ready".into(),
                Err(e) => e,
            };
            changed = true;
        }
    }

    const DIRTY: u64 = 1 << 63;
    let Some(slot) = s.capturing else { return changed };
    tx.wake_after(Duration::from_millis(30));
    let held = hotkeys::held_modifiers().unwrap_or(0);
    let keys = hotkeys::sided_keys_held();
    if held != 0 || !keys.is_empty() {
        s.capture_mods |= held;
        for k in keys {
            if !s.capture_keys.contains(&k) {
                s.capture_keys.push(k);
            }
        }
        if hotkeys::other_key_held() {
            s.capture_mods |= DIRTY;
        }
        return changed;
    }
    let seen = std::mem::take(&mut s.capture_mods);
    let keys = std::mem::take(&mut s.capture_keys);
    if seen & DIRTY != 0 || (seen == 0 && keys.is_empty()) {
        return changed;
    }
    // One modifier key held and let go is that key; several are a chord.
    let combo = if keys.len() == 1 && seen.count_ones() <= 1 {
        Combo { key: keys[0].to_string(), ..Combo::default() }
    } else {
        hotkeys::combo_from_mask(seen)
    };
    s.set_slot(slot, Some(combo));
    true
}

// ── controls ────────────────────────────────────────────────────────────────

fn card(p: Ink, key: &str) -> El {
    col()
        .key(key)
        .fill(p.t.card)
        .radius(radius::LG)
        .border(p.hair, p.t.card_border)
        .shadow(1.0, 2.0, p.t.shadow)
}

fn section(p: Ink, key: &str, title: &str, rows: Vec<El>) -> El {
    let mut c = card(p, "card").padding(space::S1);
    let n = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        c = c.child(r);
        if i + 1 < n {
            c = c.child(el().key(format!("sep{i}")).h(p.hair).mx(space::S3).fill(p.t.separator).a11y_hidden());
        }
    }
    col().key(key).gap(space::S2).child(text(title).key("header").font(type_::SECTION).color(p.t.text_secondary).ml(space::S3)).child(c)
}

/// One row: what it is, a line about it, and its control. With `flip`, the
/// whole row is the switch.
fn setting(p: Ink, key: &str, label: &str, about: &str, control: El, flip: Option<fn(&mut Studio)>) -> El {
    let mut words = col().key("words").gap(1.0).grow(1.0).child(text(label).key("label").font(type_::BODY).color(p.t.text));
    if !about.is_empty() {
        words = words.child(text(about.to_string()).key("about").font(TextStyle::new(11.5, 400.0)).color(p.t.text_secondary).truncate());
    }
    let mut r = row().key(key).min_h(if about.is_empty() { 44.0 } else { 52.0 }).px(space::S3).gap(space::S3).center_y().radius(radius::MD).label(label).child(words).child(control);
    if let Some(f) = flip {
        r = r.role("switch").hover(p.t.hover).press(p.t.press).focusable(true).on_press(f);
    }
    r
}

fn hint_row(p: Ink, key: &str, words: &str) -> El {
    row().key(key).px(space::S3).py(space::S2).child(text(words.to_string()).font(TextStyle::new(11.5, 400.0).lh(17.0)).color(p.t.text_secondary).wrap())
}

fn note(p: Ink, words: &str) -> El {
    text(words.to_string()).key("note").font(type_::LABEL).color(p.accent).ml(space::S3).wrap()
}

fn banner(p: Ink, key: &str, words: &str, tint: Color) -> El {
    row()
        .key(key)
        .w_full()
        .px(space::S3)
        .py(10.0)
        .gap(space::S2)
        .radius(radius::LG)
        .fill(tint.alpha(if p.dark { 0.12 } else { 0.16 }))
        .border(p.hair, tint.alpha(0.4))
        .child(col().key("words").grow(1.0).min_w(0.0).child(
            text(words.to_string()).font(TextStyle::new(12.5, 450.0).lh(18.0)).color(p.t.text).wrap().selectable(true),
        ))
}

fn toggle(p: Ink, on: bool) -> El {
    let (w, h, k) = (38.0, 22.0, 18.0);
    let inset = (h - k) / 2.0;
    el().key("switch")
        .size(w, h)
        .radius(h / 2.0)
        .fill(if on { p.accent } else { p.t.control_off })
        .motion(motion::SNAPPY)
        .a11y_hidden()
        .child(
            el().key("knob")
                .size(k, k)
                .absolute(if on { w - k - inset } else { inset }, inset)
                .radius(k / 2.0)
                .fill(p.t.knob)
                .shadow(1.0, 3.0, p.t.knob_shadow),
        )
}

/// Pick one of a few. `set` gets the chosen id.
fn segmented(p: Ink, key: &str, options: &[(&'static str, &'static str)], current: &str, set: fn(&mut Studio, &'static str)) -> El {
    let (h, pad) = (28.0, 2.0);
    let widths: Vec<f32> = options.iter().map(|(_, title)| (title.chars().count() as f32 * 6.6 + 22.0).max(46.0)).collect();
    let idx = options.iter().position(|(id, _)| *id == current).unwrap_or(0);
    let mut segs = row().key("segments");
    for (i, (id, title)) in options.iter().copied().enumerate() {
        let selected = i == idx;
        segs = segs.child(
            el().key(id)
                .role("segment")
                .label(title)
                .checked(selected)
                .focusable(true)
                .size(widths[i], h - 2.0 * pad)
                .center()
                .radius(radius::SM)
                .hover(if selected { Color::TRANSPARENT } else { p.t.hover })
                .on_press(move |s: &mut Studio| set(s, id))
                .child(text(title).font(type_::LABEL).color(if selected { p.t.text } else { p.t.text_secondary }).a11y_hidden()),
        );
    }
    el().key(format!("{key}-control"))
        .role("segmented")
        .size(widths.iter().sum::<f32>() + 2.0 * pad, h)
        .padding(pad)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .motion(motion::SNAPPY)
        .child(
            el().key("indicator")
                .size(widths[idx], h - 2.0 * pad)
                .absolute(pad + widths[..idx].iter().sum::<f32>(), pad)
                .radius(radius::SM)
                .fill(p.t.indicator)
                .shadow(1.0, 3.0, p.t.shadow)
                .a11y_hidden(),
        )
        .child(segs)
}

/// A button that opens a menu of choices. `key` is also the menu's anchor.
fn picker(p: Ink, key: &'static str, shown: &str, open: fn(&mut Studio, &mut Tx)) -> El {
    row()
        .key(key)
        .role("combobox")
        .label(shown.to_string())
        .focusable(true)
        .h(28.0)
        .max_w(300.0)
        .px(space::S3)
        .gap(space::S2)
        .center_y()
        .radius(radius::MD)
        .fill(p.t.control_track)
        .border(p.hair, p.t.card_border)
        .hover(p.t.hover)
        .on_press_tx(open)
        .child(text(shown.to_string()).font(type_::BODY).color(p.t.text).truncate())
        .child(text("▾").font(TextStyle::new(10.0, 600.0)).color(p.t.text_secondary))
}

fn button(p: Ink, key: &str, label: &str, f: fn(&mut Studio)) -> El {
    button_tx(p, key, label, move |s: &mut Studio, _: &mut Tx| f(s))
}

fn button_tx(p: Ink, key: &str, label: &str, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.0)
        .px(space::S3)
        .center()
        .radius(radius::MD)
        .fill(p.t.control_track)
        .border(p.hair, p.t.card_border)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press_tx(f)
        .child(text(label).font(type_::LABEL).color(p.t.text))
}

/// The one button in a group that does something now.
fn primary_button(p: Ink, key: &str, label: &str, f: fn(&mut Studio)) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.0)
        .px(space::S3)
        .center()
        .radius(radius::MD)
        .fill(p.accent)
        .hover(Color::WHITE.alpha(0.12))
        .press(Color::BLACK.alpha(0.12))
        .on_press(f)
        .child(text(label).font(type_::LABEL).color(Color::WHITE))
}

/// A button-shaped state with nothing to do: "Saved".
fn quiet_button(p: Ink, key: &str, label: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .disabled(true)
        .h(28.0)
        .px(space::S3)
        .center()
        .radius(radius::MD)
        .border(p.hair, p.t.card_border)
        .child(text(label).font(type_::LABEL).color(p.t.text_secondary))
}

// ── small things ────────────────────────────────────────────────────────────

fn short_model(cfg: &Config) -> String {
    let id = cfg.model_for(&cfg.engine);
    id.rsplit('/').next().unwrap_or(&id).to_string()
}

fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.0} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{} KB", b >> 10),
    }
}

/// "just now", "12 min ago", "3 h ago", "4 days ago".
fn when(timestamp: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    match now.saturating_sub(timestamp) {
        s if s < 60 => "just now".to_string(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} h ago", s / 3600),
        s if s < 2 * 86_400 => "yesterday".to_string(),
        s => format!("{} days ago", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Mods, Runtime};

    /// A window on made-up settings. Saves go to a throwaway folder: the test
    /// run sets HOME there, and this refuses to run otherwise rather than
    /// write test values into a real config.
    fn window() -> Option<Runtime<Studio>> {
        // Tall enough that every row of the longest page is on screen to click.
        window_sized((800.0, 1500.0))
    }

    fn window_sized(size: (f32, f32)) -> Option<Runtime<Studio>> {
        if std::env::var("WRAT_TEST_HOME").is_err() {
            eprintln!("skipped: run with WRAT_TEST_HOME=1 and HOME pointing at a scratch folder");
            return None;
        }
        let mut cfg = Config::default();
        cfg.hotkey = Some("ctrl+shift".into());
        let s = Studio::new(cfg, Pixels::new(), rune::LiveText::new("0:00"));
        let mut rt = Runtime::new(s, view, size, Env::new(true, 2.0));
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        Some(rt)
    }

    fn click(rt: &mut Runtime<Studio>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key:?} on screen"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn press(rt: &mut Runtime<Studio>, key: Key, mods: Mods) {
        rt.key(KeyEvent { key, mods });
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn the_sidebar_and_the_look_controls_do_what_they_say() {
        let Some(mut rt) = window() else { return };
        click(&mut rt, "look");
        assert_eq!(rt.state.tab, Tab::Look);
        for (id, _) in viz::VIEWS {
            click(&mut rt, &format!("views/{id}"));
            assert_eq!(rt.state.cfg.desk.viz, id);
        }
        click(&mut rt, "swatches/ice");
        assert_eq!(rt.state.cfg.theme, "ice");
        click(&mut rt, "surprise");
        assert!(rt.state.cfg.randomize);
        // Picking a view by hand is a decision: surprise steps aside.
        click(&mut rt, "views/bars");
        assert!(!rt.state.cfg.randomize);
        click(&mut rt, "mode-control/segments/stage");
        assert_eq!(rt.state.cfg.desk.mode, "stage");
        assert!(rt.find("size-control/segments/large").is_none(), "capsule settings hide in window mode");
        click(&mut rt, "mode-control/segments/pill");
        // And it was written: a fresh read sees the same look.
        let on_disk = Config::load();
        assert_eq!((on_disk.desk.viz.as_str(), on_disk.theme.as_str(), on_disk.desk.mode.as_str()), ("bars", "ice", "pill"));
    }

    #[test]
    fn the_recorder_takes_any_key() {
        let Some(mut rt) = window() else { return };
        click(&mut rt, "shortcuts");
        click(&mut rt, "recorder1");
        assert_eq!(rt.state.capturing, Some(1));
        // cmd+shift+K: a terminal never sees the cmd.
        press(&mut rt, Key::Command('k'), Mods { cmd: true, shift: true, ..Mods::default() });
        assert_eq!(rt.state.capturing, None);
        if cfg!(target_os = "macos") {
            assert_eq!(rt.state.cfg.hotkey_desktop.as_deref(), Some("cmd+shift+k"));
        }
        // A function key alone, a letter alone, an arrow with a modifier.
        click(&mut rt, "recorder2");
        press(&mut rt, Key::Function(18), Mods::default());
        assert_eq!(rt.state.cfg.hotkey_both.as_deref(), Some("f18"));
        click(&mut rt, "recorder3");
        press(&mut rt, Key::Text("j".into()), Mods::default());
        assert_eq!(rt.state.cfg.hotkey_command.as_deref(), Some("j"));
        click(&mut rt, "recorder3");
        press(&mut rt, Key::Right, Mods { alt: true, ..Mods::default() });
        assert_eq!(rt.state.cfg.hotkey_command.as_deref(), Some("alt+right"));
        // Esc leaves it as it was; rebinding a combo moves it between slots.
        click(&mut rt, "recorder3");
        press(&mut rt, Key::Escape, Mods::default());
        assert_eq!(rt.state.capturing, None);
        assert_eq!(rt.state.cfg.hotkey_command.as_deref(), Some("alt+right"));
        click(&mut rt, "recorder3");
        press(&mut rt, Key::Function(18), Mods::default());
        assert_eq!(rt.state.cfg.hotkey_command.as_deref(), Some("f18"));
        assert_eq!(rt.state.cfg.hotkey_both, None, "one combo, one job");
        // Every saved shortcut is one the listener can parse back.
        for slot in [&rt.state.cfg.hotkey, &rt.state.cfg.hotkey_desktop, &rt.state.cfg.hotkey_command] {
            assert!(slot.as_deref().and_then(Combo::parse).is_some(), "{slot:?}");
        }
        // The others can be removed; the main one has no button for it.
        click(&mut rt, "clear3");
        assert_eq!(rt.state.cfg.hotkey_command, None);
        assert!(rt.find("clear0").is_none());
    }

    #[test]
    fn instructions_can_be_typed_and_saved() {
        let Some(mut rt) = window() else { return };
        // Writable whether or not the rewrite is on: what you wrote waits for it.
        click(&mut rt, "cleanup");
        assert!(rt.state.cfg.polish.backend.is_empty());
        click(&mut rt, "instructions");
        for ch in ["h", "i"] {
            press(&mut rt, Key::Text(ch.into()), Mods::default());
        }
        assert_eq!(rt.state.instructions.text, "hi");
        click(&mut rt, "save-instructions");
        assert_eq!(rt.state.cfg.polish.instructions, "hi");
    }

    /// The app's own window size, scrolled the way a person gets there: the
    /// field spans its card, takes a click anywhere on it, and keeps what is
    /// typed and pasted.
    #[test]
    fn instructions_work_at_the_real_window_size() {
        for size in [(800.0, 620.0), (720.0, 520.0)] {
            let Some(mut rt) = window_sized(size) else { return };
            rt.state.cfg.polish.backend = "groq".into();
            rt.state.cfg.api_keys.insert("groq".into(), "k".into());
            click(&mut rt, "cleanup");
            // Scroll until the whole field and its buttons are in the window.
            for _ in 0..40 {
                let (r, _) = rt.presented("save-instructions").expect("save button");
                if r[1] + r[3] < size.1 - 8.0 {
                    break;
                }
                let (x, y) = (size.0 * 0.6, size.1 * 0.5);
                rt.wheel(x, y, -60.0);
                rt.frame(1.0 / 60.0);
            }
            let (field, _) = rt.presented("instructions-field").unwrap();
            let (input, _) = rt.presented("instructions").unwrap();
            let (save, _) = rt.presented("save-instructions").unwrap();
            let (block, _) = rt.presented("instructions-block").unwrap();
            // As wide as its card, with room for a few lines.
            assert!(field[2] > block[2] - 40.0, "field {field:?} in {block:?}");
            assert!(input[2] > field[2] - 30.0, "text {input:?} in field {field:?}");
            assert!(field[3] >= 60.0, "field {field:?}");
            // The buttons sit below it, not on it.
            assert!(save[1] >= field[1] + field[3] + 4.0, "save {save:?} under field {field:?}");
            // A click near the field's corner, away from any text, still focuses it.
            let (x, y) = (field[0] + field[2] - 6.0, field[1] + field[3] - 6.0);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
            for ch in ["h", "i", " "] {
                press(&mut rt, Key::Text(ch.into()), Mods::default());
            }
            rt.paste("there");
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.instructions.text, "hi there");
            // A click inside the text puts the caret there, not at the end.
            let (input, _) = rt.presented("instructions").unwrap();
            rt.pointer_down(input[0] + 1.0, input[1] + 6.0);
            rt.pointer_up(input[0] + 1.0, input[1] + 6.0);
            rt.frame(1.0 / 60.0);
            press(&mut rt, Key::Text("o".into()), Mods::default());
            assert_eq!(rt.state.instructions.text, "ohi there");
            press(&mut rt, Key::Backspace, Mods::default());
            assert_eq!(rt.state.instructions.text, "hi there");
            click(&mut rt, "save-instructions");
            assert_eq!(rt.state.cfg.polish.instructions, "hi there");
            assert_eq!(Config::load().polish.instructions, "hi there");
            rt.state.cfg.polish.instructions.clear();
            rt.state.changed();
        }
    }

    #[test]
    fn free_providers_take_a_key_and_list_free_models() {
        let Some(mut rt) = window() else { return };
        if std::env::var("OPENROUTER_API_KEY").is_ok() {
            return;
        }
        click(&mut rt, "cleanup");
        let (row, _) = rt.presented("free-tier").unwrap();
        for id in ["groq", "gemini", "openrouter", "nvidia", "mistral"] {
            let (chip, _) = rt.presented(&format!("run-on-{id}")).unwrap();
            assert!(chip[1] >= row[1] && chip[1] + chip[3] <= row[1] + row[3], "{id} is under the free tier");
        }
        click(&mut rt, "run-on-openrouter");
        assert_eq!(rt.state.cfg.polish.backend, "openrouter");
        assert!(rt.find("get-key").is_some());
        assert!(rt.find("free-only").is_some());
        click(&mut rt, "polish-key-row/field/input");
        rt.paste("sk-or-test");
        rt.frame(1.0 / 60.0);
        click(&mut rt, "save-key");
        assert_eq!(rt.state.cfg.api_keys.get("openrouter").map(String::as_str), Some("sk-or-test"));
        assert!(rt.find("polish-key-row").is_none());
        assert!(rt.find("polish-key-set").is_some());
        click(&mut rt, "change-key");
        assert!(rt.find("polish-key-row").is_some(), "a saved key can be replaced");
        // Only OpenRouter has the filter.
        click(&mut rt, "run-on-groq");
        assert!(rt.find("free-only").is_none());
    }

    #[test]
    fn permissions_have_a_page_of_their_own() {
        let Some(mut rt) = window() else { return };
        click(&mut rt, "access");
        assert_eq!(rt.state.tab, Tab::Access);
        for key in ["mic-state", "ax-state", "allow-sys", "open-sys", "reset-access"] {
            assert!(rt.find(key).is_some(), "{key}");
        }
        // Whatever is missing is named on the first page, one click from here.
        rt.state.access = (State::NotAsked, false);
        rt.state.cfg.auto_paste = true;
        click(&mut rt, "home");
        if cfg!(target_os = "macos") {
            assert_eq!(rt.state.access_missing().len().min(1), rt.find("fix-access").is_some() as usize);
        }
    }

    #[test]
    fn the_newer_settings_flip() {
        let Some(mut rt) = window() else { return };
        click(&mut rt, "look");
        click(&mut rt, "split-control/segments/two");
        assert!(rt.state.cfg.desk.split);
        click(&mut rt, "private");
        assert!(rt.state.cfg.desk.private);
        if cfg!(target_os = "macos") {
            click(&mut rt, "shortcuts");
            click(&mut rt, "sounds");
            assert!(rt.state.cfg.desk.sounds);
        }
    }

    #[test]
    fn clean_up_shows_what_its_backend_needs() {
        let Some(mut rt) = window() else { return };
        click(&mut rt, "cleanup");
        assert!(rt.find("polish-model-pick").is_none(), "off: nothing to choose");
        // Every provider is in sight; a click turns the rewrite on.
        click(&mut rt, "run-on-ollama");
        assert_eq!(rt.state.cfg.polish.backend, "ollama");
        assert!(rt.find("style-email").is_some());
        assert!(rt.find("translate-pick").is_some());
        click(&mut rt, "style-email");
        assert_eq!(rt.state.cfg.polish.style, "email");
        click(&mut rt, "run-on-off");
        assert!(rt.state.cfg.polish.backend.is_empty());
        rt.state.cfg.polish.backend = "custom".into();
        click(&mut rt, "cleanup"); // re-run the view on the changed state
        assert!(rt.find("url-row").is_some());
        assert!(rt.find("polish-model-pick").is_some());
        assert!(rt.find("try").is_some());
        // A cloud backend with no key asks for one; with one it doesn't.
        rt.state.cfg.polish.backend = "groq".into();
        click(&mut rt, "cleanup"); // re-run the view on the changed state
        if std::env::var("GROQ_API_KEY").is_err() {
            assert!(rt.find("polish-key-row").is_some());
            rt.state.cfg.api_keys.insert("groq".into(), "k".into());
            click(&mut rt, "cleanup"); // re-run the view on the changed state
        }
        assert!(rt.find("polish-key-row").is_none());
        assert!(rt.find("url-row").is_none());
    }
}
