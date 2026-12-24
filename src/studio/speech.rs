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

/// The language takes are in.
pub(super) fn language_picker(s: &Studio, p: Ink) -> El {
    let shown = match s.cfg.language_label() {
        "auto" => "Any language".to_string(),
        code => language_name(code).to_string(),
    };
    picker(p, "lang-pick", &shown, |s: &mut Studio, tx: &mut Tx| {
        let options: Vec<(String, String)> = wrat_core::config::LANGS
            .iter()
            .map(|l| {
                let name = match *l {
                    "auto" => "Any language",
                    code => language_name(code),
                };
                (l.to_string(), name.to_string())
            })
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
    })
}

pub(super) fn speech(s: &Studio, p: Ink) -> El {
    let id = s.engine_id();
    let cloud = engine::is_cloud(&id);
    let ready = engine::check(&id, s.cfg.api_key_for(&id).as_deref());
    let model = model_label(s);
    let used = (id.clone(), s.cfg.model_for(&id));

    // The few choices most people need, and the one in use when it is none
    // of them.
    let mut offers = s.offers();
    if !offers
        .iter()
        .any(|o| (&o.engine, &o.id) == (&used.0, &used.1))
        && s.can_hear().is_some()
    {
        offers.push(Offer {
            key: "now",
            title: if cloud {
                engine::label(&id)
            } else {
                "Your pick"
            },
            engine: used.0.clone(),
            id: used.1.clone(),
        });
    }
    let mut choices = col().key("offers").role("radiogroup").gap(8.0);
    for o in &offers {
        let on = (&o.engine, &o.id) == (&used.0, &used.1);
        let pick = (o.engine.clone(), o.id.clone());
        choices = choices.child(offer_card(s, p, o, on, move |s: &mut Studio| {
            if engine::is_cloud(&pick.0) {
                return;
            }
            s.choose(&pick.0, &pick.1);
        }));
    }
    let coming = s.lib.want.is_some().then(|| {
        let trouble = fetch_trouble(s).map(|(why, _)| why);
        row()
            .key("coming")
            .px(space::S1)
            .gap(space::S3)
            .center_y()
            .child(
                text(trouble.unwrap_or_else(|| {
                    "Wrat switches to it when it is here. Until then it uses what it has.".into()
                }))
                .key("coming-says")
                .font(TextStyle::new(12.0, 400.0).lh(17.0))
                .color(p.t.text_secondary)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
            )
            .child(button(p, "stop-fetching", "Cancel", |s: &mut Studio| {
                s.stop_fetching()
            }))
    });

    let about = match (cloud, id == "whispercpp" && engine::WHISPER_LINKED) {
        (true, _) => "Online. Recordings are sent to it",
        (_, true) => "On this Mac, built in",
        _ => "On this Mac",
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
                        let place = if engine::is_cloud(id) {
                            "online"
                        } else {
                            "on this Mac"
                        };
                        (id.to_string(), format!("{}, {place}", engine::label(id)))
                    })
                    .collect();
                tx.popup_menu(
                    PopupMenu::picker(options, &s.engine_id()),
                    "engine-pick",
                    |s: &mut Studio, picked, _| {
                        if let Some(id) = picked {
                            // Picked by hand: nothing that lands later
                            // changes it.
                            s.set_want(None);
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
    if !cloud {
        let used = wrat_core::engine::library::disk_use();
        let words = if used > 0 {
            format!("Models take {}", wrat_core::engine::library::size(used))
        } else {
            "No models downloaded".to_string()
        };
        let mut list = col().key("library").child(
            text(words)
                .key("disk-use")
                .font(type_::SECTION)
                .color(p.t.text_secondary)
                .px(space::S3)
                .pt(12.0)
                .pb(4.0),
        );
        for r in library_rows(s, p, &id) {
            list = list.child(r);
        }
        engine_rows.push(list);
    }
    let mismatch = !cloud
        && wrat_core::engine::library::list(&id)
            .iter()
            .any(|m| m.id == used.1 && m.ready() && !speaks(&id, m, s.spoken()));
    let language = section_bare(
        p,
        "language-card",
        vec![setting(
            p,
            "language",
            "Language",
            if mismatch {
                "The model in use does not know it"
            } else {
                "What you speak. A set language is a little more accurate"
            },
            language_picker(s, p),
            None,
        )],
    );

    let mut audio = vec![setting(
        p,
        "source",
        "Listens to",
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
            "Not used while only system audio is recorded",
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
        "Paste where I am typing",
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
        "What was copied before comes back after a paste",
        toggle(p, s.cfg.keep_clipboard),
        Some(|s: &mut Studio| {
            s.cfg.keep_clipboard = !s.cfg.keep_clipboard;
            s.changed();
        }),
    ));

    let (by, what) = (engine::label(&id), nice_name(&used.1));
    let says = if by == what {
        what
    } else {
        format!("{by}, {what}")
    };
    col()
        .key("speech")
        .gap(20.0)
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
        .child(
            col()
                .key("choices")
                .gap(10.0)
                .child(choices)
                .children(coming),
        )
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(language)
        .child(fold(
            s,
            p,
            "engines",
            "Every engine and model",
            &says,
            engine_rows,
        ))
        .child(section(p, "input", "Sound in, words out", audio))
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
        "auto" => "Any language",
        "en" => "English",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        "nl" => "Dutch",
        "ja" => "Japanese",
        "zh" => "Chinese",
        "pl" => "Polish",
        "tr" => "Turkish",
        "sv" => "Swedish",
        "da" => "Danish",
        "ko" => "Korean",
        "ru" => "Russian",
        other => other,
    }
}

pub(super) fn paste_state() -> String {
    #[cfg(target_os = "macos")]
    {
        if wrat_core::paste::can_post_keys() {
            String::new()
        } else {
            "Needs Accessibility, under Permissions".to_string()
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        String::new()
    }
}
