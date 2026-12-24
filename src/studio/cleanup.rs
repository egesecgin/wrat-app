//! Post-processing: the AI rewrite, how it writes, and the word lists.

use super::controls::*;
use super::*;
use wrat_core::config::CleanMode;

/// Point the rewrite at a backend, or at none.
fn run_on(s: &mut Studio, id: &str) {
    s.cfg.polish.backend = id.to_string();
    s.trial = None;
    s.note.clear();
    s.key_editing = false;
    s.api_key = TextEdit::new("");
    s.changed();
    s.refresh_polish_models();
}

const ON_MAC: &[&str] = &["ollama", "mlx", "custom"];
const FREE: &[&str] = &["groq", "gemini", "openrouter", "nvidia", "mistral"];
const PAID: &[&str] = &["openai", "xai", "fireworks"];

fn backend_name(id: &str) -> &'static str {
    polish::backend(id).map_or("Off", |b| b.name)
}

/// Every place the rewrite can run, by what it costs: shown while it is
/// off, so one click turns it on.
fn places(p: Ink) -> El {
    let group = |key: &str, title: &str, ids: &[&'static str]| {
        let options: Vec<(&'static str, &'static str)> =
            ids.iter().map(|id| (*id, backend_name(id))).collect();
        row()
            .key(key)
            .gap(space::S3)
            .child(
                text(title.to_string())
                    .key("group-title")
                    .font(TextStyle::new(12.0, 500.0).lh(26.0))
                    .color(p.t.text_secondary)
                    .w(84.0),
            )
            .child(
                // Told how wide it is: chips in a box left to grow wrap as if
                // it were narrower, or run out of it.
                chips(p, "run-on", &options, "", false, run_on)
                    .w(p.w - 84.0 - 4.0 * space::S3)
                    .shrink(),
            )
    };
    col()
        .key("backend")
        .px(space::S3)
        .py(12.0)
        .gap(10.0)
        .child(
            text("Pick where it runs to turn it on")
                .key("runs-on")
                .font(type_::BODY)
                .color(p.t.text),
        )
        .child(group("on-mac", "On this Mac", ON_MAC))
        .child(group("free-tier", "Free tier", FREE))
        .child(group("paid", "Paid", PAID))
}

/// The menu of the same places, once one is in use.
fn open_places(s: &mut Studio, tx: &mut Tx) {
    // Not an empty id for "Off": Rune won't open a menu with one.
    let mut options = vec![(TRANSLATE_OFF.to_string(), "Off".to_string())];
    for (ids, says) in [(ON_MAC, "on this Mac"), (FREE, "free tier"), (PAID, "paid")] {
        options.extend(
            ids.iter()
                .map(|id| (id.to_string(), format!("{}, {says}", backend_name(id)))),
        );
    }
    let current = s.cfg.polish.backend.clone();
    tx.popup_menu(
        PopupMenu::picker(options, &current),
        "run-on-pick",
        |s: &mut Studio, picked, _| {
            if let Some(id) = picked {
                run_on(s, if id == TRANSLATE_OFF { "" } else { id });
            }
        },
    );
}

/// On or off, where it runs, and what it needs to run there.
fn rewrite_rows(s: &Studio, p: Ink) -> Vec<El> {
    let c = &s.cfg.polish;
    if c.backend.is_empty() {
        return vec![places(p)];
    }
    let model = polish::model_for(&s.cfg, &c.backend);
    let needs_key = polish::needs_key(&c.backend) && s.cfg.api_key_for(&c.backend).is_none();
    let clean_key = s
        .cfg
        .take_keys
        .clean
        .as_deref()
        .and_then(Combo::parse)
        .map(|c| crate::capsule::pretty(&c));
    let clean_about = match (c.clean, &clean_key) {
        (CleanMode::Always, _) => "Every take is rewritten".to_string(),
        (CleanMode::Key, Some(k)) => format!("Only takes you press {k} during"),
        (CleanMode::Key, None) => "Set the key under Shortcuts, Clean this take".to_string(),
        (CleanMode::Off, _) => "Takes are pasted as said".to_string(),
    };
    let mut rows = vec![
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
        setting(
            p,
            "backend",
            "Runs on",
            match c.backend.as_str() {
                "ollama" | "mlx" => "On this Mac",
                "custom" => "At the address below",
                _ => match c.clean {
                    CleanMode::Always => "Online. The words of each take are sent to it",
                    CleanMode::Key => {
                        "Online. A take's words are sent to it once its key is pressed"
                    }
                    CleanMode::Off => "Online. No take is sent to it",
                },
            },
            picker(p, "run-on-pick", backend_name(&c.backend), open_places),
            None,
        ),
    ];
    if c.backend == "custom" {
        rows.push(field_row(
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
        rows.push(api_key_row(s, p, b));
    }
    let shown = if s.polish_loading && s.polish_models.is_empty() {
        "Looking…".to_string()
    } else {
        MLX_PICKS
            .iter()
            .find(|(id, ..)| *id == model)
            .map_or(model.clone(), |(_, name, _)| name.to_string())
    };
    rows.push(setting(
        p,
        "polish-model",
        "Model",
        if c.backend == "mlx" {
            "Downloads the first time it is used"
        } else {
            ""
        },
        picker(p, "polish-model-pick", &shown, open_models),
        None,
    ));
    if c.backend == "openrouter" {
        rows.push(setting(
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
    if s.polish_asked && !s.polish_loading && s.polish_models.is_empty() && !needs_key && !nowhere {
        let (words, command) = match c.backend.as_str() {
            "ollama" => (
                "No models found. Start Ollama and pull one",
                Some("ollama pull gemma3:4b"),
            ),
            "mlx" => (
                "No chat models on this Mac yet. MLX needs mlx-lm installed",
                Some("uv tool install mlx-lm"),
            ),
            "custom" => ("No models listed at that address", None),
            _ => ("Could not list the models", None),
        };
        rows.push(match command {
            None => hint_row(p, "no-models", words),
            Some(command) => setting(
                p,
                "no-models",
                words,
                command,
                button(p, "copy-command", "Copy", |s: &mut Studio| {
                    let command = match s.cfg.polish.backend.as_str() {
                        "mlx" => "uv tool install mlx-lm",
                        _ => "ollama pull gemma3:4b",
                    };
                    s.note = match (s.copy)(command) {
                        Ok(()) => "Copied".into(),
                        Err(why) => why,
                    };
                }),
                None,
            ),
        });
    }
    rows
}

/// The models the backend has; for MLX also the small ones it can fetch.
fn open_models(s: &mut Studio, tx: &mut Tx) {
    let backend = s.cfg.polish.backend.clone();
    let current = polish::model_for(&s.cfg, &backend);
    let free_only = s.free_only && backend == "openrouter";
    let mut options: Vec<(String, String)> = Vec::new();
    if backend == "mlx" {
        options.extend(
            MLX_PICKS
                .iter()
                .map(|(id, name, says)| (id.to_string(), format!("{name}, {says}"))),
        );
    }
    for m in &s.polish_models {
        let wanted = !free_only || polish::is_free_model(m);
        if wanted && !options.iter().any(|(id, _)| id == m) {
            options.push((m.clone(), m.clone()));
        }
    }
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
}

/// The styles, each with its line, as cards to pick one from.
fn style_cards(s: &Studio, p: Ink) -> El {
    let on = super::home::style_id(s);
    let across = if p.w >= 560.0 { 3 } else { 2 };
    let mut grid = col().key("styles").role("radiogroup").w_full().gap(8.0);
    for (i, line) in polish::STYLE_LABELS.chunks(across).enumerate() {
        let mut cells = el()
            .key(format!("line{i}"))
            .w_full()
            .equal_columns(across)
            .gap(8.0);
        for l in line {
            let (id, picked) = (l.id, l.id == on);
            cells = cells.child(
                col()
                    .key(format!("style-{id}"))
                    .role("radio")
                    .label(l.name)
                    .checked(picked)
                    .focusable(true)
                    .min_w(0.0)
                    .min_h(74.0)
                    .px(12.0)
                    .py(10.0)
                    .gap(3.0)
                    .radius(radius::LG)
                    .fill(if picked {
                        p.accent.alpha(if p.dark { 0.16 } else { 0.1 })
                    } else {
                        p.t.card
                    })
                    .border(
                        if picked { 1.5 } else { p.hair },
                        if picked { p.accent } else { p.t.card_border },
                    )
                    .hover(p.t.hover)
                    .press(p.t.press)
                    .on_press(move |s: &mut Studio| {
                        s.cfg.polish.style = id.to_string();
                        s.trial = None;
                        s.changed();
                    })
                    .child(
                        text(l.name)
                            .key("name")
                            .font(TextStyle::new(13.5, 620.0))
                            .color(p.t.text),
                    )
                    .child(
                        text(l.blurb)
                            .key("says")
                            .font(TextStyle::new(12.0, 400.0).lh(16.0))
                            .color(p.t.text_secondary)
                            .wrap(),
                    ),
            );
        }
        grid = grid.child(cells);
    }
    grid
}

/// What to add to the style, in your own words, and a try at both.
fn instructions_block(s: &Studio, p: Ink) -> El {
    let c = &s.cfg.polish;
    let on = !c.backend.is_empty();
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
    let examples = picker(
        p,
        "add-example",
        "Add an example",
        |_: &mut Studio, tx: &mut Tx| {
            let options: Vec<(String, String)> = EXAMPLES
                .iter()
                .map(|e| (e.id.to_string(), e.label.to_string()))
                .collect();
            tx.popup_menu(
                PopupMenu::picker(options, ""),
                "add-example",
                |s: &mut Studio, picked, _| {
                    if let Some(id) = picked {
                        s.add_example(id);
                    }
                },
            );
        },
    );
    col()
        .key("instructions-block")
        .px(space::S3)
        .py(12.0)
        .gap(10.0)
        .child(
            row()
                .key("instructions-head")
                .center_y()
                .child(
                    text("Instructions")
                        .font(type_::BODY)
                        .color(p.t.text)
                        .grow(1.0),
                )
                .child(examples),
        )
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
                // Two lines to start, growing to eight, then scrolling.
                .child(rune::auto_grow(field, 2, 8)),
        )
        .children((dirty || on).then(|| {
            row()
                .key("instructions-actions")
                .gap(space::S2)
                .center_y()
                .children(dirty.then(|| {
                    primary_button(p, "save-instructions", "Save", |s: &mut Studio| {
                        s.save_instructions()
                    })
                }))
                .children(on.then(|| {
                    button(
                        p,
                        "try",
                        if s.trial_running {
                            "Trying…"
                        } else {
                            "Try it on a sample"
                        },
                        |s: &mut Studio| s.try_polish(),
                    )
                }))
        }))
}

/// The sample before and after.
fn trial_block(p: Ink, result: &Result<String, String>) -> El {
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
    match result {
        Ok(out) => col()
            .key("trial")
            .px(space::S3)
            .py(12.0)
            .gap(12.0)
            .child(labelled(
                "before",
                "Said",
                text(TRIAL.to_string())
                    .font(TextStyle::new(12.5, 400.0).lh(18.0))
                    .color(p.t.text_secondary)
                    .wrap(),
            ))
            .child(labelled(
                "after",
                "Written",
                text(out.clone())
                    .font(TextStyle::new(13.5, 480.0).lh(20.0))
                    .color(p.t.text)
                    .wrap()
                    .selectable(true),
            )),
        Err(why) => hint_row(p, "trial", why),
    }
}

fn translate_row(s: &Studio, p: Ink) -> El {
    let c = &s.cfg.polish;
    let translate = if c.translate.is_empty() {
        "Off".to_string()
    } else {
        c.translate.clone()
    };
    setting(
        p,
        "translate",
        "Translate to",
        "",
        picker(
            p,
            "translate-pick",
            &translate,
            |s: &mut Studio, tx: &mut Tx| {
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
    )
}

/// "3 apps", "1 app", or what to say for none.
fn count(n: usize, one: &str, many: &str) -> String {
    match n {
        0 => "None yet".to_string(),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

pub(super) fn cleanup(s: &Studio, p: Ink) -> El {
    let c = &s.cfg.polish;
    let on = !c.backend.is_empty();
    let mut own = vec![instructions_block(s, p)];
    own.extend(s.trial.as_ref().map(|result| trial_block(p, result)));
    own.push(translate_row(s, p));

    col()
        .key("cleanup")
        .gap(20.0)
        .child(heading(p, "Post-processing", ""))
        .child(section(p, "rewrite", "Rewrite with AI", rewrite_rows(s, p)))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(
            col()
                .key("voice")
                .gap(space::S2)
                .child(
                    row()
                        .key("voice-head")
                        .gap(space::S2)
                        .px(space::S3)
                        .center_y()
                        .child(
                            text("Style")
                                .key("title")
                                .font(type_::SECTION)
                                .color(p.t.text_secondary),
                        )
                        .children((!on).then(|| {
                            pill(
                                "voice-off",
                                "Used once the rewrite is on",
                                p.t.text_secondary,
                            )
                        })),
                )
                .child(style_cards(s, p))
                .child(section_bare(p, "own-words", own)),
        )
        .child(section_bare(
            p,
            "always",
            vec![setting(
                p,
                "fillers",
                "Remove um and uh",
                "With or without the rewrite",
                toggle(p, c.fillers),
                Some(|s: &mut Studio| {
                    s.cfg.polish.fillers = !s.cfg.polish.fillers;
                    s.changed();
                }),
            )],
        ))
        .child(
            col()
                .key("lists")
                .gap(space::S2)
                .child(fold(
                    s,
                    p,
                    "dictionary",
                    "Names and terms to spell right",
                    &count(c.dictionary.len(), "word", "words"),
                    vec![dictionary_block(s, p)],
                ))
                .child(fold(
                    s,
                    p,
                    "replacements",
                    "Say this, get that",
                    &count(c.replacements.len(), "phrase", "phrases"),
                    vec![replacements_block(s, p)],
                ))
                .child(fold(
                    s,
                    p,
                    "app-styles",
                    "A style for each app",
                    &count(c.apps.len(), "app", "apps"),
                    vec![apps_block(s, p)],
                )),
        )
}

impl Studio {
    pub(super) fn save_instructions(&mut self) {
        self.cfg.polish.instructions = self.instructions.text.trim().to_string();
        self.trial = None;
        self.changed();
    }

    /// Put an example under what is already in the instructions.
    pub(super) fn add_example(&mut self, id: &str) {
        let Some(e) = EXAMPLES.iter().find(|e| e.id == id) else {
            return;
        };
        let now = self.instructions.text.trim();
        if now.contains(e.words) {
            return;
        }
        let all = if now.is_empty() {
            e.words.to_string()
        } else {
            format!("{now}\n{}", e.words)
        };
        self.instructions = TextEdit::new(all);
        self.save_instructions();
    }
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
        let about = if from_env { b.env_key } else { "Saved" };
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
    .children((p.w >= 480.0 || s.api_key.text.trim().is_empty()).then_some(get))
}

/// A line to start your own instructions from.
pub(super) struct Example {
    pub id: &'static str,
    pub label: &'static str,
    pub words: &'static str,
}

pub(super) const EXAMPLES: [Example; 4] = [
    Example {
        id: "short",
        label: "Shorter",
        words: "Cut repetition. Keep every fact and decision.",
    },
    Example {
        id: "light",
        label: "Grammar only",
        words: "Fix only grammar and punctuation. Leave my choice of words alone.",
    },
    Example {
        id: "british",
        label: "British spelling",
        words: "Use British spelling.",
    },
    Example {
        id: "prompt",
        label: "A prompt for an AI",
        words: "Write it as a prompt for an AI model: the task first, then the limits, then the form the answer takes.",
    },
];

/// Small MLX models that rewrite quickly: (Hugging Face repo, name, size and
/// what it is good for).
pub(super) const MLX_PICKS: [(&str, &str, &str); 4] = [
    (
        "mlx-community/Qwen3-0.6B-4bit",
        "Qwen3 0.6B",
        "400 MB, fastest",
    ),
    ("mlx-community/gemma-3-1b-it-4bit", "Gemma 3 1B", "700 MB"),
    (
        "mlx-community/LFM2.5-1.2B-Instruct-4bit",
        "LFM2.5 1.2B",
        "750 MB",
    ),
    (
        "mlx-community/Qwen3-1.7B-4bit",
        "Qwen3 1.7B",
        "1.1 GB, most careful",
    ),
];

/// What "Try it" cleans up.
pub(super) const TRIAL: &str = "um so the the meeting is on tuesday at two actually no at three and we need to uh bring first the slides second the budget and third the contract";

/// The menus' id for "Off".
pub(super) const TRANSLATE_OFF: &str = "wrat:off";
