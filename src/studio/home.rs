//! Dictate: the graph and the button, what a take uses, and the last take.

use super::controls::*;
use super::models::{fetch_trouble, nice_name};
use super::*;
use wrat_core::engine::library;

/// The last take written again in another style.
#[derive(Clone, Debug)]
pub struct Rewrite {
    /// The style's id.
    pub style: &'static str,
    /// The take it was made from: another take puts it away.
    pub of: String,
    /// None while the backend writes.
    pub text: Option<Result<String, String>>,
}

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
    page = page.children(demo::file_done(s, p));
    if s.status.file.is_some() {
        page = page.child(file_card(s, p));
    }
    if let Some(problem) = &s.status.file_problem {
        page = page.child(banner(p, "file-problem", problem, amber(p)));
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
    if let Phase::Failed(why) = &s.status.phase {
        page = page.child(banner(p, "error", why, amber(p)));
    } else if let Some(notice) = &s.status.notice {
        page = page.child(banner(p, "notice", notice, p.accent));
    }
    if let Some(warning) = &s.status.warning {
        page = page.child(banner(p, "warning", warning, amber(p)));
    }
    page.child(match s.latest() {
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
        .on_press(|s: &mut Studio| s.send(Cmd::Toggle(None)))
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
                .children(combo.map(|c| keycaps(on_dark, &c, Cap::Row, recording)))
                .child(
                    text(match (recording, s.cfg.push_to_talk()) {
                        (true, _) => "to stop",
                        (_, true) => "tap, or hold to talk",
                        _ => "in any app",
                    })
                    .font(type_::LABEL)
                    .color(on_dark.t.text_secondary),
                ),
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
    row()
        .key(key)
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(space::S3)
        .center_y()
        .radius(radius::LG)
        .fill(tint.alpha(if p.dark { 0.12 } else { 0.14 }))
        .border(p.hair, tint.alpha(0.4))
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
        .children(actions)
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
    card(p, "file-work").padding(14.0).child(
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
                        text(format!("{stage}{place}"))
                            .key("file-stage")
                            .font(type_::LABEL)
                            .color(p.t.text_secondary),
                    ),
            )
            .child(button(p, "cancel-file", "Cancel", |s: &mut Studio| {
                s.send(Cmd::CancelFiles)
            })),
    )
}

/// The last take: its words, its versions, and what can be done with it.
fn last_take(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let again = s
        .rewrite
        .as_ref()
        .filter(|r| Some(r.of.as_str()) == s.latest());
    let working = again.is_some_and(|r| r.text.is_none());
    let failed = again.and_then(|r| match &r.text {
        Some(Err(why)) => Some(why.clone()),
        _ => None,
    });
    // Its versions: as it was heard, clean, and in another style.
    let name = again
        .filter(|r| matches!(r.text, Some(Ok(_))))
        .and_then(|r| polish::style_label(r.style))
        .map(|l| l.name);
    let mut versions: Vec<(&str, &str)> = Vec::new();
    if s.status.raw.is_some() {
        versions.push(("raw", "Raw"));
    }
    if s.status.raw.is_some() || name.is_some() {
        versions.push((
            "clean",
            if s.status.raw.is_some() {
                "Clean"
            } else {
                "As said"
            },
        ));
    }
    if let Some(name) = name {
        versions.push(("again", name));
    }
    let now = if s.show_rewrite && name.is_some() {
        "again"
    } else if s.show_raw && s.status.raw.is_some() {
        "raw"
    } else {
        "clean"
    };
    let header = row()
        .key("last-head")
        .min_h(28.0)
        .gap(space::S2)
        .center_y()
        .child(
            text(match &s.status.last_file {
                Some(name) => format!("From {name}"),
                None => "Last take".to_string(),
            })
            .key("last-title")
            .font(type_::SECTION)
            .color(t.text_secondary)
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
        )
        .children((!versions.is_empty()).then(|| {
            segmented(p, "version", &versions, now, |s, v| {
                s.show_raw = v == "raw";
                s.show_rewrite = v == "again";
            })
        }));
    let actions = row()
        .key("last-actions")
        .gap(space::S2)
        .center_y()
        .child(primary_button(p, "copy-last", "Copy", |s: &mut Studio| {
            s.copy_latest()
        }))
        .child(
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
                .on_press_tx(open_rewrite_menu)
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
    card(p, "last")
        .px(18.0)
        .pt(12.0)
        .pb(16.0)
        .gap(12.0)
        .child(header)
        .child(
            text(s.last_shown().unwrap_or_default())
                .key("last-text")
                .font(TextStyle::new(16.0, 420.0).lh(24.0))
                .color(t.text)
                .wrap()
                .selectable(true),
        )
        .children(failed.map(|why| {
            text(why)
                .key("rewrite-failed")
                .font(type_::LABEL)
                .color(amber(p))
                .wrap()
        }))
        .child(actions)
}

/// The styles to write the last take in; without a rewrite, the page that
/// sets one up.
fn open_rewrite_menu(s: &mut Studio, tx: &mut Tx) {
    if s.cfg.polish.backend.is_empty() {
        s.go(Tab::Cleanup);
        s.note = "Pick where the rewrite runs first".into();
        return;
    }
    let options: Vec<(String, String)> = polish::STYLE_LABELS
        .iter()
        .map(|l| (l.id.to_string(), l.name.to_string()))
        .collect();
    let current = s
        .rewrite
        .as_ref()
        .filter(|_| s.show_rewrite)
        .map_or("", |r| r.style);
    tx.popup_menu(
        PopupMenu::picker(options, current),
        "rewrite-as",
        |s: &mut Studio, picked, _| {
            if let Some(l) = picked.and_then(polish::style_label) {
                s.rewrite_last(l.id);
            }
        },
    );
}

impl Studio {
    /// The last take in the other style, once it is written.
    pub(super) fn rewritten(&self) -> Option<&str> {
        let r = self.rewrite.as_ref()?;
        match &r.text {
            Some(Ok(text)) if Some(r.of.as_str()) == self.latest() => Some(text),
            _ => None,
        }
    }

    /// Write the last take again in this style, from what was heard.
    pub(super) fn rewrite_last(&mut self, style: &'static str) {
        let (Some(me), Some(last)) = (self.me.clone(), self.latest().map(str::to_string)) else {
            return;
        };
        let heard = self.status.raw.clone().unwrap_or_else(|| last.clone());
        let mut setup = polish::Setup::from_cfg(&self.cfg, None);
        setup.style = style.to_string();
        self.rewrite = Some(Rewrite {
            style,
            of: last.clone(),
            text: None,
        });
        std::thread::spawn(move || {
            let (text, warning) = polish::run(&heard, &setup);
            me.update(move |s: &mut Studio, _| {
                // Another take, or another style, since.
                let Some(r) = s
                    .rewrite
                    .as_mut()
                    .filter(|r| r.of == last && r.style == style)
                else {
                    return;
                };
                s.show_rewrite = warning.is_none();
                r.text = Some(match warning {
                    Some(why) => Err(why),
                    None => Ok(text),
                });
            });
        });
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
