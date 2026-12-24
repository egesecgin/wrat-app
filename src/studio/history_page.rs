//! History: search everything you have said, by day, and how long the sound
//! of it is kept.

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
    let open = s.unfolded.contains(&"recordings");
    col()
        .key("history")
        .gap(14.0)
        .child(
            row()
                .key("history-top")
                .center_y()
                .child(
                    el().key("heading-box")
                        .grow(1.0)
                        .child(heading(p, "History", "")),
                )
                .child(
                    button(
                        p,
                        "recordings-toggle",
                        if open { "Close" } else { "Recordings" },
                        |s: &mut Studio| s.fold("recordings"),
                    )
                    .expanded(open),
                ),
        )
        .children(open.then(|| recordings_card(s, p)))
        .child(find_box(s, p))
        .child(filters(s, p))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(results(s, p))
}

/// What is kept of the sound, put away until it is asked for.
fn recordings_card(s: &Studio, p: Ink) -> El {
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
    section_bare(
        p,
        "recordings",
        vec![
            setting(
                p,
                "keep",
                "Keep the sound of each take",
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
                "For",
                &format!(
                    "{} {}, {}",
                    thousands(files),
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
                            "{gone} recordings older than {} days removed",
                            s.cfg.keep_days
                        );
                    }
                }),
                None,
            ),
            setting(
                p,
                "folder",
                "Folder",
                &tilde(&history::recordings_dir()),
                button(p, "open-folder", "Show in Finder", |_: &mut Studio| {
                    open_recordings()
                }),
                None,
            ),
        ],
    )
}

/// The search field.
fn find_box(s: &Studio, p: Ink) -> El {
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
    row()
        .key("find-box")
        .label("Search history")
        .h(38.0)
        .px(12.0)
        .gap(10.0)
        .radius(radius::LG)
        .fill(t.card)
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
        .child(glyph(&icons::SEARCH, 16.0, t.text_secondary))
        .child(field)
        .children(
            Combo::parse(if cfg!(target_os = "macos") {
                "cmd+f"
            } else {
                "ctrl+f"
            })
            .filter(|_| !s.find.focused)
            .map(|c| keycaps(p, &c, Cap::Small, false)),
        )
}

/// When, where from, and how many there are.
fn filters(s: &Studio, p: Ink) -> El {
    let t = p.t;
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
    let searching = !s.query.is_empty() || s.when != "all" || s.origin.is_some();
    let n = s.hits.ids.len();
    let count = match (searching, n) {
        (_, 0) => String::new(),
        (true, 1) => "1 match".into(),
        (true, n) => format!("{} matches", thousands(n)),
        (false, 1) => "1 take".into(),
        (false, n) => format!("{} takes", thousands(n)),
    };
    filters.child(el().key("filters-fill").grow(1.0)).child(
        text(count)
            .key("count")
            .font(type_::LABEL)
            .color(t.text_secondary),
    )
}

/// What the search finds, newest first, under the day each was said.
fn results(s: &Studio, p: Ink) -> El {
    let t = p.t;
    let n = s.hits.ids.len();
    let empty = if s.index.is_empty() {
        Some("Nothing dictated yet")
    } else if n == 0 {
        Some("No matches")
    } else {
        None
    };
    if let Some(words) = empty {
        return col()
            .key("results")
            .h(180.0)
            .center()
            .gap(10.0)
            .child(glyph(&icons::CLOCK, 26.0, t.text_secondary.alpha(0.6)))
            .child(
                text(words)
                    .key("empty")
                    .font(type_::BODY)
                    .color(t.text_secondary),
            );
    }
    let now = search::now();
    let mut list = col().key("results").gap(18.0);
    let mut day = String::new();
    let mut group: Option<El> = None;
    for (row_at, &id) in s.hits.ids.iter().take(s.show).enumerate() {
        let Some(entry) = s.index.get(id) else {
            continue;
        };
        let (on, _) = day_and_clock(entry.timestamp, now);
        if on != day {
            list = list.children(group.take());
            group = Some(
                col()
                    .key(format!("day{row_at}"))
                    .role("group")
                    .label(on.clone())
                    .gap(1.0)
                    .child(
                        text(on.clone())
                            .key("day")
                            .font(TextStyle::new(12.5, 620.0))
                            .color(t.text_secondary)
                            .px(10.0)
                            .pb(4.0),
                    ),
            );
            day = on;
        }
        group = group.map(|g| g.child(result(s, p, row_at, id, entry, now)));
    }
    list = list.children(group);
    if n > s.show {
        let more = (n - s.show).min(PAGE);
        list = list.child(
            row()
                .key("more-row")
                .px(10.0)
                .gap(space::S2)
                .center_y()
                .child(button(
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
    list
}

/// "Today" and "14:32".
fn day_and_clock(timestamp: u64, now: u64) -> (String, String) {
    let said = search::date_time(timestamp, now);
    match said.rsplit_once(' ') {
        Some((day, clock)) => (day.to_string(), clock.to_string()),
        None => (said, String::new()),
    }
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
    let has_raw = entry.raw.is_some();
    let body = s.entry_text(entry);
    let long = body.chars().count() > LONG || body.lines().count() > 3;
    let (_, clock) = day_and_clock(entry.timestamp, now);
    let mut actions = row()
        .key("actions")
        .pin(None, Some(5.0), Some(6.0), None)
        .px(2.0)
        .gap(1.0)
        .center_y()
        .radius(radius::MD)
        .fill(t.card)
        .border(p.hair, t.card_border)
        .shadow(1.0, 4.0, t.shadow)
        // There for the pointer, for the row the arrow keys are on, and for
        // whoever tabs into it.
        .group_opacity(if selected && s.picking { 1.0 } else { 0.0 }, 1.0);
    if has_raw {
        actions = actions.child(small_button(
            p,
            "raw",
            if s.show_raw { "Clean" } else { "Raw" },
            |s: &mut Studio| s.toggle_raw(),
        ));
    }
    let again = format!("again{id}");
    let anchor = again.clone();
    actions = actions.child(icon_button(
        p,
        &again,
        &icons::PEN,
        "Rewrite as…",
        move |s: &mut Studio, tx: &mut Tx| {
            if let Some(entry) = s.index.get(id).cloned() {
                super::rewrite::open_menu(s, tx, entry, anchor.clone());
            }
        },
    ));
    if let Some(audio) = entry.audio.clone() {
        actions = actions.child(icon_button(
            p,
            "reveal",
            &icons::FOLDER,
            "Show in Finder",
            move |s: &mut Studio, _: &mut Tx| {
                let path = std::path::PathBuf::from(&audio);
                if path.exists() {
                    super::meetings_page::reveal(&path);
                } else {
                    s.note = format!("{} is no longer there", wrat_core::media::file_name(&path));
                }
            },
        ));
    }
    actions = actions.child(icon_button(
        p,
        "copy",
        &icons::COPY,
        "Copy",
        move |s: &mut Studio, _: &mut Tx| {
            s.selected = row_at;
            s.copy_entry(id);
        },
    ));
    let source = entry.source_file().map(|name| {
        row()
            .key("source")
            .gap(5.0)
            .center_y()
            .child(glyph(&icons::FILE, 12.0, t.text_secondary))
            .child(
                text(name)
                    .key("source-name")
                    .font(TextStyle::new(11.5, 450.0))
                    .color(t.text_secondary)
                    .truncate(),
            )
    });
    let expand = long.then(|| {
        row()
            .key("expand")
            .role("button")
            .label(if expanded { "Show less" } else { "Show all" })
            .expanded(expanded)
            .focusable(true)
            .h(20.0)
            .gap(4.0)
            .center_y()
            .self_start()
            .radius(radius::SM)
            .on_press(move |s: &mut Studio| {
                if let Some(at) = s.expanded.iter().position(|e| *e == id) {
                    s.expanded.remove(at);
                } else {
                    s.expanded.push(id);
                }
            })
            .child(
                text(if expanded { "Show less" } else { "Show all" })
                    .font(TextStyle::new(11.5, 550.0))
                    .color(p.tint),
            )
    });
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
        .font(TextStyle::new(13.5, 400.0).lh(20.0))
        .color(t.text)
        .wrap_anywhere()
        .spans(spans);
    if long && !expanded {
        words = words.max_lines(3);
    }
    row()
        .key(format!("entry{row_at}"))
        .role("button")
        .label(format!("Copy, {clock}"))
        .checked(selected)
        .focusable(true)
        .hover_group()
        .w_full()
        .px(10.0)
        .py(9.0)
        .gap(14.0)
        .radius(radius::MD)
        .fill(if selected && s.picking {
            p.accent.alpha(if p.dark { 0.15 } else { 0.1 })
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .on_press(move |s: &mut Studio| {
            s.selected = row_at;
            s.copy_entry(id);
        })
        .child(
            col().key("when").w(48.0).pt(1.0).child(
                text(if copied { "Copied".to_string() } else { clock })
                    .key("clock")
                    .font(TextStyle::new(12.0, 500.0).lh(18.0).features("'tnum' 1"))
                    .color(if copied { green(p) } else { t.text_secondary }),
            ),
        )
        .child(
            col()
                .key("body")
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .children(source)
                .child(words)
                .children(expand)
                .children(super::rewrite::under(s, p, entry)),
        )
        .child(actions)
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
    fn days_and_times_come_apart() {
        let now = search::now();
        assert_eq!(day_and_clock(now, now).0, "Today");
        assert_eq!(
            day_and_clock(search::day_start(now, 1) + 60, now).0,
            "Yesterday"
        );
        assert_eq!(
            day_and_clock(search::day_start(now, 1) + 60, now).1,
            "00:01"
        );
    }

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
