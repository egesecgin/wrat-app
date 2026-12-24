//! The menu-bar item (macOS), tray icon (Windows, Linux): where wrat lives
//! when nothing is showing. One click away from a take, the main window, and
//! quitting.

use crate::viz::Canvas;

/// What the menu can ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Toggle,
    System,
    Both,
    Note,
    PasteLast,
    Meeting,
    File,
    Open,
    Search,
    Shortcuts,
    Recordings,
    Display,
    Style(&'static str),
    Update,
    Quit,
}

const ITEMS: [(&str, &str, Pick); 14] = [
    ("toggle", "Start or stop dictation", Pick::Toggle),
    ("system", "Dictate system audio", Pick::System),
    ("both", "Dictate mic + system", Pick::Both),
    ("note", "Take a note", Pick::Note),
    ("paste-last", "Paste the last take", Pick::PasteLast),
    ("meeting", meeting_title(false), Pick::Meeting),
    ("file", "Transcribe a file…", Pick::File),
    ("open", "Open Wrat", Pick::Open),
    ("search", "Search history…", Pick::Search),
    ("shortcuts", "Show shortcuts", Pick::Shortcuts),
    ("recordings", "Show recordings in Finder", Pick::Recordings),
    (
        "display",
        "Switch between capsule and display",
        Pick::Display,
    ),
    ("update", "Check for updates…", Pick::Update),
    ("quit", "Quit Wrat", Pick::Quit),
];

/// Rewrite styles offered in the menu-bar submenu: (menu id, label, config id).
pub const STYLE_ITEMS: [(&str, &str, &str); 6] = [
    ("style:clean", "Clean", "clean"),
    ("style:casual", "Casual", "casual"),
    ("style:formal", "Formal", "formal"),
    ("style:email", "Email", "email"),
    ("style:notes", "Notes", "notes"),
    ("style:code", "Code", "code"),
];

/// A line goes above these items.
const SEPARATE: [usize; 4] = [3, 6, 7, 12];

/// The item at the very top while a newer version is out.
const NEWER: &str = "newer";

fn pick(id: &str) -> Option<Pick> {
    if id == NEWER {
        return Some(Pick::Update);
    }
    if let Some((.., p)) = ITEMS.iter().find(|(i, ..)| *i == id) {
        return Some(*p);
    }
    STYLE_ITEMS
        .iter()
        .find(|(i, ..)| *i == id)
        .map(|(_, _, style)| Pick::Style(style))
}

/// The menu has an item with this id.
#[cfg(test)]
pub fn has_item(id: &str) -> bool {
    pick(id).is_some()
}

/// wrat's mark, the icon's four bars, as straight-alpha RGBA, `px` square
/// (18 pt: 36 px on a Retina menu bar). Drawn on a 36 grid where every edge
/// lands on a pixel: bars 5 wide, 4 apart. `inks` colours each bar; one ink
/// in black with alpha makes a template image, which macOS tints itself for
/// light and dark menu bars.
///
/// `dot`: a newer version is out, and a dot in the corner says so.
pub fn icon(px: usize, inks: [[f32; 3]; 4], dot: bool) -> Vec<u8> {
    let mut c = Canvas::new(px, px);
    let u = px as f32 / 36.0;
    for (i, share) in crate::icon::BARS.into_iter().enumerate() {
        let tall = (32.0 * share / 2.0).round() * 2.0;
        let x = (2.0 + i as f32 * 9.0) * u;
        let y = (36.0 - tall) / 2.0 * u;
        c.bar(x, y, x + 5.0 * u, y + tall * u, 2.5 * u, 1.0, |_| inks[i]);
    }
    let mut rgba = c.into_rgba();
    if dot {
        // Cut a gap around it first, or it runs into the last bar.
        let (cx, cy) = (30.0 * u, 6.0 * u);
        for y in 0..px {
            for x in 0..px {
                let away = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                let cover = |r: f32| (r * u - away + 0.5).clamp(0.0, 1.0);
                let at = (y * px + x) * 4;
                let left = rgba[at + 3] as f32 * (1.0 - cover(8.5));
                let full = 255.0 * cover(5.5);
                if full > left {
                    for (k, ink) in inks[3].iter().enumerate() {
                        rgba[at + k] = (ink * 255.0) as u8;
                    }
                }
                rgba[at + 3] = left.max(full) as u8;
            }
        }
    }
    rgba
}

/// The menu-bar icon's inks: the palette's four marks, or black for the
/// template.
pub fn inks(colors: Option<[[u8; 3]; 4]>) -> [[f32; 3]; 4] {
    match colors {
        Some(c) => c.map(|c| c.map(|v| v as f32 / 255.0)),
        None => [[0.0; 3]; 4],
    }
}

/// The meeting item's title, by whether one is being recorded.
const fn meeting_title(on: bool) -> &'static str {
    if on {
        "Finish the meeting"
    } else {
        "Start a meeting"
    }
}

/// The menu-bar item, alive for as long as this is.
pub struct Tray {
    _item: Box<dyn std::any::Any>,
    #[cfg(target_os = "macos")]
    toggle: tray_icon::menu::MenuItem,
    #[cfg(target_os = "macos")]
    meeting: tray_icon::menu::MenuItem,
    #[cfg(target_os = "macos")]
    item: tray_icon::TrayIcon,
    #[cfg(target_os = "macos")]
    menu: tray_icon::menu::Menu,
    /// The item and the line under it at the top of the menu while a newer
    /// version is out.
    #[cfg(target_os = "macos")]
    newer: std::cell::RefCell<
        Option<(
            tray_icon::menu::MenuItem,
            tray_icon::menu::PredefinedMenuItem,
        )>,
    >,
    /// The icon's colours as last set.
    #[cfg(target_os = "macos")]
    colors: std::cell::Cell<Option<[[u8; 3]; 4]>>,
    #[cfg(target_os = "macos")]
    styles: Vec<(&'static str, tray_icon::menu::CheckMenuItem)>,
}

/// The top item's title while a newer version is out.
fn newer_title(version: &str) -> String {
    format!("Wrat {version} is out…")
}

/// The first item's title, with the main shortcut beside it.
fn toggle_title(hint: &str) -> String {
    let title = ITEMS[0].1;
    if hint.is_empty() {
        title.to_string()
    } else {
        format!("{title}   {hint}")
    }
}

impl Tray {
    /// The main shortcut changed: say the new one. Main thread only.
    pub fn set_hint(&self, hint: &str) {
        #[cfg(target_os = "macos")]
        self.toggle.set_text(toggle_title(hint));
        #[cfg(not(target_os = "macos"))]
        let _ = hint;
    }

    /// A meeting began, or is over. Main thread only.
    pub fn set_meeting(&self, on: bool) {
        #[cfg(target_os = "macos")]
        self.meeting.set_text(meeting_title(on));
        #[cfg(not(target_os = "macos"))]
        let _ = meeting_title(on);
    }

    /// A newer version is out (or not): an item at the top of the menu, and
    /// a dot on the icon. Main thread only.
    pub fn set_update(&self, newer: Option<&str>) {
        #[cfg(target_os = "macos")]
        {
            use tray_icon::menu::{MenuItem, PredefinedMenuItem};
            let mut have = self.newer.borrow_mut();
            match (newer, have.as_ref()) {
                (Some(v), Some((item, _))) => item.set_text(newer_title(v)),
                (Some(v), None) => {
                    let item = MenuItem::with_id(NEWER, newer_title(v), true, None);
                    let line = PredefinedMenuItem::separator();
                    if self.menu.insert_items(&[&item, &line], 0).is_ok() {
                        *have = Some((item, line));
                    }
                }
                (None, Some((item, line))) => {
                    let _ = self.menu.remove(item);
                    let _ = self.menu.remove(line);
                    *have = None;
                }
                (None, None) => return,
            }
            drop(have);
            self.draw();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = newer.map(newer_title);
    }

    /// The icon in the palette's colours (`Some`), or the plain template
    /// macOS tints (`None`). Main thread only.
    pub fn set_colors(&self, colors: Option<[[u8; 3]; 4]>) {
        #[cfg(target_os = "macos")]
        {
            self.colors.set(colors);
            self.draw();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = colors;
    }

    #[cfg(target_os = "macos")]
    fn draw(&self) {
        let colors = self.colors.get();
        let rgba = icon(36, inks(colors), self.newer.borrow().is_some());
        if let Ok(icon) = tray_icon::Icon::from_rgba(rgba, 36, 36) {
            let _ = self
                .item
                .set_icon_with_as_template(Some(icon), colors.is_none());
        }
    }

    /// Mark the active rewrite style in the submenu. Main thread only.
    pub fn set_style(&self, active: &str) {
        let current = if active.is_empty() { "clean" } else { active };
        #[cfg(target_os = "macos")]
        for (id, item) in &self.styles {
            item.set_checked(*id == current);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = current;
    }
}

/// Put the item in the menu bar. Call on the main thread, once the event loop
/// runs; keep what it returns alive for as long as the item should stay.
#[cfg(target_os = "macos")]
pub fn install(hint: &str, on: impl Fn(Pick) + Send + Sync + 'static) -> Result<Tray, String> {
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
    use tray_icon::{Icon, TrayIconBuilder};
    let menu = Menu::new();
    let mut toggle = None;
    let mut meeting = None;
    let mut styles = Vec::with_capacity(STYLE_ITEMS.len());
    for (i, (id, title, _)) in ITEMS.iter().enumerate() {
        if SEPARATE.contains(&i) {
            menu.append(&PredefinedMenuItem::separator())
                .map_err(|e| e.to_string())?;
        }
        let title = if i == 0 {
            toggle_title(hint)
        } else {
            title.to_string()
        };
        let item = MenuItem::with_id(*id, title, true, None);
        menu.append(&item).map_err(|e| e.to_string())?;
        if i == 0 {
            toggle = Some(item);
        } else if *id == "meeting" {
            meeting = Some(item);
        } else if *id == "display" {
            let sub = Submenu::with_id("style", "Rewrite style", true);
            for &(sid, label, style_id) in &STYLE_ITEMS {
                let check = CheckMenuItem::with_id(sid, label, true, style_id == "clean", None);
                sub.append(&check).map_err(|e| e.to_string())?;
                styles.push((style_id, check));
            }
            menu.append(&sub).map_err(|e| e.to_string())?;
        }
    }
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if let Some(p) = pick(event.id.0.as_str()) {
            on(p);
        }
    }));
    let icon = Icon::from_rgba(icon(36, inks(None), false), 36, 36).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu.clone()))
        .with_tooltip("Wrat")
        .with_icon(icon)
        .with_icon_as_template(true)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(Tray {
        _item: Box::new(()),
        toggle: toggle.ok_or("the menu has no first item")?,
        meeting: meeting.ok_or("the menu has no meeting item")?,
        menu,
        newer: Default::default(),
        colors: Default::default(),
        styles,
        item: tray,
    })
}

/// Windows and Linux: Rune's own tray. A click opens wrat, the menu does the
/// rest. (Written against Rune's API and type-checked only; macOS is where
/// this app has actually been run. Its menu is fixed, so no shortcut hint.)
#[cfg(not(target_os = "macos"))]
pub fn install(_hint: &str, on: impl Fn(Pick) + Send + Sync + 'static) -> Result<Tray, String> {
    use rune::tray::{Tray as RuneTray, TrayEvent, TrayIcon, TrayItem, TraySpec};
    let mut menu = Vec::new();
    for (i, (id, title, _)) in ITEMS.iter().enumerate() {
        if SEPARATE.contains(&i) {
            menu.push(TrayItem::Separator);
        }
        menu.push(TrayItem::action(*id, *title));
        if *id == "display" {
            for &(sid, label, _) in &STYLE_ITEMS {
                menu.push(TrayItem::action(sid, format!("Style: {label}")));
            }
        }
    }
    let spec = TraySpec::new(
        "dev.wrat.desk",
        "wrat",
        TrayIcon::rgba(32, 32, icon(32, [[1.0; 3]; 4], false)),
    )
    .tooltip("wrat")
    .menu(menu);
    let tray = RuneTray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => on(Pick::Open),
        TrayEvent::Menu(id) => {
            if let Some(p) = pick(&id) {
                on(p);
            }
        }
        _ => {}
    })
    .map_err(|e| e.to_string())?;
    Ok(Tray {
        _item: Box::new(tray),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_version_puts_a_dot_on_the_icon() {
        let (plain, marked) = (icon(36, inks(None), false), icon(36, inks(None), true));
        let alpha = |rgba: &[u8], x: usize, y: usize| rgba[(y * 36 + x) * 4 + 3];
        assert_eq!(alpha(&marked, 30, 6), 255, "the dot");
        assert_eq!(alpha(&marked, 23, 6), 0, "and room around it");
        assert_eq!(
            alpha(&plain, 13, 18),
            alpha(&marked, 13, 18),
            "the bars stay"
        );
        assert_eq!(pick(NEWER), Some(Pick::Update));
    }

    #[test]
    fn notes_meetings_and_the_last_take_are_on_the_menu() {
        assert_eq!(pick("note"), Some(Pick::Note));
        assert_eq!(pick("paste-last"), Some(Pick::PasteLast));
        assert_eq!(pick("meeting"), Some(Pick::Meeting));
        assert_eq!(meeting_title(false), "Start a meeting");
        assert_eq!(meeting_title(true), "Finish the meeting");
        // A line goes above the first of a group.
        for (at, id) in SEPARATE.iter().zip(["note", "file", "open", "update"]) {
            assert_eq!(ITEMS[*at].0, id);
        }
    }

    #[test]
    fn style_menu_items_map_to_rewrite_styles() {
        for &(id, _, style) in &STYLE_ITEMS {
            assert_eq!(pick(id), Some(Pick::Style(style)));
            assert!(has_item(id));
        }
        assert_eq!(STYLE_ITEMS.len(), 6);
    }
}
