//! Shortcuts: the global hotkeys, and how they behave.

use super::*;
use super::controls::*;

pub(super) fn shortcuts(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let mut rows = Vec::new();
    for (i, (title, what)) in SLOTS.into_iter().enumerate() {
        let capturing = s.capturing == Some(i);
        let set = s.slot(i).is_some();
        let chip = recorder(s, p, i);
        // Every row keeps the remove button's place, so the shortcut boxes
        // line up; the main shortcut can be changed but not removed.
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
                .child(text("✕").font(TextStyle::new(11.5, 600.0)).color(t.text).a11y_hidden())
        } else {
            el().key(format!("clear{i}-space")).size(REMOVE, REMOVE).a11y_hidden()
        };
        let control = row().key("control").gap(6.0).center_y().child(chip).child(remove);
        let what = slot_about(s, i, what);
        rows.push(setting(p, &format!("slot{i}"), title, what, control, None));
    }
    let mut behaviour = vec![setting(p, "hold", "Hold to talk", "records while the shortcut is held", toggle(p, s.cfg.push_to_talk()), Some(|s: &mut Studio| {
        s.cfg.push_to_talk = Some(!s.cfg.push_to_talk());
        s.changed();
        // The daemon, if it has the keys, follows the change by itself.
        s.listen();
    }))];
    if s.cfg.push_to_talk() {
        behaviour.push(setting(p, "lock", "Double-tap to lock", "while holding, let go and tap again to keep recording", toggle(p, s.cfg.double_tap_lock), Some(|s: &mut Studio| {
            s.cfg.double_tap_lock = !s.cfg.double_tap_lock;
            s.changed();
        })));
    }
    if cfg!(target_os = "macos") {
        behaviour.push(setting(p, "sounds", "Start and stop sounds", "", toggle(p, s.cfg.desk.sounds), Some(|s: &mut Studio| {
            s.cfg.desk.sounds = !s.cfg.desk.sounds;
            s.changed();
        })));
    }
    col()
        .key("shortcuts")
        .gap(16.0)
        .child(heading(p, "Shortcuts", ""))
        .child(section(p, "hotkeys", "Global shortcuts", rows))
        .children(s.capturing.map(|_| note(p, "Esc to cancel")))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(p, "behaviour", "Behaviour", behaviour))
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
    let title = SLOTS[i].0;
    let capturing = s.capturing == Some(i);
    let shown = if capturing {
        "Press keys…".to_string()
    } else {
        s.slot(i).as_deref().and_then(Combo::parse).map(|c| crate::capsule::pretty(&c)).unwrap_or_else(|| "Not set".into())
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
        .fill(if capturing { p.accent.alpha(0.18) } else { t.control_track })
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
        .child(text(shown).font(TextStyle::new(12.5, 550.0)).color(if set || capturing { t.text } else { t.text_secondary }))
}
