//! Speech: the engine and model, the language, and where sound comes from
//! and the words go.

use super::*;
use super::controls::*;

/// One line per model for the picker: its name, what it is, and whether it is
/// here yet.
pub(super) fn model_line(m: &engine::ModelInfo) -> String {
    let state = match &m.status {
        engine::ModelStatus::NeedsDownload { .. } => "  ·  download",
        engine::ModelStatus::AutoDownload => "  ·  downloads on first use",
        _ => "",
    };
    if m.detail.is_empty() { format!("{}{state}", m.label) } else { format!("{}  ·  {}{state}", m.label, m.detail) }
}

pub(super) fn speech(s: &Studio, p: Ink) -> El {
    let id = s.engine_id();
    let cloud = engine::is_cloud(&id);
    let ready = engine::check(&id, s.cfg.api_key_for(&id).as_deref());
    let model = model_label(s);
    // None chosen (or one this version doesn't know): say it was picked.
    let chosen = engine::ENGINES.contains(&s.cfg.engine.as_str());
    let about = match (cloud, chosen) {
        (true, true) => "cloud",
        (false, true) => "on this device",
        (true, false) => "cloud, picked for you",
        (false, false) => "on this device, picked for you",
    };
    let mut engine_rows = vec![
        setting(p, "engine", "Engine", about, picker(p, "engine-pick", engine::label(&id), |s: &mut Studio, tx: &mut Tx| {
            let options: Vec<(String, String)> = engine::ENGINES
                .iter()
                .map(|id| (id.to_string(), format!("{}  ·  {}", engine::label(id), if engine::is_cloud(id) { "cloud" } else { "on device" })))
                .collect();
            tx.popup_menu(PopupMenu::picker(options, &s.engine_id()), "engine-pick", |s: &mut Studio, picked, _| {
                if let Some(id) = picked {
                    s.cfg.engine = id.to_string();
                    s.models = engine::models(&s.engine_id());
                    s.api_key = TextEdit::new("");
                    s.note.clear();
                    s.changed();
                }
            });
        }), None),
        setting(p, "model", "Model", "", picker(p, "model-pick", &model, |s: &mut Studio, tx: &mut Tx| {
            let id = s.engine_id();
            s.models = engine::models(&id);
            let options: Vec<(String, String)> = s.models.iter().map(|m| (m.id.clone(), model_line(m))).collect();
            let current = s.cfg.model_for(&id);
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
                    row()
                        .key("track")
                        .w_full()
                        .h(4.0)
                        .radius(2.0)
                        .fill(p.t.control_track)
                        .child(el().key("fill").h(4.0).min_w(4.0).grow(done.max(0.001)).radius(2.0).fill(p.accent))
                        .child(el().key("rest").h(4.0).grow((1.0 - done).max(0.0))),
                ),
        );
    } else if s.warm.is_some() {
        engine_rows.push(hint_row(p, "warm", "Getting the model ready. The first time takes a few minutes."));
    }
    if let Err(m) = &ready {
        if cloud {
            engine_rows.push(engine_missing(p, "why", m, "Get a key", None));
            engine_rows.push(field_row(p, "key-row", "API key", &s.api_key, &format!("{} API key", engine::label(&id)), true, |s: &mut Studio| &mut s.api_key, |s: &mut Studio| {
                let key = s.api_key.text.trim().to_string();
                if key.is_empty() {
                    return;
                }
                let engine = s.engine_id();
                s.cfg.api_keys.insert(engine, key);
                s.api_key = TextEdit::new("");
                s.note = "Key saved".into();
                s.changed();
            }));
        } else if s.download.is_none() && s.warm.is_none() {
            engine_rows.push(engine_missing(p, "why", m, "Open website", None));
        }
    }
    engine_rows.push(setting(p, "language", "Language", "", picker(p, "lang-pick", language_name(s.cfg.language_label()), |s: &mut Studio, tx: &mut Tx| {
        let options: Vec<(String, String)> = wrat_core::config::LANGS.iter().map(|l| (l.to_string(), language_name(l).to_string())).collect();
        let current = s.cfg.language_label().to_string();
        tx.popup_menu(PopupMenu::picker(options, &current), "lang-pick", |s: &mut Studio, picked, _| {
            if let Some(id) = picked {
                s.cfg.language = (id != "auto").then(|| id.to_string());
                s.changed();
            }
        });
    }), None));

    let mut audio = vec![setting(p, "source", "Source", "", segmented(p, "source", &[("mic", "Microphone"), ("desktop", "System audio"), ("both", "Both")], s.cfg.source(), |s, v| {
        s.cfg.source = v.to_string();
        s.changed();
    }), None)];
    // System audio alone uses no microphone: the row stays, says so, and
    // can't be opened, rather than vanishing.
    let shown = s.cfg.device.as_deref().unwrap_or("System default");
    if s.cfg.source() == "desktop" {
        audio.push(setting(p, "mic", "Microphone", "Not used while Source is System audio", picker_off(p, "mic-pick", shown), None));
    } else {
        audio.push(setting(p, "mic", "Microphone", "", picker(p, "mic-pick", shown, |s: &mut Studio, tx: &mut Tx| {
            // Asked every time the menu opens: a microphone plugged in a
            // moment ago is in it.
            s.devices = audio::list_devices().unwrap_or_default();
            let options = mic_options(&s.devices);
            let current = s.cfg.device.clone().unwrap_or_else(|| SYSTEM_DEFAULT.to_string());
            tx.popup_menu(PopupMenu::picker(options, &current), "mic-pick", |s: &mut Studio, picked, _| {
                if let Some(id) = picked {
                    s.cfg.device = (id != SYSTEM_DEFAULT).then(|| id.to_string());
                    s.changed();
                }
            });
        }), None));
    }
    audio.push(setting(p, "paste", "Paste into the active app", &paste_state(), toggle(p, s.cfg.auto_paste), Some(|s: &mut Studio| {
        s.cfg.auto_paste = !s.cfg.auto_paste;
        s.changed();
        #[cfg(target_os = "macos")]
        if s.cfg.auto_paste && !access::ask_accessibility() {
            s.refresh_access();
            s.tab = Tab::Access;
        }
    })));

    col()
        .key("speech")
        .gap(16.0)
        .child(heading(p, "Speech", ""))
        .child(section(p, "engine", "Recognition", engine_rows))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(p, "input", "Input and output", audio))
}

/// The microphone menu's id for "whatever macOS uses": a menu item can't
/// have an empty id (Rune refuses to open a menu that has one, which is why
/// this menu once never opened at all).
pub(super) const SYSTEM_DEFAULT: &str = "wrat:system-default";

/// "System default" first, then each microphone once, by its name.
pub(super) fn mic_options(devices: &[String]) -> Vec<(String, String)> {
    let mut options = vec![(SYSTEM_DEFAULT.to_string(), "System default".to_string())];
    for d in devices {
        if !d.is_empty() && !options.iter().any(|(id, _)| id == d) {
            options.push((d.clone(), d.clone()));
        }
    }
    options
}

/// A language code as people say it.
pub(super) fn language_name(code: &str) -> &str {
    match code {
        "auto" => "Automatic",
        "en" => "English",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        "nl" => "Dutch",
        "ja" => "Japanese",
        "zh" => "Chinese",
        other => other,
    }
}

pub(super) fn paste_state() -> String {
    #[cfg(target_os = "macos")]
    {
        if wrat_core::paste::can_post_keys() { String::new() } else { "needs Accessibility permission".to_string() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        String::new()
    }
}
