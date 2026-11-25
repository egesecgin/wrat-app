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
        self.setup = Some(0);
        self.sync_preview();
    }

    /// Done, or skipped: it does not come back by itself.
    pub fn close_setup(&mut self) {
        self.end_capture();
        self.setup = None;
        self.note.clear();
        self.tab = Tab::Home;
        if !self.cfg.setup_done {
            self.cfg.setup_done = true;
            self.changed();
        }
        self.sync_preview();
    }

    pub fn setup_step(&mut self, to: usize) {
        // Leaving the model step with a model here but another one chosen:
        // the one that is here.
        if self.setup == Some(1) && to == 2 {
            let e = self.setup_engine();
            let models = library::list(&e);
            let chosen = self.cfg.model_for(&e);
            // And the engine this step listed becomes the one in use, so the
            // try-out and every take after it run the model picked here.
            let pick = if models.iter().any(|m| m.ready() && m.id == chosen) {
                Some(chosen)
            } else {
                models.iter().find(|m| m.ready()).map(|m| m.id.clone())
            };
            if let Some(id) = pick {
                self.use_model(&e, &id);
            }
        }
        self.end_capture();
        self.note.clear();
        self.refresh_access();
        self.setup = Some(to.min(STEPS.len() - 1));
    }

    /// The engine the setup offers models for: the one chosen, else
    /// whisper.cpp when it is built in (it needs nothing installed), else
    /// the one wrat would pick.
    pub fn setup_engine(&self) -> String {
        if engine::ENGINES.contains(&self.cfg.engine.as_str()) {
            self.cfg.engine.clone()
        } else if engine::WHISPER_LINKED {
            "whispercpp".into()
        } else {
            self.engine_id()
        }
    }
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
            let rows: Vec<El> = {
                let recommended = library::recommended(&e);
                let mut list = shown_models(s, &e, false);
                // The recommended one first, preselected.
                list.sort_by_key(|m| m.id != recommended);
                list.truncate(4);
                list.iter().enumerate().map(|(i, m)| model_row(s, p, &e, m, i)).collect()
            };
            let ready = library::list(&e).iter().any(|m| m.ready());
            let mut cards = Vec::new();
            if let Err(m) = engine::check(&e, None)
                && !engine::is_cloud(&e)
            {
                cards.push(section(p, "runtime-card", engine::label(&e), vec![runtime_row(s, p, &e, &m)]));
            }
            cards.push(section(p, "setup-models", &format!("{} models", engine::label(&e)), rows));
            (
                "Pick a speech model",
                format!("Recommended for this Mac ({}). Models run on this device; more engines and cloud services are under Speech.", machine()),
                cards,
                ready,
            )
        }
        2 => (
            "Choose a shortcut",
            "Press it anywhere to start dictating, press it again to stop.".into(),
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
        _ => ("Say something", "Press Record and talk, or drop an audio file here.".into(), vec![try_card(s, p)], true),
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
