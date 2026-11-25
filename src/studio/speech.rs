//! Speech: the engine and model, the language, and where sound comes from
//! and the words go.

use super::controls::*;
use super::models::*;
use super::*;

/// One line per model for the picker: its name, what it is, and whether it is
/// here yet.
pub(super) fn model_line(m: &engine::ModelInfo) -> String {
    let state = match &m.status {
        engine::ModelStatus::NeedsDownload { .. } => "  ·  download",
        engine::ModelStatus::AutoDownload => "  ·  downloads on first use",
        _ => "",
    };
    if m.detail.is_empty() {
        format!("{}{state}", m.label)
    } else {
        format!("{}  ·  {}{state}", m.label, m.detail)
    }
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
        (false, true) if id == "whispercpp" && engine::WHISPER_LINKED => "on this device, built in",
        (false, true) => "on this device",
        (true, false) => "cloud, picked for you",
        (false, false) => "on this device, picked for you",
    };
    let mut engine_rows = vec![setting(
        p,
        "engine",
        "Engine",
        about,
        picker(
            p,
            "engine-pick",
            engine::label(&id),
            |s: &mut Studio, tx: &mut Tx| {
                let options: Vec<(String, String)> = engine::ENGINES
                    .iter()
                    .map(|id| {
                        (
                            id.to_string(),
                            format!(
                                "{}  ·  {}",
                                engine::label(id),
                                if engine::is_cloud(id) {
                                    "cloud"
                                } else {
                                    "on device"
                                }
                            ),
                        )
                    })
                    .collect();
                tx.popup_menu(
                    PopupMenu::picker(options, &s.engine_id()),
                    "engine-pick",
                    |s: &mut Studio, picked, _| {
                        if let Some(id) = picked {
                            s.cfg.engine = id.to_string();
                            s.models = engine::models(&s.engine_id());
                            s.api_key = TextEdit::new("");
                            s.key_editing = false;
                            s.lib.install_failed = None;
                            s.note.clear();
                            s.changed();
                        }
                    },
                );
            },
        ),
        None,
    )];
    if cloud {
        engine_rows.push(cloud_key_row(s, p, &id));
        engine_rows.push(setting(
            p,
            "model",
            "Model",
            "",
            picker(p, "model-pick", &model, |s: &mut Studio, tx: &mut Tx| {
                let id = s.engine_id();
                s.models = engine::models(&id);
                let options: Vec<(String, String)> = s
                    .models
                    .iter()
                    .map(|m| (m.id.clone(), model_line(m)))
                    .collect();
                let current = s.cfg.model_for(&id);
                tx.popup_menu(
                    PopupMenu::picker(options, &current),
                    "model-pick",
                    |s: &mut Studio, picked, tx| {
                        if let Some(id) = picked {
                            s.pick_model(id, tx);
                        }
                    },
                );
            }),
            None,
        ));
    } else if let Err(m) = &ready {
        engine_rows.push(runtime_row(s, p, &id, m));
    }
    if s.warm.is_some() {
        engine_rows.push(hint_row(
            p,
            "warm",
            "Getting the model ready. The first time takes a few minutes.",
        ));
    }
    engine_rows.push(setting(
        p,
        "language",
        "Language",
        "",
        picker(
            p,
            "lang-pick",
            language_name(s.cfg.language_label()),
            |s: &mut Studio, tx: &mut Tx| {
                let options: Vec<(String, String)> = wrat_core::config::LANGS
                    .iter()
                    .map(|l| (l.to_string(), language_name(l).to_string()))
                    .collect();
                let current = s.cfg.language_label().to_string();
                tx.popup_menu(
                    PopupMenu::picker(options, &current),
                    "lang-pick",
                    |s: &mut Studio, picked, _| {
                        if let Some(id) = picked {
                            s.cfg.language = (id != "auto").then(|| id.to_string());
                            s.changed();
                        }
                    },
                );
            },
        ),
        None,
    ));

    let mut audio = vec![setting(
        p,
        "source",
        "Source",
        "",
        segmented(
            p,
            "source",
            &[
                ("mic", "Microphone"),
                ("desktop", "System audio"),
                ("both", "Both"),
            ],
            s.cfg.source(),
            |s, v| {
                s.cfg.source = v.to_string();
                s.changed();
            },
        ),
        None,
    )];
    // System audio alone uses no microphone: the row stays, says so, and
    // can't be opened, rather than vanishing.
    let shown = s.cfg.device.as_deref().unwrap_or("System default");
    if s.cfg.source() == "desktop" {
        audio.push(setting(
            p,
            "mic",
            "Microphone",
            "Not used while Source is System audio",
            picker_off(p, "mic-pick", shown),
            None,
        ));
    } else {
        audio.push(setting(
            p,
            "mic",
            "Microphone",
            "",
            picker(p, "mic-pick", shown, |s: &mut Studio, tx: &mut Tx| {
                // Asked every time the menu opens: a microphone plugged in a
                // moment ago is in it.
                s.devices = audio::list_devices().unwrap_or_default();
                let options = mic_options(&s.devices);
                let current = s
                    .cfg
                    .device
                    .clone()
                    .unwrap_or_else(|| SYSTEM_DEFAULT.to_string());
                tx.popup_menu(
                    PopupMenu::picker(options, &current),
                    "mic-pick",
                    |s: &mut Studio, picked, _| {
                        if let Some(id) = picked {
                            s.cfg.device = (id != SYSTEM_DEFAULT).then(|| id.to_string());
                            s.changed();
                        }
                    },
                );
            }),
            None,
        ));
    }
    audio.push(setting(
        p,
        "paste",
        "Paste into the active app",
        &paste_state(),
        toggle(p, s.cfg.auto_paste),
        Some(|s: &mut Studio| {
            s.cfg.auto_paste = !s.cfg.auto_paste;
            s.changed();
            #[cfg(target_os = "macos")]
            if s.cfg.auto_paste && !access::ask_accessibility() {
                s.refresh_access();
                s.tab = Tab::Access;
            }
        }),
    ));
    audio.push(setting(
        p,
        "keep-clipboard",
        "Keep my clipboard",
        "what was copied before comes back after a paste",
        toggle(p, s.cfg.keep_clipboard),
        Some(|s: &mut Studio| {
            s.cfg.keep_clipboard = !s.cfg.keep_clipboard;
            s.changed();
        }),
    ));

    let library = (!cloud).then(|| {
        let used = wrat_core::engine::library::disk_use();
        let tag = (used > 0).then(|| format!("{} on disk", wrat_core::engine::library::size(used)));
        section_tagged(
            p,
            "library",
            "Models",
            tag.as_deref(),
            library_rows(s, p, &id),
        )
    });
    col()
        .key("speech")
        .gap(16.0)
        .child(
            row()
                .key("speech-top")
                .center_y()
                .child(
                    col()
                        .key("speech-heading")
                        .grow(1.0)
                        .child(heading(p, "Speech", "")),
                )
                .child(button(p, "setup-guide", "Setup guide", |s: &mut Studio| {
                    s.open_setup()
                })),
        )
        .child(section(p, "engine", "Recognition", engine_rows))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .children(library)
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
        if wrat_core::paste::can_post_keys() {
            String::new()
        } else {
            "needs Accessibility permission".to_string()
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        String::new()
    }
}
