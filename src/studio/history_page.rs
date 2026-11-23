//! History: every transcript, and how long recordings are kept.

use super::*;
use super::controls::*;

pub(super) fn history_page(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let mut list = col().key("entries").gap(space::S2);
    if s.history.is_empty() {
        list = list.child(text("Nothing yet. Your transcripts will collect here.").font(type_::BODY).color(t.text_secondary));
    }
    // The newest hundred: history is for "what did I say this morning", and a
    // year of takes as one flat list helps nobody.
    for (i, entry) in s.history.iter().take(100).enumerate() {
        let text_owned = entry.text.clone();
        let copied = s.copied == Some(i);
        let from = entry.source_file();
        let about = match &from {
            Some(name) => format!("{}  ·  from {name}", engine::label(&entry.engine)),
            None => engine::label(&entry.engine).to_string(),
        };
        let mut right = row().key("right").gap(space::S2).center_y().child(
            text(if copied { "Copied".to_string() } else { about }).font(type_::LABEL).color(if copied { p.accent } else { t.text_secondary }).truncate(),
        );
        if let Some(audio) = entry.audio.clone() {
            right = right.child(small_button(p, "reveal", "Show in Finder", move |s: &mut Studio| {
                let path = std::path::PathBuf::from(&audio);
                if path.exists() {
                    history::reveal(&path);
                } else {
                    s.note = format!("{} is no longer there", wrat_core::media::file_name(&path));
                }
            }));
        }
        list = list.child(
            col()
                .key(format!("entry{i}"))
                .role("button")
                .label("Copy this transcript")
                .focusable(true)
                .padding(12.0)
                .gap(5.0)
                .radius(radius::LG)
                .fill(t.card)
                .border(p.hair, if copied { p.accent } else { t.card_border })
                .hover(t.hover)
                .on_press(move |s: &mut Studio| {
                    if wrat_core::clipboard::copy(&text_owned).is_ok() {
                        s.copied = Some(i);
                    }
                })
                .child(
                    row()
                        .key("meta")
                        .justify_between()
                        .center_y()
                        .gap(space::S3)
                        .child(text(when(entry.timestamp)).font(type_::LABEL).color(t.text_secondary))
                        .child(right),
                )
                .child(text(entry.text.clone()).key("text").font(TextStyle::new(13.0, 400.0).lh(19.0)).color(t.text).wrap().max_lines(3)),
        );
    }
    let (bytes, files) = s.usage;
    // Whatever it is set to shows, even a number of days set elsewhere.
    let days = s.cfg.keep_days;
    let (keep, custom) = (if days == 0 { "forever".to_string() } else { days.to_string() }, format!("{days} days"));
    let mut keep_options = vec![("7", "7 days"), ("30", "30 days"), ("forever", "Forever")];
    if days != 0 && days != 7 && days != 30 {
        keep_options.insert(if days < 30 { 1 } else { 2 }, (keep.as_str(), custom.as_str()));
    }
    col()
        .key("history")
        .gap(16.0)
        .child(heading(p, "History", ""))
        .child(section(
            p,
            "recordings",
            "Recordings and settings",
            vec![
                setting(p, "keep", "Keep recordings", "", toggle(p, s.cfg.keep_recordings), Some(|s: &mut Studio| {
                    s.cfg.keep_recordings = !s.cfg.keep_recordings;
                    s.changed();
                })),
                setting(p, "keep-for", "Keep them for", &format!("{files} {}, {}", if files == 1 { "file" } else { "files" }, size(bytes)), segmented(p, "keep-for", &keep_options, &keep, |s, v| {
                    s.cfg.keep_days = v.parse().unwrap_or(0);
                    s.changed();
                    if s.cfg.keep_days > 0 {
                        let gone = history::prune_recordings(s.cfg.keep_days);
                        s.usage = history::recordings_usage();
                        s.note = format!("Removed {gone} recordings older than {} days", s.cfg.keep_days);
                    }
                }), None),
                setting(p, "folder", "Recordings folder", &tilde(&history::recordings_dir()), button(p, "open-folder", "Open recordings folder", |_: &mut Studio| open_recordings()), None),
                setting(p, "settings-file", "Settings file", &Config::path().map(|p| tilde(&p)).unwrap_or_default(), button(p, "open-settings", "Open settings file", |s: &mut Studio| open_settings(&mut s.cfg)), None),
            ],
        ))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(list)
}

/// A path with the home folder written as ~.
pub(super) fn tilde(path: &std::path::Path) -> String {
    match dirs_home().and_then(|home| path.strip_prefix(home).ok().map(|rest| format!("~/{}", rest.display()))) {
        Some(short) => short,
        None => path.display().to_string(),
    }
}

fn dirs_home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(std::path::PathBuf::from)
}

pub(super) fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.0} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{} KB", b >> 10),
    }
}

/// "just now", "12 min ago", "3 h ago", "4 days ago".
pub(super) fn when(timestamp: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    match now.saturating_sub(timestamp) {
        s if s < 60 => "just now".to_string(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} h ago", s / 3600),
        s if s < 2 * 86_400 => "yesterday".to_string(),
        s => format!("{} days ago", s / 86_400),
    }
}
