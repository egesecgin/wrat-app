//! Shortcuts: the global hotkeys, and how they behave.

use super::controls::*;
use super::*;

pub(super) fn shortcuts(s: &Studio, p: Ink) -> El {
    let mut rows = Vec::new();
    for (i, (title, what)) in SLOTS.into_iter().enumerate() {
        rows.push(setting(
            p,
            &format!("slot{i}"),
            title,
            slot_about(s, i, what),
            slot_control(s, p, i),
            None,
        ));
    }
    // Keys that work only while a take records: none of them is taken from
    // the app in front at any other time.
    let mut during = vec![hint_row(
        p,
        "during-hint",
        "Taken only while a take records, and given back the moment it ends.",
    )];
    for (j, (key, _, title)) in hotkeys::TAKE_KEYS.into_iter().enumerate() {
        let i = TAKE + j;
        during.push(setting(
            p,
            &format!("slot{i}"),
            title,
            &take_about(s, key),
            slot_control(s, p, i),
            None,
        ));
    }
    let mut behaviour = vec![setting(
        p,
        "hold",
        "Hold to talk",
        "records while the shortcut is held",
        toggle(p, s.cfg.push_to_talk()),
        Some(|s: &mut Studio| {
            s.cfg.push_to_talk = Some(!s.cfg.push_to_talk());
            s.changed();
            // The daemon, if it has the keys, follows the change by itself.
            s.listen();
        }),
    )];
    if s.cfg.push_to_talk() {
        behaviour.push(setting(
            p,
            "lock",
            "Double-tap to lock",
            "while holding, let go and tap again to keep recording",
            toggle(p, s.cfg.double_tap_lock),
            Some(|s: &mut Studio| {
                s.cfg.double_tap_lock = !s.cfg.double_tap_lock;
                s.changed();
            }),
        ));
    }
    if cfg!(target_os = "macos") {
        behaviour.push(setting(
            p,
            "sounds",
            "Start and stop sounds",
            "",
            toggle(p, s.cfg.desk.sounds),
            Some(|s: &mut Studio| {
                s.cfg.desk.sounds = !s.cfg.desk.sounds;
                s.changed();
            }),
        ));
    }
    col()
        .key("shortcuts")
        .gap(16.0)
        .child(
            row()
                .key("shortcuts-top")
                .center_y()
                .child(
                    el().key("heading-box")
                        .grow(1.0)
                        .child(heading(p, "Shortcuts", "")),
                )
                .child(button(p, "show-sheet", "Show all", |s: &mut Studio| {
                    s.toggle_sheet()
                })),
        )
        .child(section(p, "hotkeys", "Global shortcuts", rows))
        .children(s.capturing.map(|_| note(p, "Esc to cancel")))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(p, "during", "During a take", during))
        .child(section(p, "behaviour", "Behaviour", behaviour))
}

/// A shortcut's box and, once one is set, the button that removes it. Every
/// row keeps the remove button's place, so the boxes line up; the main
/// shortcut can be changed but not removed.
fn slot_control(s: &Studio, p: Ink, i: usize) -> El {
    let t = p.t;
    let title = slot_title(i);
    let capturing = s.capturing == Some(i);
    let set = s.slot(i).is_some();
    let remove = if set && i > 0 && !capturing {
        row()
            .key(format!("clear{i}"))
            .role("button")
            .label(format!("Remove the {title} shortcut"))
            .focusable(true)
            .size(REMOVE, REMOVE)
            .center()
            .radius(radius::MD)
            .fill(t.control_track)
            .border(p.hair, t.card_border)
            .hover(t.hover)
            .press(t.press)
            .on_press(move |s: &mut Studio| s.set_slot(i, None))
            .child(
                text("✕")
                    .font(TextStyle::new(11.5, 600.0))
                    .color(t.text)
                    .a11y_hidden(),
            )
    } else {
        el().key(format!("clear{i}-space"))
            .size(REMOVE, REMOVE)
            .a11y_hidden()
    };
    row()
        .key("control")
        .gap(6.0)
        .center_y()
        .child(recorder(s, p, i))
        .child(remove)
}

/// The line under a during-a-take shortcut's name.
pub(super) fn take_about(s: &Studio, key: hotkeys::TakeKey) -> String {
    use hotkeys::TakeKey::*;
    use wrat_core::config::CleanMode;
    match key {
        Clean if s.cfg.polish.backend.is_empty() => {
            "needs an AI rewrite, under Post-processing".into()
        }
        Clean if s.cfg.polish.clean != CleanMode::Key => {
            "used when Clean takes is On a key, under Post-processing".into()
        }
        Clean => "the take is cleaned up; press again to paste it as said".into(),
        Stop => "transcribe now".into(),
        Cancel => "throw the take away".into(),
        View => "the graph's next view".into(),
        Colors => "the next palette".into(),
        Open => "bring the window forward".into(),
        History => "bring up History, ready to type".into(),
    }
}

/// The line under a shortcut's name. Edit selection is the rewrite at
/// work: without one, it says so.
pub(super) fn slot_about(s: &Studio, i: usize, what: &'static str) -> &'static str {
    if i == EDIT && s.cfg.polish.backend.is_empty() {
        "needs an AI rewrite, under Post-processing"
    } else {
        what
    }
}

/// The Edit selection shortcut's place in `SLOTS`.
const EDIT: usize = 3;

/// Points. The remove button beside a shortcut.
pub(super) const REMOVE: f32 = 28.0;

/// The box that shows a shortcut and records a new one when clicked: on the
/// Shortcuts page and in the first-run setup.
pub(super) fn recorder(s: &Studio, p: Ink, i: usize) -> El {
    let t = p.t;
    let title = slot_title(i);
    let capturing = s.capturing == Some(i);
    let shown = if capturing {
        "Press keys…".to_string()
    } else {
        s.slot(i)
            .as_deref()
            .and_then(Combo::parse)
            .map(|c| crate::capsule::pretty(&c))
            .unwrap_or_else(|| "Not set".into())
    };
    let set = s.slot(i).is_some();
    row()
        .key(format!("recorder{i}"))
        .role("button")
        .label(format!("Change the {title} shortcut"))
        .focusable(true)
        .h(28.0)
        .min_w(104.0)
        .px(space::S3)
        .center()
        .radius(radius::MD)
        .fill(if capturing {
            p.accent.alpha(0.18)
        } else {
            t.control_track
        })
        .border(p.hair, if capturing { p.accent } else { t.card_border })
        .hover(t.hover)
        .on_press_tx(move |s: &mut Studio, tx: &mut Tx| {
            if s.capturing == Some(i) {
                s.end_capture();
                return;
            }
            // The shortcuts go quiet while one is being recorded, or
            // pressing the current one would start a take.
            s.listener = None;
            s.send(Cmd::Hold(true));
            s.capturing = Some(i);
            s.capture_mods = 0;
            s.capture_keys.clear();
            s.note.clear();
            tx.wake_after(Duration::from_millis(30));
        })
        .child(
            text(shown)
                .font(TextStyle::new(12.5, 550.0))
                .color(if set || capturing {
                    t.text
                } else {
                    t.text_secondary
                }),
        )
}
