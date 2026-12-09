//! Permissions: what macOS allows wrat, and the way to change it.

use super::controls::*;
use super::*;

/// The microphone and Accessibility rows: here, and in the first-run setup.
pub(super) fn needs_rows(s: &Studio, p: Ink) -> Vec<El> {
    let (mic, ax) = s.access;
    let (good, warn, quiet) = (
        rune::oklch(0.72, 0.17, 150.0),
        rune::oklch(0.78, 0.15, 75.0),
        p.t.text_secondary,
    );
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
    let ax_act = (!ax).then(|| {
        button(p, "allow-ax", "Allow", |s: &mut Studio| {
            // Not allowed, so nothing is lost by clearing what an older build
            // may have left behind. Then macOS puts wrat in the list, switched
            // off, and the page opens on it.
            let _ = access::reset_one("Accessibility", crate::session::BUNDLE_ID);
            if !access::ask_accessibility() {
                access::open_pane(Pane::Accessibility);
            }
            s.refresh_access();
        })
    });
    vec![
        setting(
            p,
            "mic",
            "Microphone",
            "hears what you say",
            side("mic-side", stand("mic-state", mic), mic_act),
            None,
        ),
        setting(
            p,
            "ax",
            "Accessibility",
            "pastes the text where you were typing",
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
        "records what the computer plays",
        row()
            .key("sys-side")
            .gap(space::S2)
            .center_y()
            // macOS doesn't say whether this one is allowed.
            .child(pill("sys-state", "Unknown", quiet))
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
            .label("Drag wrat into a list in System Settings")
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
            "Drag into a list",
            "drop it on the list in System Settings",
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
        "forgets every answer so each one is asked again",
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
        .gap(16.0)
        .child(heading(p, "Permissions", ""))
        .child(section(p, "needs", "What wrat needs", rows))
        .child(section(p, "by-hand", "By hand", by_hand))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
}
