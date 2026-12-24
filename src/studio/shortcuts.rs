//! Shortcuts: the global hotkeys, and how they behave.

use super::controls::*;
use super::*;

/// What is wrong with a shortcut, on its own row: another one has the same
/// keys, it has just lost its keys to another, or the system would not give
/// them.
pub(super) fn slot_trouble(s: &Studio, i: usize) -> Option<String> {
    if let Some((lost, keys, to)) = &s.lost
        && *lost == i
        && s.slot(i).is_none()
    {
        return Some(format!("{keys} now belongs to {}", slot_title(*to)));
    }
    let mine = s.slot(i).as_deref().and_then(Combo::parse)?;
    let same = (0..ALL_SLOTS).find(|other| {
        *other != i
            && s.slot(*other)
                .as_deref()
                .and_then(Combo::parse)
                .is_some_and(|c| c.canonical() == mine.canonical())
    });
    if let Some(other) = same {
        return Some(format!("Same keys as {}", slot_title(other)));
    }
    let text = s.slot(i).as_deref()?;
    s.listener
        .as_ref()?
        .skipped
        .iter()
        .find(|why| why.starts_with(&format!("{text}:")))
        .map(|_| "Another app has these keys".to_string())
}

/// A shortcut's row: its name, a line about it or what is wrong with it,
/// and its keys.
pub(super) fn slot_row(s: &Studio, p: Ink, i: usize, about: &str) -> El {
    let trouble = slot_trouble(s, i);
    let row = setting(
        p,
        &format!("slot{i}"),
        slot_title(i),
        if trouble.is_some() { "" } else { about },
        slot_control(s, p, i),
        None,
    );
    match trouble {
        None => row,
        Some(why) => col().key(format!("clash{i}")).child(row).child(
            self::row()
                .key("why")
                .px(space::S3)
                .pb(10.0)
                .gap(6.0)
                .center_y()
                .child(glyph(&icons::WARN, 13.0, amber(p)))
                .child(
                    text(why)
                        .key("words")
                        .font(TextStyle::new(12.0, 500.0))
                        .color(amber(p)),
                ),
        ),
    }
}

pub(super) fn shortcuts(s: &Studio, p: Ink) -> El {
    let mut rows = Vec::new();
    for (i, (_, what)) in SLOTS.into_iter().enumerate() {
        rows.push(slot_row(s, p, i, slot_about(s, i, what)));
    }
    // Keys that work only while a take records: none of them is taken from
    // the app in front at any other time.
    let mut during = vec![hint_row(
        p,
        "during-hint",
        "These work only while a take records.",
    )];
    for (j, (key, ..)) in hotkeys::TAKE_KEYS.into_iter().enumerate() {
        during.push(slot_row(s, p, TAKE + j, &take_about(s, key)));
    }
    let mut behaviour = vec![setting(
        p,
        "hold",
        "Hold to talk",
        "A tap still starts and stops",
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
            "While holding, let go and tap again to keep recording",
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
        .gap(20.0)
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
        .child(section(p, "hotkeys", "In any app", rows))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(commands(s, p))
        .child(section(p, "during", "During a take", during))
        .child(section(p, "behaviour", "How they behave", behaviour))
}

/// What can be said during a take instead of pressed.
fn commands(s: &Studio, p: Ink) -> El {
    let c = &s.cfg.commands;
    let mut rows = vec![setting(
        p,
        "commands-on",
        "Spoken commands",
        "Said on their own, with a pause around them",
        toggle(p, c.on),
        Some(|s: &mut Studio| {
            s.cfg.commands.on = !s.cfg.commands.on;
            s.changed();
        }),
    )];
    if c.on {
        rows.extend(
            [
                ("New line", "Starts a new line"),
                ("New paragraph", "Leaves an empty line"),
                ("Scratch that", "Drops the last sentence"),
            ]
            .iter()
            .enumerate()
            .map(|(i, (say, does))| command_row(p, i, say, does)),
        );
        rows.push(setting(
            p,
            "commands-send",
            "\"Send it\"",
            "At the end of a take, presses Return after the paste",
            toggle(p, c.send),
            Some(|s: &mut Studio| {
                s.cfg.commands.send = !s.cfg.commands.send;
                s.changed();
            }),
        ));
    }
    section(p, "commands", "Said during a take", rows)
}

/// What you say, and what it does.
fn command_row(p: Ink, i: usize, say: &str, does: &str) -> El {
    row()
        .key(format!("command{i}"))
        .min_h(36.0)
        .px(space::S3)
        .gap(space::S3)
        .center_y()
        .child(
            text(format!("\"{say}\""))
                .key("say")
                .font(TextStyle::new(13.0, 580.0))
                .color(p.t.text)
                .w(130.0),
        )
        .child(
            text(does.to_string())
                .key("does")
                .font(TextStyle::new(13.0, 400.0))
                .color(p.t.text_secondary)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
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
            .hover(t.hover)
            .press(t.press)
            .on_press(move |s: &mut Studio| s.set_slot(i, None))
            .child(glyph(&icons::CROSS, 13.0, t.text_secondary))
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
            "Needs a rewrite, set up under Post-processing".into()
        }
        Clean if s.cfg.polish.clean != CleanMode::Key => {
            "Used when Clean takes is set to On a key".into()
        }
        Clean => "Rewrites this take. Press again to leave it as said".into(),
        Stop => "Ends the take".into(),
        Cancel => "Throws the take away".into(),
        View => "Changes the graph".into(),
        Colors => "Changes the colors".into(),
        Open => "Brings this window forward".into(),
        History => "Opens History, ready to type".into(),
    }
}

/// The line under a shortcut's name. Edit selection is the rewrite at
/// work: without one, it says so.
pub(super) fn slot_about(s: &Studio, i: usize, what: &'static str) -> &'static str {
    if i == EDIT && s.cfg.polish.backend.is_empty() {
        "Needs a rewrite, set up under Post-processing"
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
    let combo = s.slot(i).as_deref().and_then(Combo::parse);
    let shown: El = match (&combo, capturing) {
        (_, true) => text("Press the keys, Esc to cancel")
            .key("press")
            .font(TextStyle::new(12.0, 550.0))
            .color(p.tint),
        (Some(c), _) => keycaps(p, c, Cap::Row, false),
        (None, _) => text("Set")
            .key("unset")
            .font(TextStyle::new(12.5, 500.0))
            .color(t.text_secondary),
    };
    let said = combo.as_ref().map(crate::capsule::pretty);
    row()
        .key(format!("recorder{i}"))
        .role("button")
        .label(match said {
            Some(keys) => format!("Change the {title} shortcut, {keys}"),
            None => format!("Set the {title} shortcut"),
        })
        .focusable(true)
        .h(34.0)
        .min_w(76.0)
        .px(6.0)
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
            s.lost = None;
            tx.wake_after(Duration::from_millis(30));
        })
        .child(shown)
}
