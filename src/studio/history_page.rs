//! History: search everything you have said, and how long recordings are kept.

use super::controls::*;
use super::*;
use rune::Span;
use wrat_core::search::{self, Origin};

/// Results shown at first, and how many more each "Show more" adds: enough
/// to scroll through, few enough that a keystroke never waits on drawing
/// thousands of rows.
pub(super) const PAGE: usize = 40;

/// The time chips: id, title.
const WHEN: [(&str, &str); 4] = [
    ("today", "Today"),
    ("7", "7 days"),
    ("30", "30 days"),
    ("all", "All"),
];
const ORIGIN: [(Origin, &str, &str); 2] = [
    (Origin::Spoken, "spoken", "Spoken"),
    (Origin::File, "files", "Files"),
];

/// Longer than this (or with more lines) a transcript folds to three lines
/// and can be opened.
const LONG: usize = 260;

pub(super) fn history_page(s: &Studio, p: Ink) -> El {
    let (bytes, files) = s.usage;
    // Whatever it is set to shows, even a number of days set elsewhere.
    let days = s.cfg.keep_days;
    let (keep, custom) = (
        if days == 0 {
            "forever".to_string()
        } else {
            days.to_string()
        },
        format!("{days} days"),
    );
    let mut keep_options = vec![("7", "7 days"), ("30", "30 days"), ("forever", "Forever")];
    if days != 0 && days != 7 && days != 30 {
        keep_options.insert(
            if days < 30 { 1 } else { 2 },
            (keep.as_str(), custom.as_str()),
        );
    }
    col()
        .key("history")
        .gap(16.0)
        .child(heading(p, "History", ""))
        .child(search_card(s, p))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(
            p,
            "recordings",
            "Recordings and settings",
            vec![
                setting(
                    p,
                    "keep",
                    "Keep recordings",
                    "",
                    toggle(p, s.cfg.keep_recordings),
                    Some(|s: &mut Studio| {
                        s.cfg.keep_recordings = !s.cfg.keep_recordings;
                        s.changed();
                    }),
                ),
                setting(
                    p,
                    "keep-for",
                    "Keep them for",
                    &format!(
                        "{files} {}, {}",
                        if files == 1 { "file" } else { "files" },
                        size(bytes)
                    ),
                    segmented(p, "keep-for", &keep_options, &keep, |s, v| {
                        s.cfg.keep_days = v.parse().unwrap_or(0);
                        s.changed();
                        if s.cfg.keep_days > 0 {
                            let gone = history::prune_recordings(s.cfg.keep_days);
                            s.usage = history::recordings_usage();
                            s.note = format!(
                                "Removed {gone} recordings older than {} days",
                                s.cfg.keep_days
                            );
                        }
                    }),
                    None,
                ),
                setting(
                    p,
                    "folder",
                    "Recordings folder",
                    &tilde(&history::recordings_dir()),
                    button(
                        p,
                        "open-folder",
                        "Open recordings folder",
                        |_: &mut Studio| open_recordings(),
                    ),
                    None,
                ),
                setting(
                    p,
                    "settings-file",
                    "Settings file",
                    &Config::path().map(|p| tilde(&p)).unwrap_or_default(),
                    button(
                        p,
                        "open-settings",
                        "Open settings file",
                        |s: &mut Studio| open_settings(&mut s.cfg),
                    ),
                    None,
                ),
            ],
        ))
}

/// The field, the filters and what they find, in one card.
fn search_card(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let field = text_input(&s.find, type_::BODY)
        .key("find")
        .label("Search history")
        .grow(1.0)
        .min_w(0.0)
        .placeholder("Search what you said", t.text_secondary.alpha(0.6))
        .single_line()
        .color(t.text)
        .caret(t.text, p.accent.alpha(0.3))
        .on_edit(|s: &mut Studio| &mut s.find)
        .on_input_change(|s: &mut Studio, _: &mut Tx| s.research())
        .on_input_key(|s: &mut Studio, ev: &KeyEvent, tx: &mut Tx| s.search_key(ev, tx))
        .on_submit(|s: &mut Studio, _: &mut Tx| s.copy_selected());
    let shortcut = if cfg!(target_os = "macos") {
        "⌘F"
    } else {
        "Ctrl+F"
    };
    let field = row()
        .key("find-box")
        .label("Search history")
        .h(32.0)
        .px(10.0)
        .gap(8.0)
        .radius(radius::MD)
        .fill(t.bg)
        .border(
            p.hair,
            if s.find.focused {
                p.accent
            } else {
                t.card_border
            },
        )
        .center_y()
        .on_press_tx(|_: &mut Studio, tx: &mut Tx| tx.focus("find", false))
        .child(
            text("⌕")
                .font(TextStyle::new(15.0, 500.0))
                .color(t.text_secondary)
                .a11y_hidden(),
        )
        .child(field)
        .child(
            text(shortcut)
                .key("find-hint")
                .font(type_::LABEL)
                .color(t.text_secondary.alpha(0.7))
                .a11y_hidden(),
        );

    let mut filters = row().key("filters").gap(6.0).center_y().flex_wrap();
    for (id, title) in WHEN {
        filters = filters.child(
            filter_chip(p, &format!("when-{id}"), title, s.when == id).on_press(
                move |s: &mut Studio| {
                    s.when = id;
                    s.research();
                },
            ),
        );
    }
    filters = filters.child(el().key("filters-gap").w(8.0).a11y_hidden());
    for (origin, id, title) in ORIGIN {
        filters = filters.child(
            filter_chip(p, &format!("origin-{id}"), title, s.origin == Some(origin)).on_press(
                move |s: &mut Studio| {
                    s.origin = if s.origin == Some(origin) {
                        None
                    } else {
                        Some(origin)
                    };
                    s.research();
                },
            ),
        );
    }
    if s.status.raw.is_some() {
        filters = filters.child(
            filter_chip(
                p,
                "toggle-raw",
                if s.show_raw { "Raw (u)" } else { "Cleaned (u)" },
                s.show_raw,
            )
            .on_press(|s: &mut Studio| s.toggle_raw()),
        );
    }
    let searching = !s.query.is_empty() || s.when != "all" || s.origin.is_some();
    let n = s.hits.ids.len();
    let count = match (searching, n) {
        (_, 0) => String::new(),
        (true, 1) => "1 match".into(),
        (true, n) => format!("{} matches", thousands(n)),
        (false, 1) => "1 entry".into(),
        (false, n) => format!("{} entries", thousands(n)),
    };
    filters = filters.child(el().key("filters-fill").grow(1.0)).child(
        text(count)
            .key("count")
            .font(type_::LABEL)
            .color(t.text_secondary),
    );

    let mut card = card(p, "search")
        .padding(space::S3)
        .gap(10.0)
        .child(field)
        .child(filters);
    let empty = if s.index.is_empty() {
        Some("No transcripts yet")
    } else if n == 0 {
        Some("No matches")
    } else {
        None
    };
    if let Some(words) = empty {
        card = card.child(
            text(words)
                .key("empty")
                .font(type_::BODY)
                .color(t.text_secondary)
                .py(space::S2)
                .ml(2.0),
        );
        return card;
    }
    let mut list = col().key("results").gap(2.0);
    let now = search::now();
    for (row_at, &id) in s.hits.ids.iter().take(s.show).enumerate() {
        if let Some(entry) = s.index.get(id) {
            list = list.child(result(s, p, row_at, id, entry, now));
        }
    }
    card = card.child(list);
    if n > s.show {
        let more = (n - s.show).min(PAGE);
        card = card.child(
            row()
                .key("more-row")
                .gap(space::S2)
                .center_y()
                .child(small_button(
                    p,
                    "more",
                    &format!("Show {more} more"),
                    |s: &mut Studio| s.show += PAGE,
                ))
                .child(
                    text(format!("{} of {}", thousands(s.show), thousands(n)))
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                ),
        );
    }
    card
}

/// A filter, on or off.
fn filter_chip(p: Ink, key: &str, title: &'static str, on: bool) -> El {
    row()
        .key(key)
        .role("radio")
        .label(title)
        .checked(on)
        .focusable(true)
        .h(24.0)
        .px(10.0)
        .center()
        .radius(12.0)
        .fill(if on { p.accent } else { p.t.control_track })
        .hover(if on { Color::TRANSPARENT } else { p.t.hover })
        .child(text(title).font(TextStyle::new(11.5, 550.0)).color(if on {
            p.on_accent
        } else {
            p.t.text
        }))
}

/// One entry found: when and where from, its words with the matches
/// marked, and what can be done with it.
fn result(s: &Studio, p: Ink, row_at: usize, id: u32, entry: &history::Entry, now: u64) -> El {
    let t = p.t;
    let selected = row_at == s.selected;
    let copied = s.copied == Some(id);
    let expanded = s.expanded.contains(&id);
    let has_raw = s.entry_raw(entry).is_some();
    let body = s.entry_text(entry);
    let long = body.chars().count() > LONG || body.lines().count() > 3;
    let from = match entry.source_file() {
        Some(name) => format!("from {name}"),
        None => "Spoken".to_string(),
    };
    let mut actions = row().key("actions").gap(6.0).center_y();
    if has_raw {
        actions = actions.child(small_button(
            p,
            "raw",
            if s.show_raw { "Cleaned" } else { "Raw" },
            |s: &mut Studio| s.toggle_raw(),
        ));
    }
    if long {
        actions = actions.child(small_button(
            p,
            "expand",
            if expanded { "Less" } else { "More" },
            move |s: &mut Studio| {
                if let Some(at) = s.expanded.iter().position(|e| *e == id) {
                    s.expanded.remove(at);
                } else {
                    s.expanded.push(id);
                }
            },
        ));
    }
    actions = actions.child(small_button(
        p,
        "copy",
        if copied { "Copied" } else { "Copy" },
        move |s: &mut Studio| {
            s.selected = row_at;
            s.copy_entry(id);
        },
    ));
    if let Some(audio) = entry.audio.clone() {
        actions = actions.child(small_button(
            p,
            "reveal",
            "Show in Finder",
            move |s: &mut Studio| {
                let path = std::path::PathBuf::from(&audio);
                if path.exists() {
                    history::reveal(&path);
                } else {
                    s.note = format!("{} is no longer there", wrat_core::media::file_name(&path));
                }
            },
        ));
    }
    let marks = s.query.highlights(body);
    let (shown, marks) = if long && !expanded {
        excerpt(body, marks)
    } else {
        (body.to_string(), marks)
    };
    let spans: Vec<Span> = marks
        .iter()
        .map(|r| {
            Span::new(r.start, r.end)
                .weight(680.0)
                .bg(p.accent.alpha(if p.dark { 0.34 } else { 0.22 }), 1.5)
        })
        .collect();
    let mut words = text(shown)
        .key("text")
        .font(TextStyle::new(13.0, 400.0).lh(19.0))
        .color(t.text)
        .wrap()
        .spans(spans);
    if long && !expanded {
        words = words.max_lines(3);
    }
    col()
        .key(format!("entry{row_at}"))
        .role("button")
        .label("Copy this transcript")
        .checked(selected)
        .focusable(true)
        .px(10.0)
        .py(9.0)
        .gap(5.0)
        .radius(radius::MD)
        .fill(if selected {
            p.accent.alpha(if p.dark { 0.14 } else { 0.09 })
        } else {
            Color::TRANSPARENT
        })
        .border(p.hair, if copied { p.accent } else { Color::TRANSPARENT })
        .hover(t.hover)
        .on_press(move |s: &mut Studio| {
            s.selected = row_at;
            s.copy_entry(id);
        })
        .child(
            row()
                .key("meta")
                .justify_between()
                .center_y()
                .gap(space::S3)
                .child(
                    text(format!(
                        "{}  ·  {from}",
                        search::date_time(entry.timestamp, now)
                    ))
                    .key("when")
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .truncate(),
                )
                .child(actions),
        )
        .child(words)
}

/// A long transcript folded to three lines would hide a match further in:
/// start a little before the first one instead, and move the marks along.
fn excerpt(
    text: &str,
    marks: Vec<std::ops::Range<usize>>,
) -> (String, Vec<std::ops::Range<usize>>) {
    let Some(first) = marks.first().map(|r| r.start) else {
        return (text.to_string(), marks);
    };
    if first < 140 {
        return (text.to_string(), marks);
    }
    // Some words of what came before, from the start of a word.
    let mut from = first.saturating_sub(70);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    if let Some(space) = text[from..first].find(char::is_whitespace) {
        from += space + 1;
    }
    let lead = "…";
    let shown = format!("{lead}{}", &text[from..]);
    let shift = |at: usize| at - from + lead.len();
    let marks = marks
        .into_iter()
        .filter(|r| r.start >= from)
        .map(|r| shift(r.start)..shift(r.end))
        .collect();
    (shown, marks)
}

/// 12,345.
pub(super) fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A path with the home folder written as ~.
pub(super) fn tilde(path: &std::path::Path) -> String {
    match dirs_home().and_then(|home| {
        path.strip_prefix(home)
            .ok()
            .map(|rest| format!("~/{}", rest.display()))
    }) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_deep_in_a_long_transcript_is_brought_into_view() {
        let text = format!("{} the budget is late", "words ".repeat(60));
        let marks = wrat_core::search::Query::parse("budget").highlights(&text);
        let (shown, moved) = excerpt(&text, marks);
        assert!(shown.starts_with('…') && shown.len() < text.len());
        assert_eq!(&shown[moved[0].clone()], "budget");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(830), "830");
    }
}
