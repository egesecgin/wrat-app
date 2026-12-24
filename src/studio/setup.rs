//! First-run setup, in the main window: the microphone, a speech model, a
//! shortcut, a try, the look, and where to find Wrat afterwards. One thing
//! on each screen, each one skippable; the Setup guide button on the Speech
//! page brings it back, and going through it again changes only what is
//! clicked.

use super::controls::*;
use super::meter::Meter;
use super::models::*;
use super::shortcuts::recorder;
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use wrat_core::engine::library;

/// The steps, in order.
pub const STEPS: [&str; 6] = [
    "Microphone",
    "Speech model",
    "Shortcut",
    "Try it",
    "Look",
    "Ready",
];
pub(super) const MIC: usize = 0;
pub(super) const MODEL: usize = 1;
pub(super) const KEYS: usize = 2;
pub(super) const TRY: usize = 3;
pub(super) const LOOK: usize = 4;
pub(super) const READY: usize = 5;

/// The shortcut step is up: a press answers on the screen and starts no
/// take. Here, and not in the state, because the listener's thread asks.
static PRACTICE: AtomicBool = AtomicBool::new(false);

pub(super) fn practising() -> bool {
    PRACTICE.load(Ordering::Relaxed)
}

/// Points. How wide a step's content gets.
const STEP_W: f32 = 540.0;

/// Where the setup had got to is kept beside the settings until it is done,
/// so quitting halfway picks up on the same step.
fn step_file() -> Option<std::path::PathBuf> {
    Some(Config::path()?.with_file_name("setup.step"))
}

/// The step an unfinished setup was left on.
pub fn left_at() -> Option<usize> {
    let said = std::fs::read_to_string(step_file()?).ok()?;
    said.trim().parse().ok().filter(|s| *s < STEPS.len())
}

impl Studio {
    pub fn open_setup(&mut self) {
        self.end_capture();
        self.note.clear();
        self.refresh_access();
        self.ask_system_language();
        if self.cfg.hotkey.is_none() {
            self.cfg.hotkey = Some("ctrl+x".into());
            self.changed();
            self.listen();
        }
        let at = if self.cfg.setup_done {
            0
        } else {
            left_at().unwrap_or(0)
        };
        self.enter_step(at);
    }

    /// Done, or skipped: it does not come back by itself.
    pub fn close_setup(&mut self) {
        self.end_capture();
        // Whatever can hear is what takes use, skipped or not.
        self.settle();
        self.setup = None;
        self.meter = None;
        self.set_adjusting(false);
        self.note.clear();
        self.tab = Tab::Home;
        if let Some(file) = step_file() {
            let _ = std::fs::remove_file(file);
        }
        if !self.cfg.setup_done {
            self.cfg.setup_done = true;
            // Allowed before, by an earlier copy: it was for this.
            self.cfg.auto_paste |= self.access.1;
            self.changed();
        }
        self.sync_preview();
    }

    pub fn setup_step(&mut self, to: usize) {
        // Going on from the model step: a choice that is not here yet comes
        // in the background, and what is here is used until then.
        if self.setup == Some(MODEL) && to > MODEL {
            if let Some(pick) = self.setup_pick.take() {
                self.choose(&pick.0, &pick.1);
            }
            self.settle();
        }
        self.end_capture();
        self.note.clear();
        self.refresh_access();
        self.enter_step(to.min(STEPS.len() - 1));
    }

    fn enter_step(&mut self, step: usize) {
        self.setup = Some(step);
        if !self.cfg.setup_done
            && let Some(file) = step_file()
        {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(file, format!("{step}\n"));
        }
        (self.pressed, self.practised) = (None, false);
        if step == LOOK {
            self.draw_thumbs();
        }
        // The overlay can be moved on the step that is about how it looks.
        let adjust = step == LOOK;
        if self.adjusting != adjust {
            self.set_adjusting(adjust);
        }
        self.sync_preview();
        self.sync_meter();
    }

    /// The shortcut answers in the window only while the step about it can be
    /// seen. Anywhere else it starts a take.
    pub(super) fn sync_practice(&self) {
        let seen = self.setup == Some(KEYS) && self.open && self.shown;
        PRACTICE.store(seen, Ordering::Relaxed);
    }

    /// The microphone is open exactly while the first step can show it.
    pub(super) fn sync_meter(&mut self) {
        let wanted = self.setup == Some(MIC)
            && self.access.0 == State::Allowed
            && self.open
            && self.shown
            && self.tx.is_some()
            && !cfg!(test);
        if !wanted {
            self.meter = None;
        } else if self.meter.is_none() {
            self.meter = Some(Meter::start(
                self.cfg.device.clone(),
                self.cfg.desk.viz.clone(),
                wrat_core::palette::of(&self.cfg),
                self.preview.clone(),
                self.preview_w,
            ));
        }
    }

    /// The shortcut was pressed on its step.
    pub(super) fn practise(&mut self, tx: &mut Tx) {
        self.pressed = Some(std::time::Instant::now());
        self.practised = true;
        tx.wake_after(Duration::from_millis(60));
    }

    /// The card chosen on the model step: the one clicked, else what is
    /// already used, else the best one while something can hear meanwhile,
    /// else the smallest.
    pub(super) fn setup_choice(&self) -> (String, String) {
        if let Some(pick) = &self.setup_pick {
            return pick.clone();
        }
        if let Some(want) = &self.lib.want {
            return want.clone();
        }
        let offers = self.offers();
        let now = self.can_hear();
        // Chosen before, or with a key just put in: that stays.
        if let Some(now) = &now
            && (self.cfg.setup_done || engine::is_cloud(&now.0))
        {
            return now.clone();
        }
        let pick = match &now {
            Some(_) => offers.first(),
            None => offers.iter().find(|o| o.key == "small").or(offers.first()),
        };
        pick.map(|o| (o.engine.clone(), o.id.clone()))
            .unwrap_or_default()
    }
}

/// A step's title and the line under it, in the middle.
fn title(p: Ink, words: &str, about: &str) -> El {
    col()
        .key("heading")
        .w_full()
        .items_center()
        .gap(8.0)
        .child(
            text(words.to_string())
                .key("title")
                .font(if p.tight {
                    TextStyle::new(26.0, 700.0).lh(31.0)
                } else if p.roomy {
                    TextStyle::new(38.0, 700.0).lh(46.0)
                } else {
                    TextStyle::new(30.0, 700.0).lh(36.0)
                })
                .color(p.t.text)
                .wrap()
                .align(rune::Align::Center),
        )
        .children((!about.is_empty()).then(|| {
            text(about.to_string())
                .key("aside")
                .font(if p.tight {
                    TextStyle::new(14.0, 400.0).lh(20.0)
                } else if p.roomy {
                    TextStyle::new(17.0, 400.0).lh(25.0)
                } else {
                    TextStyle::new(15.0, 400.0).lh(22.0)
                })
                .color(p.t.text_secondary)
                .wrap()
                .align(rune::Align::Center)
        }))
}

/// A small line in the middle, under what it is about.
fn caption(p: Ink, key: &str, words: &str, tint: Color) -> El {
    let _ = p;
    text(words.to_string())
        .key(key)
        .font(TextStyle::new(13.0, 500.0).lh(19.0))
        .color(tint)
        .wrap()
        .align(rune::Align::Center)
}

/// The step's one button, larger than the ones on the pages.
fn big_button(p: Ink, key: &str, label: &str, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(38.0)
        .min_w(120.0)
        .px(22.0)
        .center()
        .radius(19.0)
        .fill(p.accent)
        .hover(Color::WHITE.alpha(0.12))
        .press(Color::BLACK.alpha(0.12))
        .on_press_tx(f)
        .child(
            text(label)
                .font(TextStyle::new(14.0, 600.0))
                .color(p.on_accent),
        )
}

/// Words that can be pressed, for what most people leave alone.
fn word_button(p: Ink, key: &str, label: &str, f: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(32.0)
        .px(12.0)
        .center()
        .radius(16.0)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press_tx(f)
        .child(
            text(label)
                .font(TextStyle::new(13.0, 500.0))
                .color(p.t.text_secondary),
        )
}

pub(super) fn setup_view(s: &Studio, p: Ink, step: usize) -> El {
    let t = p.t;
    let body = match step {
        MIC => mic_step(s, p),
        MODEL => model_step(s, p),
        KEYS => keys_step(s, p),
        TRY => try_step(s, p),
        LOOK => look_step(s, p),
        _ => ready_step(s, p),
    };
    let last = step == READY;
    let next = if last {
        big_button(p, "finish", "Done", |s: &mut Studio, _: &mut Tx| {
            s.close_setup()
        })
    } else {
        // What pressing it does, when it does more than go on.
        let label = if step == MODEL && will_download(s) {
            "Download and continue"
        } else {
            "Continue"
        };
        big_button(p, "next", label, move |s: &mut Studio, _: &mut Tx| {
            s.setup_step(step + 1)
        })
    };
    let dots = STEPS
        .iter()
        .enumerate()
        .fold(row().key("dots").gap(7.0).center_y(), |r, (i, _)| {
            r.child(
                el().key(format!("dot{i}"))
                    .size(if i == step { 22.0 } else { 7.0 }, 7.0)
                    .radius(3.5)
                    .fill(if i <= step { p.accent } else { t.control_off })
                    .motion(motion::SNAPPY)
                    .a11y_hidden(),
            )
        });
    // Three equal parts, so the steps' marks stay in the middle whatever
    // the buttons beside them say.
    let footer = row()
        .key("setup-footer")
        .w_full()
        // Under the step, not out in the corners of a wide window.
        .max_w(if p.roomy {
            STEP_W + 120.0 + 2.0 * space::S6
        } else {
            900.0
        })
        .self_center()
        .h(match (p.roomy, p.tight) {
            (true, _) => 110.0,
            (_, true) => 58.0,
            _ => 66.0,
        })
        .px(20.0)
        .center_y()
        .child(
            row()
                .key("foot-left")
                .grow(1.0)
                .w(0.0)
                .center_y()
                .children((step > 0).then(|| {
                    word_button(p, "back", "Back", move |s: &mut Studio, _: &mut Tx| {
                        s.setup_step(step - 1)
                    })
                }))
                .children((!last).then(|| {
                    word_button(
                        p,
                        "skip-setup",
                        "Skip setup",
                        |s: &mut Studio, _: &mut Tx| s.close_setup(),
                    )
                })),
        )
        .child(
            row()
                .key("step")
                .label(format!(
                    "Step {} of {}, {}",
                    step + 1,
                    STEPS.len(),
                    STEPS[step]
                ))
                .child(dots),
        )
        .child(
            row()
                .key("foot-right")
                .grow(1.0)
                .w(0.0)
                .center_y()
                .justify_end()
                .child(next),
        );
    let page = col()
        .key(format!("setup-step{step}"))
        .w_full()
        .max_w(if p.roomy { STEP_W + 120.0 } else { STEP_W })
        .items_center()
        .gap(match (p.roomy, p.tight) {
            (true, _) => 30.0,
            (_, true) => 13.0,
            _ => 22.0,
        })
        .children(body)
        .children((!s.note.is_empty()).then(|| caption(p, "note", &s.note, p.tint)));
    col()
        .key("window")
        .role("window")
        .w_full()
        .h_full()
        .fill(t.bg)
        .on_drop_files(|s: &mut Studio, files, _| s.transcribe_files(files))
        .on_drop_hover(|s: &mut Studio, over, _| s.drop_over = over)
        .border(if s.drop_over { 2.0 } else { 0.0 }, p.accent)
        .child(
            col()
                .key("scroll")
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .key("setup")
                        .w_full()
                        .grow(1.0)
                        .px(space::S6)
                        // The window's buttons are up there.
                        .pt(if p.tight { 28.0 } else { 40.0 })
                        .pb(if p.tight { 4.0 } else { 12.0 })
                        .items_center()
                        .justify_center()
                        .child(page),
                ),
        )
        .child(footer)
}

/// The model step's button starts a download.
fn will_download(s: &Studio) -> bool {
    let (engine, id) = s.setup_choice();
    !engine::is_cloud(&engine)
        && s.lib.want.as_ref() != Some(&(engine.clone(), id.clone()))
        && !library::list(&engine)
            .iter()
            .any(|m| m.id == id && m.ready())
}

fn mic_step(s: &Studio, p: Ink) -> Vec<El> {
    let (mic, ax) = s.access;
    let allowed = mic == State::Allowed;
    let trouble = s.meter.as_ref().and_then(Meter::trouble);
    let heard = s.heard;
    let panel = preview_panel(s, p, "mic-graph").py(16.0);
    let panel = if allowed {
        panel
    } else {
        // Nothing to draw yet: the way to it sits where the graph will be.
        let (label, about) = match mic {
            State::Denied => (
                "Open System Settings",
                "The microphone is turned off for Wrat",
            ),
            _ => ("Allow the microphone", "macOS asks once"),
        };
        col()
            .key("mic-ask")
            .w_full()
            .h(182.0)
            .gap(12.0)
            .center()
            .radius(16.0)
            .fill(p.t.card)
            .border(p.hair, p.t.card_border)
            .child(glyph(&icons::MIC, 34.0, p.tint))
            .child(big_button(
                p,
                "allow-mic",
                label,
                |s: &mut Studio, tx: &mut Tx| {
                    if s.access.0 == State::Denied {
                        access::open_pane(Pane::Microphone);
                    } else {
                        access::ask_microphone();
                    }
                    s.refresh_access();
                    tx.wake_after(Duration::from_millis(300));
                },
            ))
            .child(caption(p, "mic-about", about, p.t.text_secondary))
    };
    let said = match (&trouble, allowed, heard) {
        (Some(why), ..) => Some((why.clone(), amber(p))),
        (_, true, true) => Some(("That is your voice".to_string(), green(p))),
        (_, true, false) => Some(("Say something and watch it move".into(), p.t.text_secondary)),
        _ => None,
    };
    let accessibility = row()
        .key("ax")
        .w_full()
        .min_h(48.0)
        .px(14.0)
        .gap(12.0)
        .center_y()
        .radius(radius::LG)
        .fill(p.t.card)
        .border(p.hair, p.t.card_border)
        .child(glyph(&icons::POINTER, 17.0, p.t.text_secondary))
        .child(
            text("Accessibility lets Wrat paste where you are typing. Optional.")
                .key("ax-about")
                .font(TextStyle::new(12.5, 400.0).lh(18.0))
                .color(p.t.text)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
        .child(if ax {
            state_label(p, "ax-state", "Allowed")
        } else {
            button(p, "allow-ax", "Allow", |s: &mut Studio| {
                // Asked for this, so it is switched on.
                s.cfg.auto_paste = true;
                s.changed();
                super::permissions::ask_accessibility(s);
            })
        });
    vec![
        title(p, "Let Wrat hear you", ""),
        panel,
        el().key("said")
            .min_h(19.0)
            .children(said.map(|(words, tint)| caption(p, "mic-said", &words, tint))),
        accessibility,
    ]
}

fn model_step(s: &Studio, p: Ink) -> Vec<El> {
    let now = s.can_hear();
    let chosen = s.setup_choice();
    let mut offers = s.offers();
    // What is in use already, when it is none of these.
    if let Some((engine, id)) = &now
        && (s.cfg.setup_done || engine::is_cloud(engine))
        && !offers.iter().any(|o| o.engine == *engine && o.id == *id)
    {
        offers.insert(
            0,
            Offer {
                key: "now",
                title: if engine::is_cloud(engine) {
                    engine::label(engine)
                } else {
                    "What you use now"
                },
                engine: engine.clone(),
                id: id.clone(),
            },
        );
    }
    let mut list = col().key("offers").role("radiogroup").w_full().gap(8.0);
    for o in &offers {
        let on = (o.engine.as_str(), o.id.as_str()) == (chosen.0.as_str(), chosen.1.as_str());
        let pick = (o.engine.clone(), o.id.clone());
        list = list.child(offer_card(s, p, o, on, move |s: &mut Studio| {
            s.lib.failed = None;
            s.setup_pick = Some(pick.clone());
        }));
    }
    let about = match (&now, will_download(s), s.lib.want.is_some()) {
        (Some(_), true, _) => {
            "A small model is here already. The one you pick downloads while you go on."
        }
        (_, _, true) => "It downloads while you go on.",
        (Some(_), ..) => "It turns your voice into words, on this Mac.",
        (None, ..) => {
            "It turns your voice into words, on this Mac. You can go on while it downloads."
        }
    };
    let trouble = fetch_trouble(s).map(|(why, waits)| {
        row()
            .key("fetch-trouble")
            .gap(space::S3)
            .center_y()
            .child(caption(p, "why", &why, amber(p)).shrink())
            .children(waits.then(|| {
                small_button(p, "stop-waiting", "Stop", |s: &mut Studio| {
                    s.stop_fetching()
                })
            }))
    });
    let cancel = s.download.is_some().then(|| {
        word_button(
            p,
            "cancel-download",
            "Cancel download",
            |s: &mut Studio, _: &mut Tx| s.stop_fetching(),
        )
    });
    let language = row()
        .key("setup-language")
        .gap(10.0)
        .center_y()
        .child(
            text("I speak")
                .font(TextStyle::new(13.0, 450.0))
                .color(p.t.text_secondary),
        )
        .child(super::speech::language_picker(s, p));
    let online = word_button(
        p,
        "setup-online",
        if s.setup_cloud {
            "Keep it on this Mac"
        } else {
            "Use an online service"
        },
        |s: &mut Studio, _: &mut Tx| {
            s.setup_cloud = !s.setup_cloud;
            if !s.setup_cloud && engine::is_cloud(&s.cfg.engine) {
                s.cfg.engine.clear();
                s.changed();
            }
        },
    );
    vec![
        title(p, "Pick a speech model", about),
        list,
        row()
            .key("model-foot")
            .w_full()
            .flex_wrap()
            .gaps(8.0, 8.0)
            .center_y()
            .justify_between()
            .child(language)
            .child(online),
    ]
    .into_iter()
    .chain(s.setup_cloud.then(|| cloud_card(s, p)))
    .chain(trouble)
    .chain(cancel)
    .collect()
}

/// An online service in place of a model: which, and its key.
fn cloud_card(s: &Studio, p: Ink) -> El {
    let services: Vec<(&'static str, &'static str)> = engine::ENGINES
        .iter()
        .filter(|id| engine::is_cloud(id))
        .map(|id| (*id, engine::label(id)))
        .collect();
    let mut rows = vec![el().key("cloud-pick").px(space::S3).py(12.0).child(chips(
        p,
        "cloud",
        &services,
        &s.cfg.engine,
        false,
        |s: &mut Studio, id| {
            s.cfg.engine = id.to_string();
            s.models = engine::models(id);
            s.api_key = TextEdit::new("");
            s.key_editing = false;
            s.setup_pick = None;
            s.changed();
        },
    ))];
    if engine::is_cloud(&s.cfg.engine) {
        rows.push(cloud_key_row(s, p, &s.cfg.engine));
    }
    rows.push(hint_row(
        p,
        "cloud-says",
        "Recordings are sent to the service you pick.",
    ));
    section_bare(p, "setup-cloud", rows)
}

fn keys_step(s: &Studio, p: Ink) -> Vec<El> {
    let combo = s.cfg.hotkey.as_deref().and_then(Combo::parse);
    let capturing = s.capturing == Some(0);
    let lit = s.pressed.is_some();
    let keys: El = match (&combo, capturing) {
        (_, true) => text("Press the new keys")
            .key("capture-says")
            .font(TextStyle::new(20.0, 600.0))
            .color(p.tint),
        (Some(c), _) => keycaps(p, c, Cap::Huge, lit),
        (None, _) => text("No shortcut")
            .key("no-keys")
            .font(TextStyle::new(20.0, 600.0))
            .color(p.t.text_secondary),
    };
    let says = match (capturing, s.practised) {
        (true, _) => ("Esc keeps the old one", p.t.text_secondary),
        (_, true) => ("It works", green(p)),
        _ => ("Press it now", p.t.text_secondary),
    };
    vec![
        title(
            p,
            "Your shortcut",
            "Press it in any app to start talking, and again to stop.",
        ),
        col()
            .key("keys-stage")
            .w_full()
            .h(if p.tight { 126.0 } else { 164.0 })
            .center()
            .gap(if p.tight { 10.0 } else { 18.0 })
            .radius(18.0)
            .fill(if lit { p.accent.alpha(0.12) } else { p.t.card })
            .border(p.hair, if lit { p.accent } else { p.t.card_border })
            .motion(motion::SNAPPY)
            .child(keys)
            .child(caption(p, "keys-say", says.0, says.1)),
        section_bare(
            p,
            "setup-keys",
            vec![
                setting(
                    p,
                    "slot0",
                    "Dictate",
                    "Click it to record other keys",
                    recorder(s, p, 0),
                    None,
                ),
                setting(
                    p,
                    "hold",
                    "Hold to talk",
                    "A tap still starts and stops",
                    toggle(p, s.cfg.push_to_talk()),
                    Some(|s: &mut Studio| {
                        s.cfg.push_to_talk = Some(!s.cfg.push_to_talk());
                        s.changed();
                        s.listen();
                    }),
                ),
            ],
        ),
    ]
}

fn try_step(s: &Studio, p: Ink) -> Vec<El> {
    let t = p.t;
    let recording = s.status.phase == Phase::Recording;
    let deaf = s.can_hear().is_none();
    let (said, big, tint): (String, bool, Color) = match &s.status.phase {
        Phase::Recording => ("Listening…".into(), false, t.text_secondary),
        Phase::Transcribing { .. } => ("Writing it down…".into(), false, t.text_secondary),
        Phase::Failed(why) => (why.clone(), false, amber(p)),
        _ if s.status.file.is_some() => ("Transcribing the file…".into(), false, t.text_secondary),
        _ => match &s.status.last {
            Some(words) => (words.clone(), true, t.text),
            None if deaf => match (&s.download, fetch_trouble(s)) {
                (Some(dl), _) => (
                    format!(
                        "The speech model is still on its way, {:.0}%",
                        dl.progress().unwrap_or(0.0) * 100.0
                    ),
                    false,
                    t.text_secondary,
                ),
                (_, Some((why, _))) => (why, false, amber(p)),
                _ => (
                    "There is no speech model yet. Go back one step to pick one.".into(),
                    false,
                    amber(p),
                ),
            },
            None => (
                "Your words show here".into(),
                false,
                t.text_secondary.alpha(0.7),
            ),
        },
    };
    let size = match said.chars().count() {
        _ if !big => 16.0,
        0..=70 => 28.0,
        71..=160 => 22.0,
        _ => 17.0,
    };
    let label = if recording { "Stop" } else { "Start talking" };
    let ink = if recording { Color::WHITE } else { p.on_accent };
    let record = row()
        .key("try-record")
        .role("button")
        .label(label)
        .focusable(true)
        .disabled(deaf && !recording)
        .h(44.0)
        .px(24.0)
        .gap(10.0)
        .center()
        .radius(22.0)
        .fill(if recording { red(p) } else { p.accent })
        .opacity(if deaf && !recording { 0.4 } else { 1.0 })
        .hover(Color::WHITE.alpha(0.1))
        .press(Color::BLACK.alpha(0.12))
        .on_press(|s: &mut Studio| s.send(Cmd::Toggle(None)))
        .child(
            el().key("dot")
                .size(10.0, 10.0)
                .radius(if recording { 2.0 } else { 5.0 })
                .fill(ink),
        )
        .child(text(label).font(TextStyle::new(15.0, 600.0)).color(ink));
    let keys = s.cfg.hotkey.as_deref().and_then(Combo::parse).map(|c| {
        row()
            .key("try-keys")
            .gap(8.0)
            .center_y()
            .child(
                text("or press")
                    .font(TextStyle::new(13.0, 400.0))
                    .color(t.text_secondary),
            )
            .child(keycaps(p, &c, Cap::Row, recording))
    });
    vec![
        title(p, "Say something", ""),
        col()
            .key("try-text")
            .w_full()
            .min_h(190.0)
            .px(26.0)
            .py(22.0)
            .center()
            .radius(18.0)
            .fill(t.card)
            .border(p.hair, if recording { red(p) } else { t.card_border })
            .child(
                text(said)
                    .key("transcript")
                    .font(TextStyle::new(size, if big { 550.0 } else { 450.0 }).lh(size * 1.35))
                    .color(tint)
                    .wrap()
                    .selectable(true)
                    .align(rune::Align::Center),
            ),
        row()
            .key("try-row")
            .gap(14.0)
            .center_y()
            .child(record)
            .children(keys),
    ]
}

fn look_step(s: &Studio, p: Ink) -> Vec<El> {
    vec![
        title(p, "Pick a look", ""),
        super::look::overlay(s, p, "setup-look"),
        super::look::view_thumbs(s, p, &QUICK_VIEWS),
        super::colors::dots(s, p),
        caption(
            p,
            "setup-overlay-hint",
            "The overlay on your screen can be dragged and resized while you are here.",
            p.t.text_secondary,
        ),
    ]
}

/// The views on the look step; the rest are on the Look page.
const QUICK_VIEWS: [&str; 6] = ["wave", "bars", "rings", "plasma", "warp", "ridge"];

fn ready_step(s: &Studio, p: Ink) -> Vec<El> {
    let combo = s.cfg.hotkey.as_deref().and_then(Combo::parse);
    let how = if s.cfg.push_to_talk() {
        "Hold it and talk, or tap it to start and stop"
    } else {
        "Press it to start, press it again to stop"
    };
    let mut out = vec![
        title(p, "Ready", ""),
        col()
            .key("ready-keys")
            .items_center()
            .gap(16.0)
            .pt(6.0)
            .children(combo.map(|c| keycaps(p, &c, Cap::Huge, false)))
            .child(caption(p, "ready-how", how, p.t.text)),
        menu_bar(p),
        caption(
            p,
            "ready-where",
            "Wrat stays in the menu bar. Click its icon to open this window.",
            p.t.text,
        ),
    ];
    if cfg!(target_os = "macos") {
        out.push(section_bare(
            p,
            "ready-login",
            vec![setting(
                p,
                "login",
                "Open at login",
                "",
                toggle(p, s.at_login),
                Some(super::look::flip_login),
            )],
        ));
    }
    out
}

/// The right end of a menu bar, with Wrat's mark in it: what to look for.
fn menu_bar(p: Ink) -> El {
    let quiet = p.t.text_secondary.alpha(0.55);
    let blank = |key: &str, w: f32| {
        el().key(key)
            .size(w, 10.0)
            .radius(3.0)
            .fill(quiet.alpha(0.3))
    };
    row()
        .key("menu-bar")
        .w_full()
        .h(34.0)
        .px(14.0)
        .gap(14.0)
        .center_y()
        .justify_end()
        .radius(9.0)
        .fill(p.t.card)
        .border(p.hair, p.t.card_border)
        .a11y_hidden()
        .child(blank("a", 22.0))
        .child(
            row()
                .key("mark-here")
                .h(26.0)
                .px(9.0)
                .center()
                .radius(7.0)
                .fill(p.accent.alpha(0.2))
                .outline(1.5, 0.0, p.accent)
                .child(crate::capsule::mark([p.t.text; 4], 15.0)),
        )
        .child(blank("b", 16.0))
        .child(blank("c", 26.0))
        .child(
            text("9:41")
                .font(TextStyle::new(12.5, 500.0))
                .color(p.t.text_secondary),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_left_halfway_is_picked_up_there() {
        crate::test_home();
        let file = step_file().unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "2\n").unwrap();
        assert_eq!(left_at(), Some(2));
        std::fs::write(&file, "77\n").unwrap();
        assert_eq!(left_at(), None);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(left_at(), None);
    }
}
