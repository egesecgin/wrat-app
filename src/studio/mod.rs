//! The main window: record, read back, and make it yours. Everything the
//! terminal app spreads over settings, look, clean-up and history screens,
//! as one window with real controls: pickers that open a menu, switches you
//! click, a shortcut recorder that hears the keys a terminal never sees.

use crate::capsule::srgb;
use crate::session::{Cmd, FileStage, PREVIEW, Phase, Status};
use crate::viz;
use rune::tok::{self, TextStyle, Theme, motion, radius, space, type_};
use rune::{
    Color, Cx, El, Key, KeyEvent, Pixels, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el,
    row, text, text_input,
};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;
use wrat_core::access::{self, Pane, State};
use wrat_core::config::Config;
use wrat_core::hotkeys::{self, Listener};
use wrat_core::onboard::Combo;
use wrat_core::search::{self, Hits, Index, Origin, Query};
use wrat_core::{audio, engine, history, polish};

mod about;
mod apps;
mod cleanup;
mod colors;
mod controls;
pub mod demo;
mod history_page;
mod home;
mod icons;
pub mod login;
mod look;
mod meetings_page;
mod meter;
pub mod models;
mod notes_page;
mod permissions;
mod recorder;
mod rewrite;
pub mod setup;
mod shortcuts;
mod speech;
#[cfg(test)]
mod tests;
mod words;

use about::*;
use apps::*;
use cleanup::*;
use history_page::*;
use home::*;
use look::*;
use permissions::*;
pub use recorder::{on_key, poll};
use shortcuts::*;
use speech::*;
use words::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    History,
    Look,
    Engine,
    Shortcuts,
    Cleanup,
    Access,
    Meetings,
    Notes,
    /// At the bottom of the sidebar, apart from the others.
    About,
}

/// A page's place in the sidebar: its key, its name and its drawing.
type Nav = (Tab, &'static str, &'static str, &'static rune::Icon);

const TABS: [Nav; 9] = [
    (Tab::Home, "home", "Dictate", &icons::MIC),
    (Tab::History, "history", "History", &icons::CLOCK),
    (Tab::Meetings, "meetings", "Meetings", &icons::PEOPLE),
    (Tab::Notes, "notes", "Notes", &icons::BUBBLE),
    (Tab::Look, "look", "Look", &icons::LOOK),
    (Tab::Engine, "engine", "Speech", &icons::SPEECH),
    (Tab::Shortcuts, "shortcuts", "Shortcuts", &icons::KEYS),
    (Tab::Cleanup, "cleanup", "Post-processing", &icons::PEN),
    (Tab::Access, "access", "Permissions", &icons::LOCK),
];

/// The hotkeys, in config order.
const SLOTS: [(&str, &str); 9] = [
    ("Dictate", "Start and stop from any app"),
    ("Dictate system audio", "What the computer is playing"),
    ("Dictate mic + system", "Both at once"),
    ("Edit selection", "Say how to change the selected text"),
    ("Search history", "Opens History, ready to type"),
    ("Show shortcuts", "Lists every shortcut"),
    ("Take a note", "Goes to the notes file, and is not pasted"),
    (
        "Paste the last take",
        "Once more, wherever you are typing now",
    ),
    ("Start or finish a meeting", "Records you and the call"),
];

/// Push the look to the capsule and the menu after a change.
pub type Apply = Arc<dyn Fn(&Config) + Send + Sync>;

/// The during-a-take shortcuts follow the global ones in the recorder's
/// numbering: slot `TAKE + i` is `hotkeys::TAKE_KEYS[i]`.
pub(super) const TAKE: usize = SLOTS.len();
const ALL_SLOTS: usize = TAKE + hotkeys::TAKE_KEYS.len();

/// What a slot is called.
pub(super) fn slot_title(i: usize) -> &'static str {
    if i < TAKE {
        SLOTS[i].0
    } else {
        hotkeys::TAKE_KEYS[i - TAKE].2
    }
}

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
    /// Everything transcribed, indexed for searching.
    pub index: Index,
    /// The History page's search: what is typed, the filters, what they
    /// find, the row picked with the arrow keys, how many rows show, and
    /// which long ones are open.
    pub find: TextEdit,
    pub query: Query,
    pub hits: Hits,
    pub when: &'static str,
    pub origin: Option<Origin>,
    pub selected: usize,
    /// The arrow keys (or j and k) are choosing one: it shows.
    pub picking: bool,
    pub show: usize,
    pub expanded: Vec<u32>,
    /// The main window's living graph, and how wide it was laid out.
    pub preview: Pixels,
    preview_w: f32,
    pub tx: Option<Sender<Cmd>>,
    /// Push the look to the capsule and the menu after a change.
    pub apply: Option<Apply>,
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
    /// The history entry that was just copied (it says so).
    pub copied: Option<u32>,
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
    /// Puts text on the clipboard: the system's, except under test.
    pub copy: fn(&str) -> Result<(), String>,
    /// New versions: what the last check found, and how far an install is.
    pub update: crate::update::Update,
    /// The custom palette's colour being edited, and it as hue, saturation
    /// and brightness (kept apart from the hex so a grey keeps its hue).
    pub paint: usize,
    pub hsv: (f32, f32, f32),
    pub hex: TextEdit,
    /// The model library's downloads, failures and installs.
    pub lib: models::Library,
    /// The first-run setup, while it shows: which step.
    pub setup: Option<usize>,
    /// What is being typed into the dictionary's add row.
    pub word: TextEdit,
    /// A replacement being written: what is said, and what it becomes.
    pub say: TextEdit,
    pub says: TextEdit,
    /// Each app rule's instructions field, in the rules' order.
    pub app_notes: Vec<TextEdit>,
    /// Open or put away the shortcut sheet.
    pub sheet: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The apps that were open when "Add current app…" was pressed, and
    /// where that list comes from (the system's, except under test).
    pub running: Vec<(String, String)>,
    pub list_apps: fn() -> Vec<(String, String)>,
    /// Floating overlay position/resize lock: true while onboarding or when
    /// "Adjust floating position" is toggled on in Look.
    pub adjusting: bool,
    /// The folded sections that are open.
    pub unfolded: Vec<&'static str>,
    /// When the shortcut was last pressed on the setup's shortcut step.
    pub pressed: Option<std::time::Instant>,
    /// It has been pressed there at least once.
    pub practised: bool,
    /// The card clicked on the setup's model step: (engine, model).
    pub setup_pick: Option<(String, String)>,
    /// The cloud card is open there.
    pub setup_cloud: bool,
    /// The shortcut that just lost its keys to another: which, the keys, and
    /// to which.
    pub lost: Option<(usize, String, usize)>,
    /// The setup's microphone check, while it runs, and whether it has
    /// heard a voice.
    meter: Option<meter::Meter>,
    pub heard: bool,
    /// The Look page's graph, in the shape and size of the overlay, what
    /// draws it, and what it was drawn for.
    pub sample: Pixels,
    sampler: Option<meter::Sample>,
    sampled: String,
    /// Each view as a small picture, and the palette they are drawn in.
    pub thumbs: Vec<(&'static str, Pixels)>,
    thumbs_in: String,
    /// The take being written again, the one that is being asked about, and
    /// what is typed there.
    pub again: Option<rewrite::Again>,
    asking: Option<rewrite::Which>,
    wish: TextEdit,
    /// What a transcribed file is to be saved as, see `segments::Format`.
    save_as: &'static str,
    /// The unfinished take whose deletion is being asked about.
    dropping: Option<std::path::PathBuf>,
    /// The meetings that were, and what is going on with them.
    pub held: meetings_page::Held,
    /// Today's notes, newest first: the time and the words.
    pub today: Vec<(String, String)>,
    /// The notes file from before there was one for each day.
    one_file: Option<String>,
}

fn system_access() -> (State, bool) {
    // A scripted run asks nothing of the system.
    if crate::session::scripted() {
        return (State::Allowed, true);
    }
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
            index: Index::new(),
            find: TextEdit::new(""),
            query: Query::default(),
            hits: Hits::default(),
            when: "all",
            origin: None,
            selected: 0,
            picking: false,
            show: PAGE,
            expanded: Vec::new(),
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
            copy: wrat_core::clipboard::copy,
            update: Default::default(),
            paint: 0,
            hsv: (0.0, 0.0, 0.0),
            hex: TextEdit::new(""),
            lib: models::Library::default(),
            setup: None,
            word: TextEdit::new(""),
            say: TextEdit::new(""),
            says: TextEdit::new(""),
            app_notes: Vec::new(),
            sheet: None,
            running: Vec::new(),
            list_apps: system_apps,
            adjusting: false,
            unfolded: Vec::new(),
            pressed: None,
            practised: false,
            setup_pick: None,
            setup_cloud: false,
            lost: None,
            meter: None,
            heard: false,
            sample: Pixels::new(),
            sampler: None,
            sampled: String::new(),
            thumbs: Vec::new(),
            thumbs_in: String::new(),
            again: None,
            asking: None,
            wish: TextEdit::new(""),
            save_as: "srt",
            dropping: None,
            held: Default::default(),
            today: Vec::new(),
            one_file: None,
        };
        s.base_url = TextEdit::new(s.cfg.polish.base_url.clone());
        s.edit_paint(0);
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
        self.refresh_history();
        self.usage = history::recordings_usage();
    }

    /// Catch up with takes added since (a stat when there are none) and
    /// search again if there were.
    pub fn refresh_history(&mut self) {
        if self.index.refresh() || self.hits.ids.is_empty() {
            self.research();
        }
    }

    /// Run the search again: the field changed, a filter, or the history.
    pub fn research(&mut self) {
        self.query = Query::parse(&self.find.text);
        let now = search::now();
        let since = match self.when {
            "today" => Some(search::day_start(now, 0)),
            "7" => Some(search::day_start(now, 6)),
            "30" => Some(search::day_start(now, 29)),
            _ => None,
        };
        self.hits = self.index.search(
            &self.query,
            &search::Filter {
                since,
                origin: self.origin,
            },
        );
        self.selected = 0;
        // Return copies the first match, so it shows as the one picked.
        self.picking = !self.find.text.trim().is_empty();
        self.show = PAGE;
    }

    /// Open a folded section, or put it away.
    pub(super) fn fold(&mut self, key: &'static str) {
        match self.unfolded.iter().position(|k| *k == key) {
            Some(at) => {
                self.unfolded.remove(at);
            }
            None => self.unfolded.push(key),
        }
    }

    pub(super) fn unfold(&mut self, key: &'static str) {
        if !self.unfolded.contains(&key) {
            self.unfolded.push(key);
        }
    }

    /// Go to a page, as its sidebar item does.
    pub fn go(&mut self, tab: Tab) {
        self.tab = tab;
        self.refresh_access();
        self.sync_preview();
        // Walked away mid-recording: the shortcuts work again.
        self.end_capture();
        self.note.clear();
        self.asking = None;
        (self.held.discarding, self.held.dropping) = (false, None);
        if tab == Tab::Meetings {
            self.load_meetings();
        }
        if tab == Tab::Notes {
            self.load_notes();
        }
        if tab == Tab::History {
            self.refresh_history();
            self.usage = history::recordings_usage();
        }
        if tab == Tab::Cleanup {
            self.instructions = TextEdit::new(self.cfg.polish.instructions.clone());
            self.base_url = TextEdit::new(self.cfg.polish.base_url.clone());
            self.reload_app_notes();
            self.refresh_polish_models();
        }
        if tab == Tab::Look {
            self.draw_thumbs();
        }
        if tab == Tab::About && self.update.stage == crate::update::Stage::Unchecked {
            crate::update::look_at_self(self);
        }
        if tab == Tab::Engine {
            self.models = engine::models(&self.engine_id());
            self.ask_system_language();
            // Something other than the usual choices is in use: show it.
            let now = (self.engine_id(), self.cfg.model_for(&self.engine_id()));
            if !self
                .offers()
                .iter()
                .any(|o| (&o.engine, &o.id) == (&now.0, &now.1))
            {
                self.unfold("engines");
            }
        }
    }

    /// History, with the search field taking the keys and what is in it
    /// selected, so typing starts over: ⌘F, the menu-bar item, the shortcut.
    pub fn open_search(&mut self, tx: &mut Tx) {
        if self.tab != Tab::History {
            self.go(Tab::History);
        } else {
            self.refresh_history();
        }
        self.find.anchor = 0;
        self.find.focus = self.find.text.len();
        tx.focus_when_shown("find", false);
        tx.scroll_to_y("scroll", 0.0);
    }

    /// Keys in the search field the field itself has no use for.
    pub fn search_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let shown = self.hits.ids.len().min(self.show);
        let step = |s: &mut Studio, to: usize, tx: &mut Tx| {
            s.selected = to;
            s.picking = true;
            tx.scroll_into_view(format!("entry{to}"));
        };
        match ev.key {
            Key::Down if shown > 0 => {
                step(self, (self.selected + 1).min(shown - 1), tx);
                true
            }
            Key::Up if shown > 0 => {
                step(self, self.selected.saturating_sub(1), tx);
                true
            }
            // Esc empties the field first, then leaves it.
            Key::Escape if !self.find.text.is_empty() => {
                self.find = TextEdit::new("");
                self.find.focused = true;
                self.research();
                true
            }
            _ => false,
        }
    }

    /// Return in the search field: the picked result (the top one, unless
    /// the arrows moved) goes to the clipboard.
    pub fn copy_selected(&mut self) {
        if let Some(&id) = self.hits.ids.get(self.selected) {
            self.copy_entry(id);
        }
    }

    /// The text shown and copied for a history entry: as it was heard when
    /// `show_raw` is on and that is known.
    pub(super) fn entry_text<'a>(&self, entry: &'a history::Entry) -> &'a str {
        match &entry.raw {
            Some(raw) if self.show_raw => raw,
            _ => &entry.text,
        }
    }

    pub fn copy_entry(&mut self, id: u32) {
        let Some(text) = self
            .index
            .get(id)
            .map(|entry| self.entry_text(entry).to_string())
        else {
            return;
        };
        match (self.copy)(&text) {
            Ok(()) => self.copied = Some(id),
            Err(e) => self.note = e,
        }
    }

    /// True while any text input in the window holds keyboard focus.
    pub fn typing(&self) -> bool {
        self.find.focused
            || self.api_key.focused
            || self.instructions.focused
            || self.base_url.focused
            || self.hex.focused
            || self.word.focused
            || self.say.focused
            || self.says.focused
            || self.wish.focused
            || self.app_notes.iter().any(|e| e.focused)
    }

    /// Cycle to the next visualizer view live.
    pub fn cycle_view(&mut self) {
        let idx = viz::VIEWS
            .iter()
            .position(|(id, _)| *id == self.cfg.desk.viz)
            .map_or(0, |i| (i + 1) % viz::VIEWS.len());
        let (id, title) = viz::VIEWS[idx];
        self.cfg.desk.viz = id.to_string();
        self.cfg.randomize = false;
        self.note = format!("View: {title}");
        self.changed();
    }

    /// Cycle to the next colour palette live.
    pub fn cycle_palette(&mut self) {
        let palettes = &wrat_core::palette::PALETTES;
        let idx = palettes
            .iter()
            .position(|p| p.name == self.cfg.theme)
            .map_or(0, |i| (i + 1) % palettes.len());
        let name = palettes[idx].name;
        self.cfg.theme = name.to_string();
        self.cfg.randomize = false;
        let mut chars = name.chars();
        let title: String = chars
            .next()
            .map(|f| f.to_uppercase().chain(chars).collect())
            .unwrap_or_default();
        self.note = format!("Colors: {title}");
        self.changed();
    }

    /// Toggle floating overlay mode between Capsule and Display.
    pub fn toggle_overlay_mode(&mut self) {
        self.cfg.desk.mode = if self.cfg.desk.mode == "stage" {
            "pill".into()
        } else {
            "stage".into()
        };
        self.note = if self.cfg.desk.mode == "stage" {
            "Overlay: Display".into()
        } else {
            "Overlay: Capsule".into()
        };
        self.changed();
    }

    /// What was last taken, in this session or before it: the newest entry
    /// of the history, which a rewrite changes too.
    pub(super) fn latest(&self) -> Option<&history::Entry> {
        self.index.newest().next()
    }

    /// The last take as it shows: raw or clean.
    pub(super) fn last_shown(&self) -> Option<String> {
        match self.latest() {
            Some(entry) => Some(self.entry_text(entry).to_string()),
            // The history could not be written.
            None => self.status.last.clone(),
        }
    }

    /// Copy the latest transcript as it shows.
    pub fn copy_latest(&mut self) {
        let Some(text) = self.last_shown() else {
            self.note = "Nothing to copy yet".into();
            return;
        };
        match (self.copy)(&text) {
            Ok(()) => {
                self.note = "Copied".into();
            }
            Err(e) => self.note = e,
        }
    }

    /// Toggle Raw vs. Cleaned transcript view.
    pub fn toggle_raw(&mut self) {
        self.show_raw = !self.show_raw;
    }

    /// Unlock or lock dragging and resizing on the floating overlay.
    pub fn set_adjusting(&mut self, on: bool) {
        self.adjusting = on;
        self.send(Cmd::SetAdjusting(on));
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

    /// The page in front has the take's graph on it: only then is it drawn.
    pub fn shows_graph(&self) -> bool {
        self.setup.is_none() && self.tab == Tab::Home
    }

    /// Draw the graphs only while someone can be looking at them: the window
    /// is open, on screen, in front, and on a page with the graph.
    pub fn sync_preview(&mut self) {
        self.send(Cmd::Preview(
            self.open && self.shown && self.focused && self.shows_graph(),
        ));
        // Not only in front: the call is, while this is beside it.
        self.send(Cmd::Meeting(crate::session::Ask::Watch(
            self.open && self.shown && self.setup.is_none() && self.tab == Tab::Meetings,
        )));
        self.sync_sample();
        self.sync_meter();
        self.sync_practice();
    }

    /// The preview was laid out this wide: draw it at that width.
    fn preview_laid_out(&mut self, w: f32) {
        if (w - self.preview_w).abs() > 0.5 {
            self.preview_w = w;
            if let Some(meter) = &self.meter {
                meter.set_width(w);
            }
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
                if !s.cfg.polish.models.contains_key(&backend)
                    && !models.iter().any(|m| m == polish::default_model(&backend))
                    && let Some(quick) = polish::pick_quick(&models)
                {
                    s.cfg.polish.models.insert(backend, quick);
                    s.changed();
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
        let Some(model) = self.models.iter().find(|m| m.id == id).cloned() else {
            return;
        };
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
        self.sync_sample();
        if self.tab == Tab::Look || self.setup.is_some() {
            self.draw_thumbs();
        }
    }

    /// (Re)register the global hotkeys from the config. Main thread only.
    pub fn listen(&mut self) {
        self.listener = None;
        self.send(Cmd::Hold(false));
        let Some(tx) = self.tx.clone() else { return };
        let me = self.me.clone();
        let on = move |fired| {
            route(fired, &tx, me.as_ref());
        };
        // The terminal app's daemon already holds these keys and passes them
        // on to us (see wrat-core's daemon). Listening as well would fire
        // twice. The during-a-take shortcuts are never the daemon's: this
        // app registers them itself, whoever has the others.
        if wrat_core::daemon::daemon_alive() {
            self.listener = Some(Listener::idle(on));
            self.arm_take_keys();
            return;
        }
        match hotkeys::listen(&self.cfg, on.clone()) {
            Ok(listener) => {
                if let Some(skipped) = listener.skipped.first() {
                    self.note = format!("Could not register {skipped}");
                }
                self.listener = Some(listener);
            }
            // The Dictate page has a button for that.
            Err(_) if self.cfg.hotkeys().is_empty() => {}
            Err(e) => self.note = e,
        }
        if self.listener.is_none() {
            self.listener = Some(Listener::idle(on));
        }
        self.arm_take_keys();
    }

    /// What a take is doing changed. Its shortcuts are registered the
    /// moment it starts recording and let go the moment it stops, so they
    /// never stand in the way of typing outside a take.
    pub fn set_status(&mut self, status: Status) {
        let was = self.status.phase == Phase::Recording;
        let written = status.meetings.last != self.status.meetings.last;
        let noted = status.noted.is_some() && status.noted != self.status.noted;
        let meeting = |s: &Status| s.meetings.recording.is_some();
        if let Some(tray) = &self.tray
            && meeting(&status) != meeting(&self.status)
        {
            tray.set_meeting(meeting(&status));
        }
        if !meeting(&status) {
            self.held.discarding = false;
        }
        self.status = status;
        if written && self.tab == Tab::Meetings {
            self.load_meetings();
        }
        if noted && self.tab == Tab::Notes {
            self.load_notes();
        }
        if was != (self.status.phase == Phase::Recording) {
            self.arm_take_keys();
        }
        crate::update::settle(self);
    }

    /// Register the during-a-take shortcuts while a take records (and no
    /// shortcut is being recorded in the window); none otherwise.
    pub fn arm_take_keys(&mut self) {
        let recording = self.status.phase == Phase::Recording && self.capturing.is_none();
        let keys = if recording {
            hotkeys::take_keys_for(&self.cfg)
        } else {
            Vec::new()
        };
        if let Some(listener) = self.listener.as_mut() {
            let skipped = listener.set_take_keys(&keys);
            if crate::session::stand_in_words().is_some() {
                let names: Vec<String> = keys
                    .iter()
                    .map(|(c, k)| format!("{} {}", c.canonical(), k.id()))
                    .collect();
                eprintln!(
                    "take keys: {} registered [{}], skipped {skipped:?}",
                    listener.take_keys_registered(),
                    names.join(", ")
                );
            }
            if let Some(skipped) = skipped.first() {
                self.note = format!("Could not register {skipped}");
            }
        }
    }

    /// The capsule (or the display) was dragged here: it stays here, on
    /// these displays, and the Look page says Custom.
    pub fn dragged_to(&mut self, r: [f32; 4]) {
        self.cfg.refresh();
        let screens = crate::place::arrangement(&crate::place::displays());
        let mode = self.cfg.desk.mode.clone();
        self.cfg.desk.custom = true;
        self.cfg.desk.set_spot(wrat_core::config::Spot {
            screens,
            mode,
            x: r[0],
            y: r[1],
            w: r[2],
            h: r[3],
        });
        self.changed();
    }

    /// Open the shortcut sheet, or put it away.
    pub fn toggle_sheet(&self) {
        if let Some(sheet) = &self.sheet {
            sheet();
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
            4 => &self.cfg.hotkey_search,
            5 => &self.cfg.hotkey_sheet,
            6 => &self.cfg.hotkey_note,
            7 => &self.cfg.hotkey_paste_last,
            8 => &self.cfg.hotkey_meeting,
            i if i >= TAKE => self
                .cfg
                .take_keys
                .get(hotkeys::TAKE_KEYS[(i - TAKE).min(hotkeys::TAKE_KEYS.len() - 1)].0),
            _ => &self.cfg.hotkey,
        }
    }

    fn slot_mut(&mut self, i: usize) -> &mut Option<String> {
        match i {
            1 => &mut self.cfg.hotkey_desktop,
            2 => &mut self.cfg.hotkey_both,
            3 => &mut self.cfg.hotkey_command,
            4 => &mut self.cfg.hotkey_search,
            5 => &mut self.cfg.hotkey_sheet,
            6 => &mut self.cfg.hotkey_note,
            7 => &mut self.cfg.hotkey_paste_last,
            8 => &mut self.cfg.hotkey_meeting,
            i if i >= TAKE => self
                .cfg
                .take_keys
                .get_mut(hotkeys::TAKE_KEYS[(i - TAKE).min(hotkeys::TAKE_KEYS.len() - 1)].0),
            _ => &mut self.cfg.hotkey,
        }
    }

    fn set_slot(&mut self, i: usize, combo: Option<Combo>) {
        // A during-a-take shortcut is registered, not watched for: it needs
        // a key with it.
        if i >= TAKE && combo.as_ref().is_some_and(Combo::is_modifier_only) {
            self.capturing = None;
            self.note = format!(
                "{} needs a key, like {}",
                slot_title(i),
                if cfg!(target_os = "macos") {
                    "⌃C"
                } else {
                    "Ctrl+C"
                }
            );
            self.listen();
            return;
        }
        let text = combo.as_ref().map(Combo::canonical);
        // One combo, one job: binding it here takes it away from wherever else
        // it was, or two hotkeys would fight over the same keys.
        if let Some(t) = &text {
            for other in 0..ALL_SLOTS {
                if other != i && self.slot(other).as_deref() == Some(t.as_str()) {
                    *self.slot_mut(other) = None;
                    let keys = combo.as_ref().map(crate::capsule::pretty);
                    self.lost = Some((other, keys.unwrap_or_default(), i));
                }
            }
        }
        *self.slot_mut(i) = text;
        self.note.clear();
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

/// Where a hotkey goes: "Search history" brings up the window on History,
/// ready to type; the others are takes, for the session. False once the
/// session is gone.
pub fn route(
    fired: hotkeys::Fired,
    tx: &Sender<Cmd>,
    me: Option<&rune::AppHandle<Studio>>,
) -> bool {
    use hotkeys::{Fired, TakeKey};
    match fired {
        // The setup's shortcut step: the press answers there.
        Fired::Press(None) | Fired::Release if setup::practising() => {
            if let (Fired::Press(_), Some(me)) = (fired, me) {
                me.update(|s: &mut Studio, tx: &mut Tx| s.practise(tx));
            }
            true
        }
        Fired::Press(Some(hotkeys::SEARCH)) | Fired::Take(TakeKey::History) => {
            if let Some(me) = me {
                search_from_anywhere(me);
            }
            true
        }
        Fired::Press(Some(hotkeys::SHEET)) => {
            if let Some(me) = me {
                me.update(|s: &mut Studio, _| s.toggle_sheet());
            }
            true
        }
        Fired::Take(TakeKey::Open) => {
            if let Some(me) = me {
                me.update(|s: &mut Studio, _| {
                    if let Some(open) = s.open_main.clone() {
                        open();
                    }
                });
            }
            true
        }
        _ => tx.send(Cmd::Fired(fired)).is_ok(),
    }
}

/// The window comes forward on History with the search field ready, from
/// wherever you are.
pub fn search_from_anywhere(me: &rune::AppHandle<Studio>) {
    me.update(|s: &mut Studio, tx: &mut Tx| {
        if let Some(open) = s.open_main.clone() {
            open();
        }
        s.open_search(tx);
    });
}

/// The native file picker, for one audio or video file to transcribe.
pub fn pick_file(tx: &mut Tx) {
    let options = rune::FileDialogOptions {
        title: "Transcribe a file".into(),
        ..Default::default()
    }
    .filter("Audio or video", &wrat_core::media::extensions());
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
    /// Points. How wide the page's content is.
    w: f32,
    /// The window is big enough for the setup to be drawn larger, or so low
    /// that it has to be drawn closer together.
    roomy: bool,
    tight: bool,
    t: Theme,
    accent: Color,
    /// The accent as text or a drawing on the page: dark enough on white,
    /// light enough on black.
    tint: Color,
    /// Text on the accent: black or white, whichever reads.
    on_accent: Color,
    /// The logo's four bars, in the palette's colours.
    marks: [Color; 4],
    hair: f32,
    dark: bool,
}

/// The colour as something to read on the page's background: a pale yellow
/// is no use on white, nor a navy on black.
fn readable(c: Color, dark: bool) -> Color {
    let [l, a, b, alpha] = c.to_oklab();
    let l = if dark { l.max(0.74) } else { l.min(0.55) };
    Color::from_oklab([l, a, b, alpha])
}

pub fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let dark = s.dark(cx);
    let pal = wrat_core::palette::of(&s.cfg);
    let accent = pal.accent(dark);
    let [window, tall] = cx.layout_size("window").unwrap_or([800.0, 620.0]);
    let mut t = tok::theme(dark);
    if !dark {
        // Lighter than Rune's: at its weight a button reads as switched off.
        t.control_track = Color::BLACK.alpha(0.06);
    }
    let p = Ink {
        w: (window - SIDEBAR_W - 2.0 * PAGE_PAD).min(PAGE_W),
        roomy: window >= 1000.0 && tall >= 760.0,
        tight: tall < 540.0,
        t,
        accent: srgb(accent),
        tint: readable(srgb(accent), dark),
        on_accent: srgb(wrat_core::palette::text_on(accent)),
        marks: crate::capsule::marks(&pal, dark),
        hair: 1.0 / cx.env().scale,
        dark,
    };
    // Keyboard focus shows in the palette's accent too.
    cx.focus_ring(2.0, 2.0, p.accent.alpha(0.85));
    if let Some(step) = s.setup {
        return setup::setup_view(s, p, step);
    }
    let page = match s.tab {
        Tab::Home => home(s, p),
        Tab::History => history_page(s, p),
        Tab::Look => look(s, p),
        Tab::Engine => speech(s, p),
        Tab::Shortcuts => shortcuts(s, p),
        Tab::Cleanup => cleanup(s, p),
        Tab::Access => access_page(s, p),
        Tab::About => about(s, p),
        Tab::Meetings => meetings_page::meetings_page(s, p),
        Tab::Notes => notes_page::notes_page(s, p),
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
            col()
                .key("page")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .child(
                    col()
                        .key("scroll")
                        .grow(1.0)
                        .min_w(0.0)
                        .min_h(0.0)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(
                            col()
                                .key(format!("content-{:?}", s.tab))
                                .w_full()
                                .px(PAGE_PAD)
                                .pt(26.0)
                                .pb(32.0)
                                .items_center()
                                // A wide window gets wider margins, not
                                // longer rows.
                                .child(page.w_full().max_w(PAGE_W)),
                        ),
                ),
        )
}

/// Points. The widest a page gets.
const PAGE_W: f32 = 720.0;

/// Points. The room on each side of a page.
const PAGE_PAD: f32 = 24.0;

/// Points.
const SIDEBAR_W: f32 = 176.0;

/// One page in the sidebar. `mark`: something there is waiting, and what a
/// screen reader says about it.
fn nav_item(s: &Studio, p: Ink, nav: Nav, mark: Option<(&str, Color)>) -> El {
    let t = p.t;
    let (tab, key, title, icon) = nav;
    let on = s.tab == tab;
    row()
        .key(key)
        .role("tab")
        .label(match mark {
            Some((says, _)) => format!("{title}, {says}"),
            None => title.to_string(),
        })
        .checked(on)
        .focusable(true)
        .hover_group()
        .h(29.0)
        .px(9.0)
        .gap(9.0)
        .center_y()
        .radius(radius::MD)
        .fill(if on {
            p.accent.alpha(if p.dark { 0.17 } else { 0.13 })
        } else {
            Color::TRANSPARENT
        })
        .hover(if on { Color::TRANSPARENT } else { t.hover })
        .on_press_tx(move |s: &mut Studio, tx: &mut Tx| {
            s.go(tab);
            tx.color_motion(motion::SNAPPY);
        })
        .child(controls::glyph(
            icon,
            17.0,
            if on { p.tint } else { t.text_secondary },
        ))
        .child(
            text(title)
                .font(if on { type_::TITLE } else { type_::BODY })
                .color(if on { t.text } else { t.text_secondary })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children(mark.map(|(_, tint)| el().key("mark").size(7.0, 7.0).radius(3.5).fill(tint)))
}

fn sidebar(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let missing = !s.access_missing().is_empty();
    let meeting = &s.status.meetings.recording;
    let mut nav = col().key("nav").role("list").gap(2.0);
    for item in TABS {
        let mark = match item.0 {
            Tab::Access if missing => Some(("something is not allowed yet", controls::amber(p))),
            Tab::Meetings if meeting.is_some() => Some(("one is being recorded", controls::red(p))),
            _ => None,
        };
        nav = nav.child(nav_item(s, p, item, mark));
    }
    let newer = s.update.newer().is_some();
    let (dot, state) = match &s.status.phase {
        Phase::Recording => (controls::red(p), "Recording".to_string()),
        Phase::Transcribing { .. } => (p.accent, "Transcribing".to_string()),
        Phase::Failed(_) => (controls::amber(p), "Last take failed".to_string()),
        _ if s.status.file.is_some() => (p.accent, "Transcribing a file".to_string()),
        _ if meeting.as_ref().is_some_and(|m| m.paused) => {
            (t.control_off, "Meeting paused".to_string())
        }
        _ if meeting.is_some() => (controls::red(p), "In a meeting".to_string()),
        _ if !s.status.meetings.writing.is_empty() => {
            (p.accent, "Writing up a meeting".to_string())
        }
        _ => (controls::green(p), "Ready".to_string()),
    };
    col()
        .key("sidebar")
        .w(SIDEBAR_W)
        .h_full()
        .px(10.0)
        .pt(46.0)
        .pb(space::S3)
        .gap(space::S3)
        .fill(if p.dark {
            Color::BLACK.alpha(0.16)
        } else {
            Color::BLACK.alpha(0.025)
        })
        .border_sides([0.0, p.hair, 0.0, 0.0], t.separator)
        .child(
            row()
                .key("brand")
                .px(9.0)
                .gap(9.0)
                .center_y()
                .child(crate::capsule::mark(p.marks, 18.0))
                .child(text("Wrat").font(TextStyle::new(15.0, 680.0)).color(t.text)),
        )
        .child(nav)
        .child(el().key("fill").grow(1.0))
        .children(models::fetching(s, p))
        .child(col().key("nav-end").role("list").child(nav_item(
            s,
            p,
            (Tab::About, "about", "About", &icons::INFO),
            newer.then_some(("an update is out", p.accent)),
        )))
        .child(
            row()
                .key("state")
                .px(12.0)
                .gap(11.0)
                .center_y()
                .child(el().key("state-dot").size(7.0, 7.0).radius(3.5).fill(dot))
                .child(
                    text(state)
                        .key("state-text")
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                ),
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
