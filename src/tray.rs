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

const ITEMS: [(&str, &str, Pick); 11] = [
    ("toggle", "Start or stop dictation", Pick::Toggle),
    ("system", "Record system audio", Pick::System),
    ("both", "Record mic + system audio", Pick::Both),
    ("file", "Transcribe a file…", Pick::File),
    ("open", "Open wrat", Pick::Open),
    ("search", "Search history…", Pick::Search),
    ("shortcuts", "Show shortcuts", Pick::Shortcuts),
    ("recordings", "Open recordings folder", Pick::Recordings),
    ("display", "Switch capsule / display", Pick::Display),
    ("update", "Check for updates…", Pick::Update),
    ("quit", "Quit wrat", Pick::Quit),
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
const SEPARATE: [usize; 3] = [3, 4, 9];

fn pick(id: &str) -> Option<Pick> {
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
pub fn icon(px: usize, inks: [[f32; 3]; 4]) -> Vec<u8> {
    let mut c = Canvas::new(px, px);
    let u = px as f32 / 36.0;
    for (i, share) in crate::icon::BARS.into_iter().enumerate() {
        let tall = (32.0 * share / 2.0).round() * 2.0;
        let x = (2.0 + i as f32 * 9.0) * u;
        let y = (36.0 - tall) / 2.0 * u;
        c.bar(x, y, x + 5.0 * u, y + tall * u, 2.5 * u, 1.0, |_| inks[i]);
    }
    c.into_rgba()
}

/// The menu-bar icon's inks: the palette's four marks, or black for the
/// template.
pub fn inks(colors: Option<[[u8; 3]; 4]>) -> [[f32; 3]; 4] {
    match colors {
        Some(c) => c.map(|c| c.map(|v| v as f32 / 255.0)),
        None => [[0.0; 3]; 4],
    }
}

/// The menu-bar item, alive for as long as this is.
pub struct Tray {
    _item: Box<dyn std::any::Any>,
    #[cfg(target_os = "macos")]
    toggle: tray_icon::menu::MenuItem,
    #[cfg(target_os = "macos")]
    item: tray_icon::TrayIcon,
    #[cfg(target_os = "macos")]
    update: Option<tray_icon::menu::MenuItem>,
    #[cfg(target_os = "macos")]
    styles: Vec<(&'static str, tray_icon::menu::CheckMenuItem)>,
}

/// The updates item's title: the newer version, once there is one.
fn update_title(newer: Option<&str>) -> String {
    match newer {
        Some(v) => format!("Update to {v}…"),
        None => "Check for updates…".to_string(),
    }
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

    /// A newer version was found (or not): the updates item says so.
    pub fn set_update(&self, newer: Option<&str>) {
        #[cfg(target_os = "macos")]
        if let Some(item) = &self.update {
            item.set_text(update_title(newer));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = update_title(newer);
    }

    /// The icon in the palette's colours (`Some`), or the plain template
    /// macOS tints (`None`). Main thread only.
    pub fn set_colors(&self, colors: Option<[[u8; 3]; 4]>) {
        #[cfg(target_os = "macos")]
        if let Ok(icon) = tray_icon::Icon::from_rgba(icon(36, inks(colors)), 36, 36) {
            let _ = self
                .item
                .set_icon_with_as_template(Some(icon), colors.is_none());
        }
        #[cfg(not(target_os = "macos"))]
        let _ = colors;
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
    let (mut toggle, mut update) = (None, None);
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
        } else if *id == "display" {
            let sub = Submenu::with_id("style", "Rewrite style", true);
            for &(sid, label, style_id) in &STYLE_ITEMS {
                let check = CheckMenuItem::with_id(sid, label, true, style_id == "clean", None);
                sub.append(&check).map_err(|e| e.to_string())?;
                styles.push((style_id, check));
            }
            menu.append(&sub).map_err(|e| e.to_string())?;
        } else if *id == "update" {
            update = Some(item);
        }
    }
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if let Some(p) = pick(event.id.0.as_str()) {
            on(p);
        }
    }));
    let icon = Icon::from_rgba(icon(36, inks(None)), 36, 36).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("wrat")
        .with_icon(icon)
        .with_icon_as_template(true)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(Tray {
        _item: Box::new(()),
        toggle: toggle.ok_or("the menu has no first item")?,
        update,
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
        TrayIcon::rgba(32, 32, icon(32, [[1.0; 3]; 4])),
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
    fn style_menu_items_map_to_rewrite_styles() {
        for &(id, _, style) in &STYLE_ITEMS {
            assert_eq!(pick(id), Some(Pick::Style(style)));
            assert!(has_item(id));
        }
        assert_eq!(STYLE_ITEMS.len(), 6);
    }
}
