//! Permissions: what macOS allows wrat, and the way to change it.

use super::controls::*;
use super::*;

/// Ask macOS for Accessibility.
pub(super) fn ask_accessibility(s: &mut Studio) {
    // Not allowed, so nothing is lost by clearing what an older build may
    // have left behind. Then macOS puts Wrat in the list, switched off, and
    // the page opens on it.
    let _ = access::reset_one("Accessibility", crate::session::BUNDLE_ID);
    if !access::ask_accessibility() {
        access::open_pane(Pane::Accessibility);
    }
    s.refresh_access();
}

/// The microphone and Accessibility rows: here, and in the first-run setup.
pub(super) fn needs_rows(s: &Studio, p: Ink) -> Vec<El> {
    let (mic, ax) = s.access;
    let (good, warn, quiet) = (green(p), amber(p), p.t.text_secondary);
    let stand = |key: &str, state: State| match state {
        State::Allowed => pill(key, "Allowed", good),
        State::Denied => pill(key, "Turned off", warn),
        State::NotAsked => pill(key, "Not asked yet", quiet),
    };
    let side = |key: &str, state: El, act: Option<El>| {
        row()
            .key(key)
            .gap(space::S2)
            .center_y()
            .child(state)
            .children(act)
    };

    let mic_act = match mic {
        State::Allowed => None,
        // Never asked: macOS shows its own prompt, and lists wrat by itself.
        State::NotAsked => Some(button_tx(
            p,
            "allow-mic",
            "Allow",
            |s: &mut Studio, tx: &mut Tx| {
                access::ask_microphone();
                s.refresh_access();
                tx.wake_after(Duration::from_millis(300));
            },
        )),
        State::Denied => Some(button_tx(
            p,
            "open-mic",
            "Open Settings",
            |s: &mut Studio, tx: &mut Tx| {
                access::open_pane(Pane::Microphone);
                s.refresh_access();
                tx.wake_after(Duration::from_millis(500));
            },
        )),
    };
    let ax_act = (!ax).then(|| button(p, "allow-ax", "Allow", ask_accessibility));
    vec![
        setting(
            p,
            "mic",
            "Microphone",
            "Hears what you say",
            side("mic-side", stand("mic-state", mic), mic_act),
            None,
        ),
        setting(
            p,
            "ax",
            "Accessibility",
            "Pastes where you are typing, and copies a selection to edit",
            side(
                "ax-side",
                stand("ax-state", if ax { State::Allowed } else { State::Denied }),
                ax_act,
            ),
            None,
        ),
    ]
}

pub(super) fn access_page(s: &Studio, p: Ink) -> El {
    let quiet = p.t.text_secondary;
    let mut rows = needs_rows(s, p);
    rows.push(setting(
        p,
        "sys",
        "System audio",
        "Records what the computer plays",
        row()
            .key("sys-side")
            .gap(space::S2)
            .center_y()
            // macOS doesn't say whether this one is allowed.
            .children((p.w >= 420.0).then(|| pill("sys-state", "Not known", quiet)))
            .child(button(p, "allow-sys", "Ask", |_: &mut Studio| {
                access::ask_system_audio()
            }))
            .child(button(p, "open-sys", "Open Settings", |_: &mut Studio| {
                access::open_pane(Pane::SystemAudio)
            })),
        None,
    ));

    let mut by_hand = Vec::new();
    if s.bundle.is_some() {
        let tile = row()
            .key("app-tile")
            .role("button")
            .label("Drag Wrat into a list in System Settings")
            .h(40.0)
            .px(12.0)
            .gap(9.0)
            .center_y()
            .radius(10.0)
            .fill(rune::oklch(0.16, 0.012, 285.0))
            .border(p.hair, Color::WHITE.alpha(0.14))
            .child(crate::capsule::mark(p.marks, 16.0))
            .child(
                text("Wrat")
                    .font(TextStyle::new(13.0, 600.0))
                    .color(Color::WHITE),
            )
            .drag_out(|s: &Studio| s.bundle.as_ref().map(|app| rune::DragItem::new().file(app)));
        by_hand.push(setting(
            p,
            "drag",
            "Add Wrat to a list",
            "Drag it into the list in System Settings",
            row()
                .key("drag-side")
                .gap(space::S2)
                .center_y()
                .child(tile)
                .child(button(
                    p,
                    "reveal-app",
                    "Show in Finder",
                    |s: &mut Studio| {
                        if let Some(app) = &s.bundle {
                            history::reveal(app);
                        }
                    },
                )),
            None,
        ));
    }
    by_hand.push(setting(
        p,
        "reset",
        "Start over",
        "macOS forgets every answer and asks again",
        danger_button(p, "reset-access", "Reset", |s: &mut Studio| {
            s.note = match access::reset(crate::session::BUNDLE_ID) {
                Ok(()) => "Permissions reset".to_string(),
                Err(why) => why,
            };
            s.refresh_access();
        }),
        None,
    ));

    col()
        .key("access")
        .gap(20.0)
        .child(heading(p, "Permissions", ""))
        .child(permission_state(s, p))
        .child(section(p, "needs", "What macOS asks about", rows))
        .child(section(
            p,
            "by-hand",
            "When a switch in System Settings does not stick",
            by_hand,
        ))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
}

/// The page's answer, first: all allowed, or what is not and what that
/// takes away.
fn permission_state(s: &Studio, p: Ink) -> El {
    let missing = s.access_missing();
    let (icon, tint, words) = match missing[..] {
        [] => (&icons::CHECK, green(p), "Wrat has what it needs"),
        ["Accessibility"] => (
            &icons::WARN,
            amber(p),
            "Wrat can hear you, but not paste. Words go to the clipboard",
        ),
        _ => (
            &icons::WARN,
            amber(p),
            "Wrat cannot hear you until the microphone is allowed",
        ),
    };
    row()
        .key("permission-state")
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(12.0)
        .center_y()
        .radius(radius::LG)
        .fill(tint.alpha(0.12))
        .border(p.hair, tint.alpha(0.4))
        .child(glyph(icon, 20.0, tint))
        .child(
            text(words)
                .font(TextStyle::new(14.0, 550.0).lh(20.0))
                .color(p.t.text)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}
