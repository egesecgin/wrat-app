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
    Recordings,
    Display,
    Update,
    Quit,
}

const ITEMS: [(&str, &str, Pick); 10] = [
    ("toggle", "Start or stop dictation", Pick::Toggle),
    ("system", "Record system audio", Pick::System),
    ("both", "Record mic + system audio", Pick::Both),
    ("file", "Transcribe a file…", Pick::File),
    ("open", "Open wrat", Pick::Open),
    ("search", "Search history…", Pick::Search),
    ("recordings", "Open recordings folder", Pick::Recordings),
    ("display", "Switch capsule / display", Pick::Display),
    ("update", "Check for updates…", Pick::Update),
    ("quit", "Quit wrat", Pick::Quit),
];

/// A line goes above these items.
const SEPARATE: [usize; 3] = [3, 4, 8];

fn pick(id: &str) -> Option<Pick> {
    ITEMS.iter().find(|(i, ..)| *i == id).map(|(.., p)| *p)
}

/// The menu has an item with this id.
#[cfg(test)]
pub fn has_item(id: &str) -> bool {
    pick(id).is_some()
}

/// wrat's mark, the icon's five bars, as straight-alpha RGBA. Black with
/// alpha: macOS tints a template image itself for light and dark menu bars.
fn icon(px: usize, ink: [f32; 3]) -> Vec<u8> {
    let mut c = Canvas::new(px, px);
    let u = px as f32 / 18.0;
    for (i, share) in crate::icon::BARS.into_iter().enumerate() {
        let tall = 14.0 * share;
        let x = (2.0 + i as f32 * 3.0) * u;
        let y = (18.0 - tall) / 2.0 * u;
        c.bar(x, y, x + 2.0 * u, y + tall * u, 1.0 * u, 1.0, |_| ink);
    }
    c.into_rgba()
}

/// The menu-bar item, alive for as long as this is.
pub struct Tray {
    _item: Box<dyn std::any::Any>,
    #[cfg(target_os = "macos")]
    toggle: tray_icon::menu::MenuItem,
    #[cfg(target_os = "macos")]
    update: Option<tray_icon::menu::MenuItem>,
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
    if hint.is_empty() { title.to_string() } else { format!("{title}   {hint}") }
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
}

/// Put the item in the menu bar. Call on the main thread, once the event loop
/// runs; keep what it returns alive for as long as the item should stay.
#[cfg(target_os = "macos")]
pub fn install(hint: &str, on: impl Fn(Pick) + Send + Sync + 'static) -> Result<Tray, String> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIconBuilder};
    let menu = Menu::new();
    let (mut toggle, mut update) = (None, None);
    for (i, (id, title, _)) in ITEMS.iter().enumerate() {
        if SEPARATE.contains(&i) {
            menu.append(&PredefinedMenuItem::separator()).map_err(|e| e.to_string())?;
        }
        let title = if i == 0 { toggle_title(hint) } else { title.to_string() };
        let item = MenuItem::with_id(*id, title, true, None);
        menu.append(&item).map_err(|e| e.to_string())?;
        if i == 0 {
            toggle = Some(item);
        } else if *id == "update" {
            update = Some(item);
        }
    }
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if let Some(p) = pick(event.id.0.as_str()) {
            on(p);
        }
    }));
    let icon = Icon::from_rgba(icon(36, [0.0, 0.0, 0.0]), 36, 36).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("wrat")
        .with_icon(icon)
        .with_icon_as_template(true)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(Tray { _item: Box::new(tray), toggle: toggle.ok_or("the menu has no first item")?, update })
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
    }
    let spec = TraySpec::new("dev.wrat.desk", "wrat", TrayIcon::rgba(32, 32, icon(32, [1.0, 1.0, 1.0]))).tooltip("wrat").menu(menu);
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
    Ok(Tray { _item: Box::new(tray) })
}
