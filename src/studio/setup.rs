//! First-run setup, in the main window: permissions, a speech model, a
//! shortcut, and a try. Four screens, each one skippable; the Setup guide
//! button on the Speech page brings it back.

use super::controls::*;
use super::models::*;
use super::permissions::needs_rows;
use super::shortcuts::recorder;
use super::*;
use wrat_core::engine::library;

/// The steps, in order.
pub const STEPS: [&str; 4] = ["Permissions", "Speech model", "Shortcut", "Try it"];

impl Studio {
    pub fn open_setup(&mut self) {
        self.end_capture();
        self.note.clear();
        self.refresh_access();
        if self.cfg.hotkey.is_none() {
            self.cfg.hotkey = Some("ctrl+x".into());
            self.changed();
            self.listen();
        }
        self.setup = Some(0);
        self.set_adjusting(true);
        self.sync_preview();
    }

    /// Done, or skipped: it does not come back by itself.
    pub fn close_setup(&mut self) {
        self.end_capture();
        self.setup = None;
        self.set_adjusting(false);
        self.note.clear();
        self.tab = Tab::Home;
        if !self.cfg.setup_done {
            self.cfg.setup_done = true;
            self.changed();
        }
        self.sync_preview();
    }

    pub fn setup_step(&mut self, to: usize) {
        // Leaving the model step: make the chosen engine and model active so
        // the try-out and every take after it run what was picked here.
        if self.setup == Some(1) && to == 2 {
            let e = self.setup_engine();
            if engine::is_cloud(&e) {
                self.cfg.engine = e;
                self.models = engine::models(&self.engine_id());
                self.changed();
            } else {
                let models = library::list(&e);
                let chosen = self.cfg.model_for(&e);
                let pick = if models.iter().any(|m| m.ready() && m.id == chosen) {
                    Some(chosen)
                } else {
                    models.iter().find(|m| m.ready()).map(|m| m.id.clone())
                };
                if let Some(id) = pick {
                    self.use_model(&e, &id);
                }
            }
        }
        if to == 2 && self.cfg.hotkey.is_none() {
            self.cfg.hotkey = Some("ctrl+x".into());
            self.changed();
            self.listen();
        }
        self.end_capture();
        self.note.clear();
        self.refresh_access();
        self.setup = Some(to.min(STEPS.len() - 1));
    }

    /// Default local engine for this machine: MLX Whisper on Apple Silicon,
    /// otherwise whisper.cpp when built in.
    pub fn default_local_engine(&self) -> String {
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            "mlx".into()
        } else if engine::WHISPER_LINKED {
            "whispercpp".into()
        } else {
            self.engine_id()
        }
    }

    /// The engine the setup offers models for: the one chosen, else MLX on
    /// Apple Silicon (or whisper.cpp on Intel).
    pub fn setup_engine(&self) -> String {
        if engine::ENGINES.contains(&self.cfg.engine.as_str()) {
            self.cfg.engine.clone()
        } else {
            self.default_local_engine()
        }
    }
}

/// Switch the setup wizard's active engine and reset transient form state.
fn pick_setup_engine(s: &mut Studio, next: &str) {
    s.cfg.engine = next.into();
    s.models = engine::models(&s.engine_id());
    s.api_key = TextEdit::new("");
    s.key_editing = false;
    s.lib.install_failed = None;
    s.note.clear();
    s.changed();
}

/// The machine, as the recommendation is made for it: "Apple Silicon, 24 GB".
fn machine() -> String {
    let a = engine::assess_machine();
    a.summary
        .split(':')
        .next()
        .unwrap_or("")
        .trim_start_matches("this machine (")
        .trim_end_matches(')')
        .to_string()
}

pub(super) fn setup_view(s: &Studio, p: Ink, step: usize) -> El {
    let t = p.t;
    let (title, aside, body, can_go): (&str, String, Vec<El>, bool) = match step {
        0 => (
            "Allow the microphone",
            "Wrat hears you through the microphone. Accessibility lets it paste where you were typing.".into(),
            vec![section(p, "needs", "Permissions", needs_rows(s, p))],
            true,
        ),
        1 => {
            let e = s.setup_engine();
            let is_cloud = engine::is_cloud(&e);
            let local_label = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
                "Local (MLX)"
            } else {
                "Local"
            };
            let mode_row = setting(
                p,
                "setup-mode",
                "Run speech",
                if is_cloud {
                    "fast hosted API with your own key"
                } else {
                    "on this Mac, fast and private"
                },
                segmented(
                    p,
                    "setup-mode-seg",
                    &[("local", local_label), ("cloud", "Cloud")],
                    if is_cloud { "cloud" } else { "local" },
                    |s: &mut Studio, v| {
                        let next = if v == "cloud" {
                            if engine::is_cloud(&s.cfg.engine) {
                                s.cfg.engine.clone()
                            } else {
                                "groq".into()
                            }
                        } else {
                            s.default_local_engine()
                        };
                        s.cfg.engine = next;
                        s.models = engine::models(&s.engine_id());
                        s.api_key = TextEdit::new("");
                        s.key_editing = false;
                        s.lib.install_failed = None;
                        s.note.clear();
                        s.changed();
                    },
                ),
                None,
            );
            let mut cards = vec![section(p, "setup-where", "Where it runs", vec![mode_row])];
            let whistle_ready = library::list("whistle").iter().any(|m| m.ready());
            if whistle_ready {
                let whistle_active = e == "whistle";
                cards.push(section(
                    p,
                    "setup-whistle",
                    "Instant offline dictation ready",
                    vec![
                        col()
                            .key("whistle-ready-box")
                            .px(space::S3)
                            .py(10.0)
                            .gap(8.0)
                            .child(
                                text("Cactus Whistle is bundled and ready — offline dictation works right now. Upgrade anytime to Parakeet MLX, MLX Whisper, or Cloud.")
                                    .key("whistle-blurb")
                                    .font(TextStyle::new(12.5, 450.0).lh(18.0))
                                    .color(p.t.text)
                                    .wrap(),
                            )
                            .child(
                                row()
                                    .key("whistle-actions")
                                    .flex_wrap()
                                    .gaps(space::S2, space::S2)
                                    .center_y()
                                    .child(if whistle_active {
                                        state_label(p, "whistle-active", "Using Whistle")
                                    } else {
                                        primary_button(
                                            p,
                                            "use-whistle",
                                            "Use Whistle now",
                                            |s: &mut Studio| {
                                                if let Some(m) = library::list("whistle")
                                                    .into_iter()
                                                    .find(|m| m.ready())
                                                {
                                                    s.cfg.engine = "whistle".into();
                                                    s.use_model("whistle", &m.id);
                                                } else {
                                                    pick_setup_engine(s, "whistle");
                                                }
                                            },
                                        )
                                    })
                                    .child(button(
                                        p,
                                        "upgrade-parakeet",
                                        "Parakeet MLX",
                                        |s: &mut Studio| pick_setup_engine(s, "parakeet"),
                                    ))
                                    .child(button(
                                        p,
                                        "upgrade-mlx",
                                        "MLX Whisper",
                                        |s: &mut Studio| pick_setup_engine(s, "mlx"),
                                    ))
                                    .child(button(
                                        p,
                                        "upgrade-cloud",
                                        "Cloud",
                                        |s: &mut Studio| pick_setup_engine(s, "groq"),
                                    )),
                            ),
                    ],
                ));
            }
            let ready = if is_cloud {
                let provider_row = setting(
                    p,
                    "setup-cloud-provider",
                    "Provider",
                    "bring your own API key",
                    picker(
                        p,
                        "setup-cloud-pick",
                        engine::label(&e),
                        |s: &mut Studio, tx: &mut Tx| {
                            let options: Vec<(String, String)> = engine::ENGINES
                                .iter()
                                .filter(|id| engine::is_cloud(id))
                                .map(|id| (id.to_string(), engine::label(id).to_string()))
                                .collect();
                            let current = s.setup_engine();
                            tx.popup_menu(
                                PopupMenu::picker(options, &current),
                                "setup-cloud-pick",
                                |s: &mut Studio, picked, _| {
                                    if let Some(id) = picked {
                                        s.cfg.engine = id.to_string();
                                        s.models = engine::models(&s.engine_id());
                                        s.api_key = TextEdit::new("");
                                        s.key_editing = false;
                                        s.note.clear();
                                        s.changed();
                                    }
                                },
                            );
                        },
                    ),
                    None,
                );
                cards.push(section(
                    p,
                    "setup-cloud",
                    engine::label(&e),
                    vec![provider_row, cloud_key_row(s, p, &e)],
                ));
                s.cfg.api_key_for(&e).is_some()
            } else {
                let rows: Vec<El> = {
                    let recommended = library::recommended(&e);
                    let mut list = shown_models(s, &e, false);
                    // The recommended one first, preselected.
                    list.sort_by_key(|m| m.id != recommended);
                    list.truncate(4);
                    list.iter()
                        .enumerate()
                        .map(|(i, m)| model_row(s, p, &e, m, i))
                        .collect()
                };
                if let Err(m) = engine::check(&e, None) {
                    cards.push(section(
                        p,
                        "runtime-card",
                        engine::label(&e),
                        vec![runtime_row(s, p, &e, &m)],
                    ));
                }
                cards.push(section(
                    p,
                    "setup-models",
                    &format!("{} models", engine::label(&e)),
                    rows,
                ));
                library::list(&e).iter().any(|m| m.ready())
            };
            (
                "Pick a speech model",
                format!(
                    "Recommended for this Mac ({}). Run locally with MLX or pick a cloud provider; more engines are under Speech.",
                    machine()
                ),
                cards,
                ready,
            )
        }
        2 => (
            "Choose a shortcut",
            "Default is Control+X. Press it anywhere to start dictating, press it again to stop.".into(),
            vec![section(
                p,
                "setup-keys",
                "Shortcut",
                vec![
                    setting(p, "slot0", "Dictate", "click, then press the keys", recorder(s, p, 0), None),
                    setting(p, "hold", "Hold to talk", "records while the shortcut is held", toggle(p, s.cfg.push_to_talk()), Some(|s: &mut Studio| {
                        s.cfg.push_to_talk = Some(!s.cfg.push_to_talk());
                        s.changed();
                        s.listen();
                    })),
                ],
            )],
            true,
        ),
        _ => (
            "Say something",
            "Press Record and talk, or drop an audio file here.".into(),
            vec![setup_look_card(s, p), try_card(s, p)],
            true,
        ),
    };
    let last = step + 1 == STEPS.len();
    let dots =
        STEPS
            .iter()
            .enumerate()
            .fold(row().key("dots").gap(6.0).center_y(), |r, (i, name)| {
                r.child(
                    el().key(format!("dot{i}"))
                        .label(*name)
                        .size(if i == step { 18.0 } else { 6.0 }, 6.0)
                        .radius(3.0)
                        .fill(if i <= step { p.accent } else { t.control_track })
                        .motion(motion::SNAPPY),
                )
            });
    let next = if !can_go {
        quiet_button(p, "next", "Continue")
    } else if last {
        primary_button(p, "finish", "Finish", |s: &mut Studio| s.close_setup())
    } else {
        primary_button_tx(p, "next", "Continue", move |s: &mut Studio, _: &mut Tx| {
            s.setup_step(step + 1)
        })
    };
    let footer = row()
        .key("setup-footer")
        .gap(space::S2)
        .center_y()
        .child(button(
            p,
            "skip-setup",
            if last { "Close" } else { "Skip setup" },
            |s: &mut Studio| s.close_setup(),
        ))
        .child(el().key("gap").grow(1.0))
        .children((step > 0).then(|| {
            button_tx(p, "back", "Back", move |s: &mut Studio, _: &mut Tx| {
                s.setup_step(step - 1)
            })
        }))
        .child(next);
    let page = col()
        .key(format!("setup-step{step}"))
        .w_full()
        .max_w(560.0)
        .gap(16.0)
        .child(
            row()
                .key("setup-top")
                .center_y()
                .gap(space::S2)
                .child(crate::capsule::mark(p.marks, 16.0))
                .child(
                    text(format!(
                        "Step {} of {} · {}",
                        step + 1,
                        STEPS.len(),
                        STEPS[step]
                    ))
                    .key("step")
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .grow(1.0),
                )
                .child(dots),
        )
        .child(heading(p, title, &aside))
        .children(body)
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(footer);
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
                        .px(space::S6)
                        .pt(40.0)
                        .pb(space::S6)
                        .items_center()
                        .child(page),
                ),
        )
}

/// Quick visualizer and palette picks on Step 4, plus an onboarding hint for
/// placing the floating overlay while it is unlocked.
fn setup_look_card(s: &Studio, p: Ink) -> El {
    const QUICK_VIEWS: [(&str, &str); 5] = [
        ("warp", "Warp"),
        ("rings", "Rings"),
        ("wave", "Wave"),
        ("plasma", "Plasma"),
        ("bars", "Bars"),
    ];
    const QUICK_PALETTES: [(&str, &str); 5] = [
        ("synthwave", "Synthwave"),
        ("spectrum", "Spectrum"),
        ("magma", "Magma"),
        ("aurora", "Aurora"),
        ("citrus", "Citrus"),
    ];
    section(
        p,
        "setup-look",
        "Make it yours",
        vec![
            col()
                .key("setup-viz-row")
                .px(space::S3)
                .py(10.0)
                .gap(8.0)
                .child(text("Visualizer").font(type_::BODY).color(p.t.text))
                .child(chips(
                    p,
                    "setup-viz",
                    &QUICK_VIEWS,
                    &s.cfg.desk.viz,
                    false,
                    |s: &mut Studio, id| {
                        s.cfg.desk.viz = id.to_string();
                        s.cfg.randomize = false;
                        s.changed();
                    },
                )),
            col()
                .key("setup-palette-row")
                .px(space::S3)
                .py(10.0)
                .gap(8.0)
                .child(text("Palette").font(type_::BODY).color(p.t.text))
                .child(chips(
                    p,
                    "setup-palette",
                    &QUICK_PALETTES,
                    &s.cfg.theme,
                    false,
                    |s: &mut Studio, id| {
                        s.cfg.theme = id.to_string();
                        s.cfg.randomize = false;
                        s.changed();
                    },
                )),
            hint_row(
                p,
                "setup-overlay-hint",
                "Tip: drag or resize the floating overlay right now during setup to place it where you want.",
            ),
        ],
    )
}

/// Record, and what came back.
fn try_card(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let recording = s.status.phase == Phase::Recording;
    let (label, said): (&str, String) = match &s.status.phase {
        Phase::Recording => ("Stop", "Listening…".into()),
        Phase::Transcribing { .. } => ("Record", "Transcribing…".into()),
        Phase::Failed(why) => ("Record", why.clone()),
        _ if s.status.file.is_some() => ("Record", "Transcribing the file…".into()),
        _ => ("Record", s.status.last.clone().unwrap_or_default()),
    };
    // White on the red of a take; on the accent, whichever of black or
    // white the palette reads best with.
    let ink = if recording { Color::WHITE } else { p.on_accent };
    let record = row()
        .key("try-record")
        .role("button")
        .label(label)
        .focusable(true)
        .h(34.0)
        .px(18.0)
        .gap(8.0)
        .center()
        .radius(17.0)
        .fill(if recording {
            rune::oklch(0.6, 0.21, 25.0)
        } else {
            p.accent
        })
        .press(Color::BLACK.alpha(0.12))
        .on_press(|s: &mut Studio| s.send(Cmd::Toggle(None)))
        .child(
            el().key("dot")
                .size(8.0, 8.0)
                .radius(if recording { 2.0 } else { 4.0 })
                .fill(ink),
        )
        .child(text(label).font(TextStyle::new(13.0, 600.0)).color(ink));
    let transcript = col()
        .key("try-text")
        .w_full()
        .min_h(64.0)
        .px(space::S3)
        .py(10.0)
        .radius(radius::MD)
        .fill(t.bg)
        .border(p.hair, t.card_border)
        .child(if said.is_empty() {
            text("The transcript shows here.")
                .key("transcript")
                .font(type_::BODY)
                .color(t.text_secondary.alpha(0.7))
        } else {
            text(said)
                .key("transcript")
                .font(TextStyle::new(14.0, 450.0).lh(21.0))
                .color(t.text)
                .wrap()
                .selectable(true)
        });
    // The engine and model the model step offered, which leaving it made
    // the ones in use.
    let e = s.setup_engine();
    let id = s.cfg.model_for(&e);
    let model = format!(
        "{} · {}",
        engine::label(&e),
        id.rsplit('/').next().unwrap_or(&id)
    );
    section(
        p,
        "try",
        "Try it",
        vec![
            row()
                .key("try-row")
                .min_h(52.0)
                .px(space::S3)
                .gap(space::S3)
                .center_y()
                .child(record)
                .child(
                    text(model)
                        .key("try-model")
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                ),
            col()
                .key("try-out")
                .px(space::S3)
                .pb(space::S3)
                .child(transcript),
        ],
    )
}
