//! Dictate: the preview, the record button, and the last take.

use super::controls::*;
use super::*;

pub(super) fn home(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let recording = s.status.phase == Phase::Recording;
    let busy = matches!(s.status.phase, Phase::Transcribing { .. });
    let hint = s
        .cfg
        .hotkey
        .as_deref()
        .and_then(Combo::parse)
        .map(|c| crate::capsule::pretty(&c))
        .unwrap_or_default();
    let label = match &s.status.phase {
        Phase::Recording => "Stop".to_string(),
        Phase::Transcribing { polishing: true } => "Cleaning up…".to_string(),
        Phase::Transcribing { .. } => "Transcribing…".to_string(),
        _ if hint.is_empty() => "Start dictation".to_string(),
        _ => format!("Start dictation  ·  {hint}"),
    };
    // White on the red of a take; on the accent, whichever reads.
    let ink = if recording { Color::WHITE } else { p.on_accent };
    let panel = preview_panel(s, p, "home-preview")
        .py(18.0)
        .gap(14.0)
        .child(
            row()
                .key("record")
                .role("button")
                .label(label.clone())
                .focusable(true)
                .h(38.0)
                .px(20.0)
                .gap(9.0)
                .center()
                .radius(19.0)
                .fill(if recording {
                    rune::oklch(0.6, 0.21, 25.0)
                } else {
                    p.accent
                })
                .opacity(if busy { 0.6 } else { 1.0 })
                .press(Color::BLACK.alpha(0.12))
                .on_press(|s: &mut Studio| s.send(Cmd::Toggle(None)))
                .child(
                    el().key("record-dot")
                        .size(9.0, 9.0)
                        .radius(if recording { 2.0 } else { 4.5 })
                        .fill(ink),
                )
                .child(
                    text(label)
                        .key("record-label")
                        .font(TextStyle::new(13.5, 600.0))
                        .color(ink),
                )
                .children(recording.then(|| {
                    text("0:00")
                        .key("record-clock")
                        .live_text(&s.clock)
                        .font(TextStyle::new(13.5, 600.0).features("'tnum' 1"))
                        .color(ink.alpha(0.85))
                })),
        );

    let engine_line = format!(
        "{}  ·  {}  ·  {}",
        engine::label(&s.engine_id()),
        model_label(s),
        match s.cfg.source() {
            "desktop" => "system audio".to_string(),
            "both" => "mic + system audio".to_string(),
            // While recording: the microphone the take really opened.
            _ if recording && !s.status.device.is_empty() =>
                format!("recording from {}", s.status.device),
            _ => s
                .cfg
                .device
                .clone()
                .unwrap_or_else(|| "default microphone".into()),
        }
    );

    let mut page = col()
        .key("home")
        .gap(16.0)
        .child(heading(p, "Dictate", ""))
        .child(panel)
        .child(
            row()
                .key("under-panel")
                .gap(space::S3)
                .center_y()
                .child(
                    col()
                        .key("status-lines")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(engine_line)
                                .key("engine-line")
                                .font(type_::LABEL)
                                .color(t.text_secondary)
                                .truncate(),
                        )
                        .child(
                            text(wrat_core::take::destination(&s.cfg))
                                .key("destination")
                                .font(type_::LABEL)
                                .color(t.text_secondary)
                                .truncate(),
                        ),
                )
                .child(button_tx(
                    p,
                    "transcribe-file",
                    "Transcribe a file…",
                    |_: &mut Studio, tx: &mut Tx| pick_file(tx),
                )),
        );
    if let Some(f) = &s.status.file {
        let stage = match f.stage {
            FileStage::Converting => "Converting",
            FileStage::Transcribing => "Transcribing",
            FileStage::Rewriting => "Rewriting",
        };
        let place = if f.total > 1 {
            format!("  ·  {} of {}", f.index, f.total)
        } else {
            String::new()
        };
        page = page.child(
            card(p, "file-work").padding(14.0).child(
                row()
                    .key("file-row")
                    .gap(space::S3)
                    .center_y()
                    .child(
                        col()
                            .key("file-words")
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .child(
                                text(f.name.clone())
                                    .key("file-name")
                                    .font(type_::BODY)
                                    .color(t.text)
                                    .truncate(),
                            )
                            .child(
                                text(format!("{stage}…{place}"))
                                    .key("file-stage")
                                    .font(type_::LABEL)
                                    .color(t.text_secondary),
                            ),
                    )
                    .child(button(p, "cancel-file", "Cancel", |s: &mut Studio| {
                        s.send(Cmd::CancelFiles)
                    })),
            ),
        );
    }
    if let Some(problem) = &s.status.file_problem {
        page = page.child(
            text(problem.clone())
                .key("file-problem")
                .font(type_::LABEL)
                .color(rune::oklch(if p.dark { 0.8 } else { 0.55 }, 0.15, 70.0))
                .wrap(),
        );
    }
    // A hand edit that broke the settings file: what is in use is not what
    // the file says, and that is worth knowing before anything else.
    if let Some(why) = s.cfg.load_error() {
        let words = format!(
            "The settings file has an error, so the last settings that could be read are in use. {why}"
        );
        page = page.child(banner(
            p,
            "config-error",
            &words,
            rune::oklch(0.8, 0.15, 80.0),
        ));
    }
    let missing = s.access_missing();
    if !missing.is_empty() {
        let tint = rune::oklch(0.8, 0.15, 80.0);
        page = page.child(
            row()
                .key("access-needed")
                .w_full()
                .px(space::S3)
                .py(8.0)
                .gap(space::S2)
                .center_y()
                .radius(radius::LG)
                .fill(tint.alpha(if p.dark { 0.12 } else { 0.16 }))
                .border(p.hair, tint.alpha(0.4))
                .child(
                    text(format!("Not allowed yet: {}", missing.join(", ")))
                        .font(TextStyle::new(12.5, 450.0).lh(18.0))
                        .color(t.text)
                        .grow(1.0),
                )
                .child(button(p, "fix-access", "Set up", |s: &mut Studio| {
                    s.tab = Tab::Access;
                    s.sync_preview();
                })),
        );
    }
    if let Phase::Failed(why) = &s.status.phase {
        page = page.child(banner(p, "error", why, rune::oklch(0.8, 0.15, 80.0)));
    } else if let Some(notice) = &s.status.notice {
        page = page.child(banner(p, "notice", notice, p.accent));
    }
    if let Some(warning) = &s.status.warning {
        page = page.child(banner(p, "warning", warning, rune::oklch(0.8, 0.15, 80.0)));
    }
    let id = s.engine_id();
    if let Err(m) = engine::check(&id, s.cfg.api_key_for(&id).as_deref()) {
        let link = if engine::is_cloud(&id) {
            "Get a key"
        } else {
            "Open website"
        };
        page = page.child(engine_missing(
            p,
            "engine-missing",
            &m,
            link,
            Some(rune::oklch(0.8, 0.15, 80.0)),
        ));
    }
    if let Some(last) = &s.status.last {
        let showing = if s.show_raw {
            s.status.raw.as_deref().unwrap_or(last)
        } else {
            last
        };
        let mut actions = row().key("last-actions").gap(space::S2).child(button(
            p,
            "copy-last",
            "Copy again",
            |s: &mut Studio| {
                if let Some(t) = &s.status.last {
                    let _ = wrat_core::clipboard::copy(t);
                    s.note = "Copied".into();
                }
            },
        ));
        if s.status.raw.is_some() {
            actions = actions.child(button(
                p,
                "raw",
                if s.show_raw {
                    "Show cleaned up"
                } else {
                    "Show what I said"
                },
                |s: &mut Studio| s.show_raw = !s.show_raw,
            ));
        }
        page = page.child(
            card(p, "last")
                .padding(14.0)
                .gap(12.0)
                .child(
                    text(match &s.status.last_file {
                        Some(name) => format!("Last take  ·  from {name}"),
                        None => "Last take".to_string(),
                    })
                    .key("last-title")
                    .font(type_::SECTION)
                    .color(t.text_secondary)
                    .truncate(),
                )
                .child(
                    text(showing.to_string())
                        .key("last-text")
                        .font(TextStyle::new(14.0, 400.0).lh(21.0))
                        .color(t.text)
                        .wrap()
                        .selectable(true),
                )
                .child(actions),
        );
    } else {
        page = page.child(
            text("Press the shortcut to start, press it again to finish. Hold it to record only while it is held. Drop an audio or video file on this window to transcribe it.")
                .key("intro")
                .font(TextStyle::new(13.0, 400.0).lh(20.0))
                .color(t.text_secondary)
                .wrap(),
        );
    }
    page.children((!s.note.is_empty()).then(|| note(p, &s.note)))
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
