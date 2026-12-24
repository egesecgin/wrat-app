//! The shortcut sheet: every shortcut and what it does, on one card that
//! floats over whatever you are doing. Drawn from the settings each time it
//! opens, so it always says what the keys do now. Esc, a click, or the same
//! shortcut puts it away.

use crate::capsule::pretty;
use rune::tok::{self, TextStyle, radius, space, type_};
use rune::{Color, Cx, El, Key, KeyEvent, Tx, col, el, row, text};
use std::sync::Arc;
use wrat_core::config::Config;
use wrat_core::hotkeys::{self, TakeKey};
use wrat_core::onboard::Combo;

/// One group of shortcuts: its name, a line about when they work, and each
/// shortcut with what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub key: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub rows: Vec<(String, String)>,
}

pub struct Sheet {
    pub groups: Vec<Group>,
    /// "system", "dark" or "light", as the window's theme.
    pub appearance: String,
    /// Put it away.
    pub close: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Sheet {
    fn close(&self) {
        if let Some(close) = &self.close {
            close();
        }
    }
}

/// The global shortcuts, as the Shortcuts page names them, in its order.
pub const GLOBAL: [&str; 9] = [
    "Dictate",
    "Dictate system audio",
    "Dictate mic + system",
    "Edit selection",
    "Search history",
    "Show shortcuts",
    "Take a note",
    "Paste the last take",
    "Start or finish a meeting",
];

fn combo(text: Option<&str>) -> Option<String> {
    text.and_then(Combo::parse).map(|c| pretty(&c))
}

/// Every shortcut as the settings have them now.
pub fn groups(cfg: &Config) -> Vec<Group> {
    let slots = [
        &cfg.hotkey,
        &cfg.hotkey_desktop,
        &cfg.hotkey_both,
        &cfg.hotkey_command,
        &cfg.hotkey_search,
        &cfg.hotkey_sheet,
        &cfg.hotkey_note,
        &cfg.hotkey_paste_last,
        &cfg.hotkey_meeting,
    ];
    let mut global = Vec::new();
    for (i, name) in GLOBAL.iter().enumerate() {
        if let Some(keys) = combo(slots[i].as_deref()) {
            let what = if i == 0 && cfg.push_to_talk() {
                "Dictate, or hold to talk".to_string()
            } else {
                name.to_string()
            };
            global.push((keys, what));
        }
    }
    // Exactly what a take listens for: the clean key only on a key.
    let take: Vec<(String, String)> = hotkeys::take_keys_for(cfg)
        .into_iter()
        .map(|(c, k)| (pretty(&c), take_label(k)))
        .collect();
    let window = vec![
        (
            if cfg!(target_os = "macos") {
                "⌘F"
            } else {
                "Ctrl+F"
            }
            .to_string(),
            "Search history".to_string(),
        ),
        (
            if cfg!(target_os = "macos") {
                "⌘W"
            } else {
                "Ctrl+W"
            }
            .to_string(),
            "Close the window".to_string(),
        ),
        ("?".to_string(), "Show shortcuts".to_string()),
    ];
    let capsule = vec![
        ("Click".to_string(), "Start or stop a take".to_string()),
        ("Drag".to_string(), "Move it anywhere".to_string()),
        ("Drag an edge".to_string(), "Resize it".to_string()),
        (
            "Right-click".to_string(),
            "Discard, next view, more".to_string(),
        ),
    ];
    vec![
        Group {
            key: "global",
            title: "Global",
            about: "anywhere, any time",
            rows: global,
        },
        Group {
            key: "take",
            title: "During a take",
            about: "only while recording",
            rows: take,
        },
        Group {
            key: "window",
            title: "In the window",
            about: "",
            rows: window,
        },
        Group {
            key: "on-capsule",
            title: "On the capsule",
            about: "",
            rows: capsule,
        },
    ]
}

fn take_label(k: TakeKey) -> String {
    k.label().to_string()
}

/// Points. Column width, a row, a group's title, the card's padding and
/// title.
const COLUMN: f32 = 268.0;
const ROW: f32 = 24.0;
const HEAD: f32 = 34.0;
const PAD: f32 = 20.0;
const TITLE: f32 = 40.0;

/// The groups in two columns: global and the window's on the left, a take's
/// and the capsule's on the right.
fn columns(groups: &[Group]) -> [Vec<&Group>; 2] {
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for (i, g) in groups.iter().enumerate() {
        if i % 2 == 0 {
            left.push(g)
        } else {
            right.push(g)
        }
    }
    [left, right]
}

fn tall(groups: &[&Group]) -> f32 {
    groups
        .iter()
        .map(|g| HEAD + g.rows.len().max(1) as f32 * ROW + 10.0)
        .sum()
}

/// Points. The sheet's size for these groups.
pub fn size(groups: &[Group]) -> (f32, f32) {
    let [l, r] = columns(groups);
    (
        2.0 * COLUMN + 3.0 * PAD,
        TITLE + tall(&l).max(tall(&r)) + 2.0 * PAD,
    )
}

/// Esc puts it away.
pub fn on_key(s: &mut Sheet, ev: &KeyEvent, _: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        s.close();
        return true;
    }
    false
}

/// It lost the keys: a click somewhere else. Away it goes.
pub fn on_focus(s: &mut Sheet, focused: bool, _: &mut Tx) {
    if !focused {
        s.close();
    }
}

pub fn view(s: &Sheet, cx: &mut Cx<Sheet>) -> El {
    let dark = match s.appearance.as_str() {
        "dark" => true,
        "light" => false,
        _ => cx.system_dark(),
    };
    let t = tok::theme(dark);
    let hair = 1.0 / cx.env().scale;
    let group = |g: &Group| {
        let mut block = col().key(g.key).gap(0.0).pb(10.0).child(
            row()
                .key("head")
                .h(HEAD)
                .gap(space::S2)
                .center_y()
                .child(text(g.title).font(type_::SECTION).color(t.text))
                .children((!g.about.is_empty()).then(|| {
                    text(g.about)
                        .font(TextStyle::new(11.0, 400.0))
                        .color(t.text_secondary)
                })),
        );
        if g.rows.is_empty() {
            block = block.child(
                row()
                    .key("none")
                    .h(ROW)
                    .center_y()
                    .child(text("None set").font(type_::LABEL).color(t.text_secondary)),
            );
        }
        for (i, (keys, what)) in g.rows.iter().enumerate() {
            block = block.child(
                row()
                    .key(format!("row{i}"))
                    .h(ROW)
                    .gap(space::S3)
                    .center_y()
                    .label(format!("{keys}: {what}"))
                    .child(
                        row()
                            .key("keys")
                            .min_w(46.0)
                            .h(20.0)
                            .px(7.0)
                            .center()
                            .radius(radius::SM)
                            .fill(t.control_track)
                            .border(hair, t.card_border)
                            .child(
                                text(keys.clone())
                                    .font(TextStyle::new(11.5, 600.0))
                                    .color(t.text)
                                    .a11y_hidden(),
                            ),
                    )
                    .child(
                        text(what.clone())
                            .key("what")
                            .font(type_::LABEL)
                            .color(t.text_secondary)
                            .truncate()
                            .grow(1.0)
                            .min_w(0.0)
                            .a11y_hidden(),
                    ),
            );
        }
        block
    };
    let [left, right] = columns(&s.groups);
    let column = |key: &str, groups: Vec<&Group>| {
        let mut c = col().key(key).w(COLUMN);
        for g in groups {
            c = c.child(group(g));
        }
        c
    };
    let card = col()
        .key("sheet")
        .role("dialog")
        .label("Shortcuts")
        .w_full()
        .h_full()
        .padding(PAD)
        .radius(radius::LG + 4.0)
        .fill(t.card.alpha(0.98))
        .border(hair, t.card_border)
        .shadow(
            8.0,
            24.0,
            Color::BLACK.alpha(if dark { 0.45 } else { 0.18 }),
        )
        .on_press(|s: &mut Sheet| s.close())
        .child(
            row()
                .key("title-row")
                .h(TITLE)
                .center_y()
                .child(
                    text("Shortcuts")
                        .key("title")
                        .font(TextStyle::new(17.0, 650.0))
                        .color(t.text)
                        .grow(1.0),
                )
                .child(
                    text("Esc to close")
                        .key("hint")
                        .font(TextStyle::new(11.0, 400.0))
                        .color(t.text_secondary),
                ),
        )
        .child(
            row()
                .key("columns")
                .gap(PAD)
                .child(column("left", left))
                .child(column("right", right)),
        );
    col()
        .key("root")
        .w_full()
        .h_full()
        .child(card)
        .child(el().key("end").a11y_hidden())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wrat_core::config::CleanMode;

    fn shown(groups: &[Group], key: &str) -> Vec<(String, String)> {
        groups
            .iter()
            .find(|g| g.key == key)
            .map(|g| g.rows.clone())
            .unwrap_or_default()
    }

    /// The sheet says what the settings say: changed, it changes.
    #[test]
    fn the_sheet_is_drawn_from_the_bindings() {
        let mut cfg = Config::default();
        cfg.hotkey = Some("ctrl+shift".into());
        cfg.hotkey_sheet = Some("f19".into());
        let g = groups(&cfg);
        assert_eq!(
            g.iter().map(|g| g.key).collect::<Vec<_>>(),
            ["global", "take", "window", "on-capsule"]
        );
        let global = shown(&g, "global");
        assert_eq!(global.len(), 2, "{global:?}");
        assert_eq!(global[0].1, "Dictate, or hold to talk");
        assert_eq!(global[1].1, "Show shortcuts");
        assert!(
            shown(&g, "take").is_empty(),
            "clean always: ctrl+c is not taken"
        );
        cfg.polish.backend = "ollama".into();
        cfg.polish.clean = CleanMode::Key;
        cfg.take_keys.stop = Some("ctrl+enter".into());
        cfg.push_to_talk = Some(false);
        let g = groups(&cfg);
        let take = shown(&g, "take");
        assert_eq!(
            take.iter().map(|(_, w)| w.as_str()).collect::<Vec<_>>(),
            ["Clean this take", "Stop and transcribe"]
        );
        assert_eq!(shown(&g, "global")[0].1, "Dictate");
        assert!(shown(&g, "window").iter().any(|(k, _)| k == "?"));
        // It fits on any display it would come up on.
        let (w, h) = size(&g);
        assert!(w <= 640.0 && h <= 520.0, "{w}x{h}");
    }

    /// Esc, a click and losing the keys each put it away.
    #[test]
    fn esc_a_click_or_a_click_elsewhere_closes_it() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CLOSED: AtomicUsize = AtomicUsize::new(0);
        let mut cfg = Config::default();
        cfg.hotkey = Some("ctrl+shift".into());
        let g = groups(&cfg);
        let size = size(&g);
        let sheet = Sheet {
            groups: g,
            appearance: "dark".into(),
            close: Some(Arc::new(|| {
                CLOSED.fetch_add(1, Ordering::SeqCst);
            })),
        };
        let mut rt = rune::Runtime::new(sheet, view, size, rune::Env::new(true, 2.0));
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        assert!(rt.find("sheet/columns/left/global").is_some());
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(CLOSED.load(Ordering::SeqCst), 1);
        let (x, y) = rt.find("sheet/title-row").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(CLOSED.load(Ordering::SeqCst), 2);
        rt.update(|s, tx| on_focus(s, false, tx));
        assert_eq!(CLOSED.load(Ordering::SeqCst), 3);
    }
}
