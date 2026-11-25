//! Post-processing: the AI rewrite, how it writes, and the word lists.

use super::controls::*;
use super::*;
use wrat_core::config::CleanMode;

pub(super) fn cleanup(s: &Studio, p: Ink) -> El {
    let c = &s.cfg.polish;
    let on = !c.backend.is_empty();
    let style = if c.style.is_empty() {
        "clean".to_string()
    } else {
        c.style.clone()
    };
    // Names and lines written for people; the prompt text is for the model.
    let style_says = polish::style_label(&style).map_or("", |l| l.blurb);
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
        let options: Vec<(&'static str, &'static str)> = ids
            .iter()
            .map(|id| (*id, polish::backend(id).map_or("Off", |b| b.name)))
            .collect();
        row()
            .key(key)
            .gap(space::S3)
            .child(
                text(title.to_string())
                    .key("group-title")
                    .font(TextStyle::new(12.0, 500.0).lh(26.0))
                    .color(p.t.text_secondary)
                    .w(78.0),
            )
            .child(
                el().key("group-chips")
                    .grow(1.0)
                    .min_w(0.0)
                    .child(chips(p, "run-on", &options, &c.backend, false, pick)),
            )
    };
    // Which takes it cleans: every one, those you press the clean key
    // during, or none. With no backend there is nothing to clean with.
    let clean_key = s
        .cfg
        .take_keys
        .clean
        .as_deref()
        .and_then(Combo::parse)
        .map(|c| crate::capsule::pretty(&c));
    let clean_about = match (on, c.clean) {
        (false, _) => "no backend chosen below".to_string(),
        (_, CleanMode::Always) => "every take is rewritten".to_string(),
        (_, CleanMode::Key) => match &clean_key {
            Some(k) => format!("only takes you press {k} during"),
            None => "set the clean key under Shortcuts".to_string(),
        },
        (_, CleanMode::Off) => "takes are pasted as said".to_string(),
    };
    let mut rewrite = vec![
        setting(
            p,
            "clean-mode",
            "Clean takes",
            &clean_about,
            segmented(
                p,
                "clean",
                &[("always", "Always"), ("key", "On a key"), ("off", "Off")],
                c.clean.id(),
                |s, v| {
                    s.cfg.polish.clean = CleanMode::from_id(v);
                    s.changed();
                    // The clean key is listened for only on a key.
                    s.arm_take_keys();
                },
            ),
            None,
        ),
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
                    .child(chips(p, "run-on", &[("", "Off")], &c.backend, false, pick)),
            )
            .child(group("on-mac", "On this Mac", &["ollama", "mlx", "custom"]))
            .child(group(
                "free-tier",
                "Free tier",
                &["groq", "gemini", "openrouter", "nvidia", "mistral"],
            ))
            .child(group("paid", "Paid", &["openai", "xai", "fireworks"])),
    ];
    if on {
        if c.backend == "custom" {
            rewrite.push(field_row(
                p,
                "url-row",
                "Server",
                &s.base_url,
                "http://localhost:1234/v1",
                false,
                |s: &mut Studio| &mut s.base_url,
                |s: &mut Studio| {
                    s.cfg.polish.base_url = s.base_url.text.trim().to_string();
                    s.changed();
                    s.refresh_polish_models();
                },
            ));
        }
        if let Some(b) = polish::backend(&c.backend).filter(|b| !b.key_url.is_empty()) {
            rewrite.push(api_key_row(s, p, b));
        }
        let shown = if s.polish_loading && s.polish_models.is_empty() {
            "Looking…".to_string()
        } else {
            model.clone()
        };
        rewrite.push(setting(
            p,
            "polish-model",
            "Model",
            "",
            picker(
                p,
                "polish-model-pick",
                &shown,
                |s: &mut Studio, tx: &mut Tx| {
                    let current = polish::model_for(&s.cfg, &s.cfg.polish.backend);
                    let free_only = s.free_only && s.cfg.polish.backend == "openrouter";
                    let mut options: Vec<(String, String)> = s
                        .polish_models
                        .iter()
                        .filter(|m| !free_only || polish::is_free_model(m))
                        .map(|m| (m.clone(), m.clone()))
                        .collect();
                    // Whatever is set stays choosable even when the list can't be read.
                    if !options.iter().any(|(id, _)| *id == current) {
                        options.insert(0, (current.clone(), current.clone()));
                    }
                    tx.popup_menu(
                        PopupMenu::picker(options, &current),
                        "polish-model-pick",
                        |s: &mut Studio, picked, _| {
                            if let Some(id) = picked {
                                let backend = s.cfg.polish.backend.clone();
                                s.cfg.polish.models.insert(backend, id.to_string());
                                s.trial = None;
                                s.changed();
                            }
                        },
                    );
                },
            ),
            None,
        ));
        if c.backend == "openrouter" {
            rewrite.push(setting(
                p,
                "free-only",
                "Free models only",
                "",
                toggle(p, s.free_only),
                Some(|s: &mut Studio| s.free_only = !s.free_only),
            ));
        }
        // Said only once the backend has been asked and had nothing: not
        // while it is being asked, and not before there is anywhere to ask.
        let nowhere = c.backend == "custom" && c.base_url.trim().is_empty();
        if s.polish_asked
            && !s.polish_loading
            && s.polish_models.is_empty()
            && !needs_key
            && !nowhere
        {
            rewrite.push(hint_row(p, "no-models", match c.backend.as_str() {
                "ollama" => "No models found. Start Ollama and pull one: ollama pull gemma3:4b",
                "mlx" => "No chat models in the Hugging Face cache yet. Install with: uv tool install mlx-lm",
                "custom" => "No models listed at that address.",
                _ => "Could not list models.",
            }));
        }
    }

    // How it writes: editable with the rewrite off, so it is ready when it
    // goes on, but plainly not in use until then.
    let mut voice: Vec<El> = Vec::new();
    let styles: Vec<(&'static str, &'static str)> = polish::STYLE_LABELS
        .iter()
        .map(|l| (l.id, l.name))
        .collect();
    voice.push(
        col()
            .key("style")
            .px(space::S3)
            .py(10.0)
            .gap(8.0)
            .child(text("Style").font(type_::BODY).color(p.t.text))
            .child(chips(
                p,
                "style",
                &styles,
                &style,
                !on,
                |s: &mut Studio, id| {
                    s.cfg.polish.style = id.to_string();
                    s.trial = None;
                    s.changed();
                },
            ))
            .child(
                text(style_says.to_string())
                    .key("style-says")
                    .font(TextStyle::new(12.0, 400.0).lh(18.0))
                    .color(p.t.text_secondary)
                    .wrap(),
            ),
    );
    let translate = if c.translate.is_empty() {
        "Off".to_string()
    } else {
        c.translate.clone()
    };
    voice.push(setting(
        p,
        "translate",
        "Translate to",
        "",
        picker(
            p,
            "translate-pick",
            &translate,
            |s: &mut Studio, tx: &mut Tx| {
                // Not an empty id for "Off": Rune won't open a menu with one.
                let mut options = vec![(TRANSLATE_OFF.to_string(), "Off".to_string())];
                options.extend(
                    polish::TRANSLATE
                        .iter()
                        .map(|l| (l.to_string(), l.to_string())),
                );
                let current = if s.cfg.polish.translate.is_empty() {
                    TRANSLATE_OFF.to_string()
                } else {
                    s.cfg.polish.translate.clone()
                };
                tx.popup_menu(
                    PopupMenu::picker(options, &current),
                    "translate-pick",
                    |s: &mut Studio, picked, _| {
                        if let Some(id) = picked {
                            s.cfg.polish.translate = if id == TRANSLATE_OFF {
                                String::new()
                            } else {
                                id.to_string()
                            };
                            s.trial = None;
                            s.changed();
                        }
                    },
                );
            },
        ),
        None,
    ));
    let dirty = s.instructions.text.trim() != c.instructions.trim();
    // A text input is a text element: in a row it is only as wide as what
    // it holds (a few points when empty), so it must be told to fill.
    let field = text_input(&s.instructions, type_::BODY)
        .key("instructions")
        .label("Instructions")
        .w_full()
        .placeholder(
            "British spelling. Keep it short.",
            p.t.text_secondary.alpha(0.6),
        )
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
                    .label("Instructions")
                    .role("group")
                    .w_full()
                    .px(10.0)
                    .py(8.0)
                    .radius(radius::MD)
                    .fill(p.t.bg)
                    .border(
                        p.hair,
                        if s.instructions.focused {
                            p.accent
                        } else {
                            p.t.card_border
                        },
                    )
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
                    .child(if dirty {
                        primary_button(p, "save-instructions", "Save", save)
                    } else {
                        state_label(p, "save-instructions", "Saved")
                    })
                    .children(on.then(|| {
                        button(
                            p,
                            "try",
                            if s.trial_running {
                                "Trying…"
                            } else {
                                "Try it"
                            },
                            |s: &mut Studio| s.try_polish(),
                        )
                    })),
            ),
    );
    if let Some(result) = &s.trial {
        let labelled = |key: &str, label: &str, words: El| {
            col()
                .key(key)
                .gap(3.0)
                .child(
                    text(label.to_string())
                        .key("tag")
                        .font(type_::SECTION)
                        .color(p.t.text_secondary),
                )
                .child(words)
        };
        voice.push(match result {
            Ok(out) => col()
                .key("trial")
                .px(space::S3)
                .py(10.0)
                .gap(10.0)
                .child(labelled(
                    "before",
                    "Before",
                    text(TRIAL.to_string())
                        .font(TextStyle::new(12.5, 400.0).lh(18.0))
                        .color(p.t.text_secondary)
                        .wrap(),
                ))
                .child(labelled(
                    "after",
                    "After",
                    text(out.clone())
                        .font(TextStyle::new(13.0, 500.0).lh(19.0))
                        .color(p.t.text)
                        .wrap()
                        .selectable(true),
                )),
            Err(why) => hint_row(p, "trial", why),
        });
    }

    voice.push(apps_block(s, p));

    let words = vec![
        setting(
            p,
            "fillers",
            "Remove um and uh",
            "instantly, with or without the rewrite",
            toggle(p, c.fillers),
            Some(|s: &mut Studio| {
                s.cfg.polish.fillers = !s.cfg.polish.fillers;
                s.changed();
            }),
        ),
        dictionary_block(s, p),
    ];

    col()
        .key("cleanup")
        .gap(16.0)
        .child(heading(p, "Post-processing", ""))
        .child(section(p, "rewrite", "Rewrite with AI", rewrite))
        .child(section_tagged(
            p,
            "voice",
            "How it writes",
            (!on).then_some("Off"),
            voice,
        ))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(p, "words", "Words", words))
        .child(replacements(s, p))
}

/// A hosted backend's key: a field while there is none (or a new one is
/// going in), otherwise where it comes from; and the provider's key page.
pub(super) fn api_key_row(s: &Studio, p: Ink, b: &'static polish::Backend) -> El {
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
                    .child(
                        text(about.to_string())
                            .key("about")
                            .font(TextStyle::new(11.5, 400.0))
                            .color(p.t.text_secondary),
                    ),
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
    field_row(
        p,
        "polish-key-row",
        "API key",
        &s.api_key,
        &format!("{} API key", b.name),
        true,
        |s: &mut Studio| &mut s.api_key,
        save,
    )
    .child(get)
}

/// What "Try it" cleans up.
pub(super) const TRIAL: &str = "um so the the meeting is on tuesday at two actually no at three and we need to uh bring first the slides second the budget and third the contract";

/// The translate menu's id for "Off".
pub(super) const TRANSLATE_OFF: &str = "wrat:off";
