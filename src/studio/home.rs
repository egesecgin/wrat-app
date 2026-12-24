//! Dictate: the graph and the button, what a take uses, and the last take.

use super::controls::*;
use super::models::{fetch_trouble, nice_name};
use super::*;
use crate::session::{Save, Unfinished};
use wrat_core::engine::library;
use wrat_core::segments::Format;

pub(super) fn home(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let mut page = col()
        .key("home")
        .gap(14.0)
        .child(hero(s, p))
        .child(uses(s, p))
        .child(
            row()
                .key("under-panel")
                .gap(space::S3)
                .center_y()
                .child(
                    text(destination(&s.cfg))
                        .key("destination")
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(button_tx(
                    p,
                    "transcribe-file",
                    "Transcribe a file…",
                    |_: &mut Studio, tx: &mut Tx| pick_file(tx),
                )),
        )
        .children((!s.note.is_empty()).then(|| note(p, &s.note)));
    if s.status.file.is_some() {
        page = page.child(file_card(s, p));
    }
    // What failed can be tried again; the button sits with the reason while
    // that shows.
    let again = s.status.retry.is_some();
    if let Some(problem) = &s.status.file_problem {
        page = page.child(if again {
            super::meetings_page::retry_card(p, problem)
        } else {
            banner(p, "file-problem", problem, amber(p))
        });
    }
    // A hand edit that broke the settings file: what is in use is not what
    // the file says, and that is worth knowing before anything else.
    if let Some(why) = s.cfg.load_error() {
        let words = format!(
            "The settings file has an error. The last settings that could be read are in use. {why}"
        );
        page = page.child(banner(p, "config-error", &words, amber(p)));
    }
    let missing = s.access_missing();
    if !missing.is_empty() {
        page = page.child(notice_card(
            p,
            "access-needed",
            &format!("Not allowed yet: {}", missing.join(", ")),
            vec![primary_button(p, "fix-access", "Fix", |s: &mut Studio| {
                s.go(Tab::Access)
            })],
        ));
    }
    page = page.children(deaf_notice(s, p));
    let said = again && s.status.file_problem.is_some();
    if again && !said {
        let words = match &s.status.phase {
            Phase::Failed(why) => why.split(" Your recording is safe").next().unwrap_or(why),
            _ => "The last take was not transcribed. Its recording is kept",
        };
        page = page.child(super::meetings_page::retry_card(p, words));
    } else if let Phase::Failed(why) = &s.status.phase {
        page = page.child(banner(p, "error", why, amber(p)));
    } else if let Some(notice) = &s.status.notice {
        page = page.child(banner(p, "notice", notice, p.accent));
    }
    if let Some(warning) = &s.status.warning {
        page = page.child(banner(p, "warning", warning, amber(p)));
    }
    if !s.status.takes.is_empty() {
        let rows = s.status.takes.iter().map(|t| unfinished(s, p, t));
        let title = "Not transcribed";
        page = page.child(section(p, "unfinished", title, rows.collect()));
    }
    page.child(match s.last_shown() {
        Some(_) => last_take(s, p),
        None => text("Your last take shows here. Drop an audio or video file anywhere on this window to transcribe it.")
            .key("intro")
            .font(TextStyle::new(13.0, 400.0).lh(20.0))
            .color(t.text_secondary)
            .px(space::S1)
            .wrap(),
    })
    .children(stats_line(s, p))
}

/// A take that wrat was quit in the middle of, with what can be done about
/// it.
fn unfinished(s: &Studio, p: Ink, t: &Unfinished) -> El {
    let asked = s.dropping.as_ref() == Some(&t.path);
    let name = wrat_core::media::file_name(&t.path);
    let path = t.path.clone();
    let about = match t.seconds {
        _ if asked => "Delete this recording?".into(),
        Some(secs) => format!("{}:{:02}", secs as u32 / 60, secs as u32 % 60),
        None => String::new(),
    };
    let actions = row().key("actions").gap(space::S2).center_y();
    setting(
        p,
        &format!("take-{name}"),
        &search::date_time(t.started, search::now()),
        &about,
        if asked {
            actions
                .child(danger_button(p, "take-yes", "Delete", |s: &mut Studio| {
                    if let Some(path) = s.dropping.take() {
                        s.send(Cmd::DropTake(path));
                    }
                }))
                .child(button(p, "take-no", "Keep", |s: &mut Studio| {
                    s.dropping = None
                }))
        } else {
            let gone = path.clone();
            actions
                .child(button_tx(
                    p,
                    "take-finish",
                    "Transcribe",
                    move |s: &mut Studio, _: &mut Tx| s.send(Cmd::FinishTake(path.clone())),
                ))
                .child(icon_button(
                    p,
                    "take-drop",
                    &icons::CROSS,
                    "Delete the recording",
                    move |s: &mut Studio, _: &mut Tx| s.dropping = Some(gone.clone()),
                ))
        },
        None,
    )
}

/// Where the words go, as one plain line.
fn destination(cfg: &Config) -> String {
    match (cfg.auto_paste, cfg.keep_clipboard) {
        (true, true) => "Words go where you are typing",
        (true, false) => "Words go where you are typing, and to the clipboard",
        (false, _) => "Words go to the clipboard",
    }
    .into()
}

/// The dark panel with the graph, and the one button.
fn hero(s: &Studio, p: Ink) -> El {
    let recording = s.status.phase == Phase::Recording;
    let busy = matches!(s.status.phase, Phase::Transcribing { .. });
    let combo = s.cfg.hotkey.as_deref().and_then(Combo::parse);
    let label = match &s.status.phase {
        Phase::Recording => "Stop",
        Phase::Transcribing { polishing: true } => "Rewriting…",
        Phase::Transcribing { .. } => "Transcribing…",
        _ => "Start dictation",
    };
    // White on the red of a take; on the accent, whichever reads.
    let ink = if recording { Color::WHITE } else { p.on_accent };
    // The panel is dark in either theme, and so is what sits on it.
    let on_dark = Ink {
        t: tok::theme(true),
        dark: true,
        ..p
    };
    let record = row()
        .key("record")
        .role("button")
        .label(label)
        .focusable(true)
        .h(46.0)
        .px(26.0)
        .gap(11.0)
        .center()
        .radius(23.0)
        .fill(if recording { red(on_dark) } else { p.accent })
        .shadow(
            4.0,
            18.0,
            if recording { red(on_dark) } else { p.accent }.alpha(0.35),
        )
        .opacity(if busy { 0.6 } else { 1.0 })
        .hover(Color::WHITE.alpha(0.1))
        .press(Color::BLACK.alpha(0.12))
        .motion(motion::SNAPPY)
        .on_press(move |s: &mut Studio| {
            // Dimmed: the shortcut starts the next take, this waits.
            if !busy {
                s.send(Cmd::Toggle(None));
            }
        })
        .child(
            el().key("record-dot")
                .size(11.0, 11.0)
                .radius(if recording { 2.5 } else { 5.5 })
                .fill(ink)
                .motion(motion::SNAPPY),
        )
        .child(
            text(label)
                .key("record-label")
                .font(TextStyle::new(15.0, 620.0))
                .color(ink),
        )
        .children(recording.then(|| {
            text("0:00")
                .key("record-clock")
                .live_text(&s.clock)
                .font(TextStyle::new(15.0, 600.0).features("'tnum' 1"))
                .color(ink.alpha(0.85))
        }));
    preview_panel(s, p, "home-preview")
        .pt(12.0)
        .pb(16.0)
        .gap(12.0)
        .child(record)
        .child(
            row()
                .key("record-keys")
                .h(26.0)
                .gap(8.0)
                .center_y()
                .children((combo.is_none() && !recording).then(|| {
                    small_button(
                        on_dark,
                        "set-shortcut",
                        "Set a shortcut",
                        |s: &mut Studio| s.go(Tab::Shortcuts),
                    )
                }))
                .children(
                    combo
                        .as_ref()
                        .map(|c| keycaps(on_dark, c, Cap::Row, recording)),
                )
                .children(combo.map(|_| {
                    text(match (recording, s.cfg.push_to_talk()) {
                        (true, _) => "to stop",
                        (_, true) => "tap, or hold to talk",
                        _ => "in any app",
                    })
                    .font(type_::LABEL)
                    .color(on_dark.t.text_secondary)
                })),
        )
}

/// One thing a take uses: what it is, what it is set to, and a menu to
/// change it.
fn tile(
    p: Ink,
    key: &'static str,
    icon: &'static rune::Icon,
    label: &str,
    value: &str,
    open: fn(&mut Studio, &mut Tx),
) -> El {
    let t = p.t;
    let narrow = p.w < 480.0;
    row()
        .key(key)
        .role("combobox")
        .label(format!("{label}: {value}"))
        .focusable(true)
        .min_w(0.0)
        .h(56.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(radius::LG)
        .fill(t.card)
        .border(p.hair, t.card_border)
        .shadow(1.0, 2.0, t.shadow)
        .hover(t.hover)
        .press(t.press)
        .on_press_tx(open)
        .children((!narrow).then(|| glyph(icon, 18.0, p.tint)))
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(label.to_string())
                        .key("label")
                        .font(TextStyle::new(11.0, 500.0))
                        .color(t.text_secondary),
                )
                .child(
                    text(value.to_string())
                        .key("value")
                        .font(TextStyle::new(13.0, 580.0))
                        .color(t.text)
                        .truncate(),
                ),
        )
        .children((!narrow).then(|| glyph(&icons::DOWN, 13.0, t.text_secondary)))
}

/// What a take uses, each a click from being something else.
fn uses(s: &Studio, p: Ink) -> El {
    let recording = s.status.phase == Phase::Recording;
    let engine = s.engine_id();
    let model = s.cfg.model_for(&engine);
    let speech = if engine::is_cloud(&engine) {
        engine::label(&engine).to_string()
    } else {
        nice_name(&model)
    };
    let sound = match s.cfg.source() {
        "desktop" => "System audio".to_string(),
        "both" => "Mic + system".to_string(),
        // While recording: the microphone the take really opened.
        _ if recording && !s.status.device.is_empty() => s.status.device.clone(),
        _ => s
            .cfg
            .device
            .clone()
            .unwrap_or_else(|| "System default".into()),
    };
    let style = if s.cfg.polish.backend.is_empty() {
        "As said"
    } else {
        polish::style_label(style_id(s)).map_or("Clean", |l| l.name)
    };
    el().key("uses")
        .w_full()
        .equal_columns(3)
        .gap(10.0)
        .child(tile(
            p,
            "use-speech",
            &icons::SPEECH,
            "Speech",
            &speech,
            open_speech_menu,
        ))
        .child(tile(
            p,
            "use-sound",
            &icons::MIC,
            "Listens to",
            &sound,
            open_sound_menu,
        ))
        .child(tile(
            p,
            "use-style",
            &icons::PEN,
            "Written as",
            style,
            open_style_menu,
        ))
}

/// The style's id, with the empty one by its name.
pub(super) fn style_id(s: &Studio) -> &str {
    match s.cfg.polish.style.as_str() {
        "" => "clean",
        id => id,
    }
}

const MORE: &str = "wrat:more";

/// What is on this Mac to transcribe with, and the way to more.
fn open_speech_menu(s: &mut Studio, tx: &mut Tx) {
    let mut options: Vec<(String, String)> = Vec::new();
    for e in engine::ENGINES {
        if engine::check(e, s.cfg.api_key_for(e).as_deref()).is_err() {
            continue;
        }
        if engine::is_cloud(e) {
            options.push((
                format!("{e} {}", s.cfg.model_for(e)),
                format!("{}, online", engine::label(e)),
            ));
            continue;
        }
        for m in library::list(e).iter().rev().filter(|m| m.ready()) {
            options.push((format!("{e} {}", m.id), nice_name(&m.id)));
        }
    }
    let engine = s.engine_id();
    let current = format!("{engine} {}", s.cfg.model_for(&engine));
    options.push((MORE.into(), "More under Speech…".into()));
    tx.popup_menu(
        PopupMenu::picker(options, &current),
        "use-speech",
        |s: &mut Studio, picked, _| match picked {
            Some(MORE) => s.go(Tab::Engine),
            Some(pick) => {
                if let Some((engine, id)) = pick.split_once(' ') {
                    let (engine, id) = (engine.to_string(), id.to_string());
                    if engine::is_cloud(&engine) {
                        s.set_want(None);
                        s.cfg.engine = engine.clone();
                        s.use_model(&engine, &id);
                    } else {
                        s.choose(&engine, &id);
                    }
                }
            }
            None => {}
        },
    );
}

const SYSTEM: &str = "wrat:desktop";
const BOTH: &str = "wrat:both";

/// The microphones, then the computer's own sound.
fn open_sound_menu(s: &mut Studio, tx: &mut Tx) {
    s.devices = audio::list_devices().unwrap_or_default();
    let mut options = super::speech::mic_options(&s.devices);
    options.push((SYSTEM.into(), "System audio".into()));
    options.push((BOTH.into(), "Mic + system".into()));
    let current = match s.cfg.source() {
        "desktop" => SYSTEM.to_string(),
        "both" => BOTH.to_string(),
        _ => s
            .cfg
            .device
            .clone()
            .unwrap_or_else(|| super::speech::SYSTEM_DEFAULT.to_string()),
    };
    tx.popup_menu(
        PopupMenu::picker(options, &current),
        "use-sound",
        |s: &mut Studio, picked, _| {
            let Some(id) = picked else { return };
            s.cfg.source = match id {
                SYSTEM => "desktop",
                BOTH => "both",
                _ => "mic",
            }
            .into();
            if id != SYSTEM && id != BOTH {
                s.cfg.device = (id != super::speech::SYSTEM_DEFAULT).then(|| id.to_string());
            }
            s.changed();
        },
    );
}

const AS_SAID: &str = "wrat:as-said";

/// The styles; without a rewrite to write them, the way to one.
fn open_style_menu(s: &mut Studio, tx: &mut Tx) {
    if s.cfg.polish.backend.is_empty() {
        let options = vec![
            (AS_SAID.to_string(), "As said".to_string()),
            (
                MORE.to_string(),
                "Set up the rewrite to use styles…".to_string(),
            ),
        ];
        tx.popup_menu(
            PopupMenu::picker(options, AS_SAID),
            "use-style",
            |s: &mut Studio, picked, _| {
                if picked == Some(MORE) {
                    s.go(Tab::Cleanup);
                }
            },
        );
        return;
    }
    let mut options: Vec<(String, String)> = polish::STYLE_LABELS
        .iter()
        .map(|l| (l.id.to_string(), l.name.to_string()))
        .collect();
    options.push((MORE.into(), "More under Post-processing…".into()));
    let current = style_id(s).to_string();
    tx.popup_menu(
        PopupMenu::picker(options, &current),
        "use-style",
        |s: &mut Studio, picked, _| match picked {
            Some(MORE) => s.go(Tab::Cleanup),
            Some(id) => {
                s.cfg.polish.style = id.to_string();
                s.trial = None;
                s.changed();
            }
            None => {}
        },
    );
}

/// A sentence that needs doing something about, and the buttons that do it.
pub(super) fn notice_card(p: Ink, key: &str, words: &str, actions: Vec<El>) -> El {
    let tint = amber(p);
    // Two buttons leave the words no room in a narrow window: they go below.
    let (beside, below) = if p.w < 480.0 && actions.len() > 1 {
        (Vec::new(), actions)
    } else {
        (actions, Vec::new())
    };
    let said = row()
        .key("said")
        .w_full()
        .gap(space::S3)
        .center_y()
        .child(glyph(&icons::WARN, 17.0, tint))
        .child(
            text(words.to_string())
                .key("message")
                .font(TextStyle::new(13.0, 450.0).lh(18.0))
                .color(p.t.text)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
        .children(beside);
    col()
        .key(key)
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(10.0)
        .radius(radius::LG)
        .fill(tint.alpha(if p.dark { 0.12 } else { 0.14 }))
        .border(p.hair, tint.alpha(0.4))
        .child(said)
        .children((!below.is_empty()).then(|| {
            row()
                .key("ways")
                .gap(space::S2)
                .justify_end()
                .children(below)
        }))
}

/// A take started now would not be understood: why, and a button that fixes
/// it. None when all is well.
pub(super) fn deaf_notice(s: &Studio, p: Ink) -> Option<El> {
    let engine = s.engine_id();
    let model = s.cfg.model_for(&engine);
    let hears = s.can_hear();
    if hears.as_ref() == Some(&(engine.clone(), model.clone())) {
        return None;
    }
    // Something else here works: that is always one of the ways out.
    let instead = hears.map(|(_, id)| {
        button(
            p,
            "use-instead",
            &format!("Use {}", nice_name(&id)),
            |s: &mut Studio| s.settle(),
        )
    });
    let card = |words: &str, fix: Option<El>| {
        Some(notice_card(
            p,
            "engine-missing",
            words,
            instead.clone().into_iter().chain(fix).collect(),
        ))
    };
    if let Some(dl) = &s.download {
        let words = format!(
            "The speech model is on its way, {:.0}%",
            dl.progress().unwrap_or(0.0) * 100.0
        );
        return card(&words, None);
    }
    if let Some((why, waits)) = fetch_trouble(s) {
        let again = (!waits).then(|| {
            primary_button(p, "fix-model", "Try again", |s: &mut Studio| {
                if let Some((engine, id, _)) = s.lib.failed.clone() {
                    s.choose(&engine, &id);
                }
            })
        });
        return card(&why, again);
    }
    if s.warm.is_some() {
        return card(&format!("Getting {} ready…", nice_name(&model)), None);
    }
    if s.lib.install.is_some() {
        return card(&format!("Installing {}…", engine::label(&engine)), None);
    }
    match engine::check(&engine, s.cfg.api_key_for(&engine).as_deref()) {
        Err(m) if engine::is_cloud(&engine) => card(
            &m.message,
            Some(primary_button(
                p,
                "fix-key",
                "Add a key",
                |s: &mut Studio| {
                    s.go(Tab::Engine);
                    s.unfold("engines");
                },
            )),
        ),
        Err(m) if wrat_core::onboard::install_command(&engine).is_some() => card(
            s.lib.install_failed.as_ref().unwrap_or(&m.message),
            Some(primary_button_tx(
                p,
                "fix-install",
                "Install",
                |s: &mut Studio, tx: &mut Tx| s.install_engine(tx),
            )),
        ),
        // Nothing here can install it: say what does.
        Err(m) => Some(engine_missing(
            p,
            "engine-missing",
            &m,
            "Open website",
            Some(amber(p)),
        )),
        Ok(()) => {
            let have = library::list(&engine).into_iter().find(|m| m.id == model);
            let size = have.as_ref().map(|m| library::size(m.bytes));
            let words = if have.is_some_and(|m| m.ready()) {
                format!("{} does not know your language", nice_name(&model))
            } else if instead.is_some() {
                format!("{} is not on this Mac yet", nice_name(&model))
            } else {
                "There is no speech model on this Mac yet".to_string()
            };
            let label = match size {
                Some(size) => format!("Download, {size}"),
                None => "Pick a model".into(),
            };
            card(
                &words,
                Some(primary_button(p, "fix-model", &label, |s: &mut Studio| {
                    let engine = s.engine_id();
                    let id = s.cfg.model_for(&engine);
                    let known = library::list(&engine)
                        .iter()
                        .any(|m| m.id == id && !m.ready());
                    if known {
                        s.choose(&engine, &id);
                    } else {
                        s.go(Tab::Engine);
                    }
                })),
            )
        }
    }
}

/// A file going through.
fn file_card(s: &Studio, p: Ink) -> El {
    let Some(f) = &s.status.file else {
        return el().key("file-work");
    };
    let stage = match f.stage {
        FileStage::Converting => "Converting",
        FileStage::Transcribing => "Transcribing",
        FileStage::Rewriting => "Rewriting",
    };
    let place = if f.total > 1 {
        format!(", {} of {}", f.index, f.total)
    } else {
        String::new()
    };
    let done = s
        .status
        .file_percent
        .filter(|_| f.stage != FileStage::Rewriting);
    card(p, "file-work")
        .padding(14.0)
        .gap(10.0)
        .child(
            row()
                .key("file-row")
                .gap(space::S3)
                .center_y()
                .child(glyph(&icons::FILE, 20.0, p.tint))
                .child(
                    col()
                        .key("file-words")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            text(f.name.clone())
                                .key("file-name")
                                .font(type_::TITLE)
                                .color(p.t.text)
                                .truncate(),
                        )
                        .child(
                            text(match done {
                                Some(done) => format!("{stage}{place}, {done}%"),
                                None => format!("{stage}{place}"),
                            })
                            .key("file-stage")
                            .font(type_::LABEL)
                            .color(p.t.text_secondary),
                        ),
                )
                .child(button(p, "cancel-file", "Cancel", |s: &mut Studio| {
                    s.send(Cmd::CancelFiles)
                })),
        )
        .children(done.map(|done| progress(p, &f.name, done as f32 / 100.0)))
}

/// The last take: its words, its versions, and what can be done with it.
fn last_take(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let entry = s.latest();
    let working = entry.is_some_and(|e| s.rewriting(e));
    let file = entry.and_then(|e| e.source_file());
    let title = match (&file, &s.status.noted) {
        (Some(name), _) => format!("From {name}"),
        _ if s.status.scratched => "Last take, scratched".into(),
        (None, Some(file)) => format!("Last take, added to {file}"),
        _ => "Last take".to_string(),
    };
    let header = row()
        .key("last-head")
        .min_h(28.0)
        .gap(space::S2)
        .center_y()
        .child(
            text(title)
                .key("last-title")
                .font(type_::SECTION)
                .color(t.text_secondary)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children(entry.is_some_and(|e| e.raw.is_some()).then(|| {
            segmented(
                p,
                "version",
                &[("raw", "Raw"), ("clean", "Clean")],
                if s.show_raw { "raw" } else { "clean" },
                |s, v| s.show_raw = v == "raw",
            )
        }));
    let mut actions = row()
        .key("last-actions")
        .gap(space::S2)
        .center_y()
        .child(primary_button(p, "copy-last", "Copy", |s: &mut Studio| {
            s.copy_latest()
        }));
    if entry.is_some() {
        actions = actions.child(
            row()
                .key("rewrite-as")
                .role("combobox")
                .label("Rewrite as")
                .focusable(true)
                .disabled(working)
                .h(28.0)
                .px(space::S3)
                .gap(6.0)
                .center_y()
                .radius(radius::MD)
                .fill(t.control_track)
                .border(p.hair, t.card_border)
                .hover(t.hover)
                .press(t.press)
                .on_press_tx(|s: &mut Studio, tx: &mut Tx| {
                    if let Some(entry) = s.latest().cloned() {
                        super::rewrite::open_menu(s, tx, entry, "rewrite-as".into());
                    }
                })
                .child(
                    text(if working {
                        "Rewriting…"
                    } else {
                        "Rewrite as"
                    })
                    .font(type_::LABEL)
                    .color(t.text),
                )
                .child(glyph(&icons::DOWN, 13.0, t.text_secondary)),
        );
    }
    let words = s.last_shown().unwrap_or_default();
    // A long file is read in its own file, or in the history.
    let long = words.chars().count() > LONG_TAKE;
    let body = text(words)
        .key("last-text")
        .font(TextStyle::new(16.0, 420.0).lh(24.0))
        .color(t.text)
        .wrap()
        .selectable(true);
    card(p, "last")
        .px(18.0)
        .pt(12.0)
        .pb(16.0)
        .gap(12.0)
        .child(header)
        .child(if long { body.max_lines(12) } else { body })
        .children(
            entry
                .filter(|_| !working)
                .and_then(|e| super::rewrite::under(s, p, e)),
        )
        .child(actions)
        .children(file.and(entry).map(|e| save_row(s, p, e)))
}

/// Characters. A take longer than this shows its first lines only.
const LONG_TAKE: usize = 1600;

/// The ways to save a file's words: id, name, and what each is for.
const SAVE_AS: [(&str, &str, &str); 4] = [
    ("txt", "Text", "The words as they show"),
    ("md", "Markdown", "Paragraphs with their times"),
    ("srt", "SRT", "Subtitles, for most players"),
    ("vtt", "VTT", "Subtitles, for the web"),
];

/// A transcribed file: what to save its words as, and where.
fn save_row(s: &Studio, p: Ink, entry: &history::Entry) -> El {
    let t = p.t;
    let path = entry.audio.clone().map(std::path::PathBuf::from);
    let timed = path.is_some() && s.status.timed == path;
    let says = SAVE_AS
        .iter()
        .find(|(id, ..)| *id == s.save_as)
        .map_or("", |(_, _, says)| says);
    // An online engine gave the words without their times.
    let says = if timed || s.save_as == "txt" {
        says.to_string()
    } else {
        format!("{says}. Transcribes the file again")
    };
    let busy = s.status.file.is_some();
    let options = SAVE_AS.map(|(id, name, _)| (id, name));
    let buttons = row().key("save-buttons").gap(space::S2).center_y();
    let buttons = if busy {
        buttons.child(quiet_button(p, "save-busy", "Save beside it"))
    } else {
        buttons
            .child(button(p, "save-beside", "Save beside it", |s| s.save(None)))
            .child(button_tx(
                p,
                "save-as",
                "Save as…",
                |s: &mut Studio, tx: &mut Tx| {
                    let name = s.latest().and_then(|e| e.source_file()).unwrap_or_default();
                    let stem = std::path::Path::new(&name)
                        .file_stem()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let options = rune::FileDialogOptions {
                        title: "Save the transcript".into(),
                        file_name: Some(format!("{stem}.{}", s.save_as)),
                        ..Default::default()
                    };
                    tx.save_file(options, |s: &mut Studio, picked, _| match picked {
                        Ok(Some(to)) => s.save(Some(to)),
                        Ok(None) => {}
                        Err(e) => s.note = e.to_string(),
                    });
                },
            ))
    };
    col()
        .key("file-save")
        .w_full()
        .pt(12.0)
        .gap(10.0)
        .border_sides([p.hair, 0.0, 0.0, 0.0], t.separator)
        .child(
            row()
                .key("save-row")
                .w_full()
                .flex_wrap()
                .gaps(space::S3, space::S2)
                .center_y()
                .child(segmented(p, "file-as", &options, s.save_as, |s, v| {
                    if let Some((id, ..)) = SAVE_AS.iter().find(|(id, ..)| *id == v) {
                        s.save_as = id;
                    }
                }))
                .child(buttons),
        )
        .child(match &s.status.saved {
            Some(saved) => saved_line(p, saved),
            None => text(says)
                .key("file-as-says")
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap(),
        })
}

/// "Saved as talk.srt", and the way to it.
fn saved_line(p: Ink, saved: &std::path::Path) -> El {
    let path = saved.to_path_buf();
    row()
        .key("file-saved")
        .gap(7.0)
        .center_y()
        .child(glyph(&icons::CHECK, 14.0, green(p)))
        .child(
            text(format!("Saved as {}", wrat_core::media::file_name(saved)))
                .key("saved-as")
                .font(type_::LABEL)
                .color(p.t.text)
                .single_line()
                .truncate()
                .shrink(),
        )
        .child(small_button(p, "show-saved", "Show in Finder", move |_| {
            super::meetings_page::reveal(&path)
        }))
}

impl Studio {
    /// Save the last file's words, beside it or there.
    fn save(&mut self, to: Option<std::path::PathBuf>) {
        let Some((path, text)) = self
            .latest()
            .and_then(|e| Some((e.audio.clone()?.into(), self.entry_text(e).to_string())))
        else {
            return;
        };
        let Some(format) = Format::from_ext(self.save_as) else {
            return;
        };
        self.send(Cmd::SaveFile(Save {
            path,
            text,
            format,
            to,
        }));
    }
}

/// What has been dictated so far, from the history on this Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DictationStats {
    pub words: usize,
    pub takes: usize,
    /// Seconds saved over typing the same words: 40 words a minute typed
    /// against 140 spoken.
    pub saved_secs: u64,
}

pub(super) fn dictation_stats(s: &Studio) -> DictationStats {
    let words: usize = s
        .index
        .newest()
        .map(|e| e.text.split_whitespace().count())
        .sum();
    DictationStats {
        words,
        takes: s.index.len(),
        // Typed: 1.5 s a word. Spoken: 0.43 s. The difference is 15/14.
        saved_secs: ((words as u64) * 15) / 14,
    }
}

pub(super) fn format_saved(secs: u64) -> String {
    match secs {
        s if s < 90 => "a minute".into(),
        s if s < 3600 => format!("{} minutes", s / 60),
        s if s < 5400 => "an hour".into(),
        s => format!("{:.0} hours", s as f64 / 3600.0),
    }
}

/// "1,204 words in 87 takes, about 21 minutes less than typing".
fn stats_line(s: &Studio, p: Ink) -> Option<El> {
    let st = dictation_stats(s);
    if st.takes == 0 {
        return None;
    }
    let takes = if st.takes == 1 { "take" } else { "takes" };
    let mut words = format!(
        "{} words in {} {takes}",
        thousands(st.words),
        thousands(st.takes)
    );
    if st.saved_secs >= 60 {
        words.push_str(&format!(
            ", about {} less than typing",
            format_saved(st.saved_secs)
        ));
    }
    Some(
        text(words)
            .key("stats")
            .font(TextStyle::new(12.0, 400.0))
            .color(p.t.text_secondary)
            .px(space::S1)
            .truncate(),
    )
}

/// The dark panel the preview graph sits in, always dark like the capsule:
/// the graphs are light on dark. The graph narrows with the window, and the
/// session draws it at the width it gets.
pub(super) fn preview_panel(s: &Studio, p: Ink, key: &str) -> El {
    col()
        .key(key)
        .w_full()
        .radius(16.0)
        .fill(rune::oklch(0.16, 0.012, 285.0))
        .border(p.hair, Color::WHITE.alpha(0.08))
        .px(space::S3)
        .items_center()
        .child(
            el().key("preview-graph")
                .w_full()
                .max_w(PREVIEW.0)
                .h(PREVIEW.1)
                .pixels_fit(&s.preview, rune::SurfaceFit::Fill)
                .on_layout(|s: &mut Studio, r: [f32; 4]| s.preview_laid_out(r[2])),
        )
}
