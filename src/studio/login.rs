//! Opening at login: a launch agent that opens the app, there or not.

use std::path::PathBuf;

const LABEL: &str = "dev.wrat.desk.login";

fn plist() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("HOME")?)
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist")),
    )
}

pub fn on() -> bool {
    plist().is_some_and(|p| p.exists())
}

/// The .app this binary runs from, if it runs from one.
pub fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(PathBuf::from)
}

/// The app as the login item names it.
fn escaped(app: &std::path::Path) -> String {
    app.to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
}

/// The login item opens the app where it was when it was switched on.
/// If the app has moved since, point the item at where it is now.
pub fn follow() {
    let (Some(path), Some(app)) = (plist(), bundle()) else {
        return;
    };
    let Ok(body) = std::fs::read_to_string(&path) else {
        return;
    };
    if !body.contains(&format!("<string>{}</string>", escaped(&app)))
        && let Err(e) = set(true)
    {
        eprintln!("wrat: could not update the login item ({e})");
    }
}

pub fn set(on: bool) -> Result<(), String> {
    let path = plist().ok_or("No home folder to put the login item in")?;
    if !on {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let app = bundle().ok_or("Open at login needs wrat to run as an app")?;
    let app = escaped(&app);
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{LABEL}</string>\n  <key>ProgramArguments</key>\n  <array><string>/usr/bin/open</string><string>-g</string><string>{app}</string></array>\n  <key>RunAtLoad</key><true/>\n</dict>\n</plist>\n"
    );
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, body).map_err(|e| e.to_string())
}
