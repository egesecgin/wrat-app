//! Meetings: record one, watch it being written down, and the ones that were.

use super::controls::*;
use super::home::notice_card;
use super::*;
use crate::session::{Ask, Recording, SIDE, Waiting, WriteUp};
use std::path::{Path, PathBuf};
use wrat_core::config::Summary;
use wrat_core::live::LiveLine;
use wrat_core::meeting;
use wrat_core::segments::Speaker;

/// Past meetings shown at first, and how many more "Show more" adds.
const PAST: usize = 20;
/// The latest lines that show while a meeting is on. The rest are in the file.
const LINES: usize = 80;

/// A meeting that was, as its file has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Past {
    pub path: PathBuf,
    pub title: String,
    /// "Today 14:05, 32 min".
    pub when: String,
    /// The first line of the summary, else of the transcript.
    pub says: String,
    pub summary: bool,
}

/// What the page has going on.
#[derive(Default)]
pub struct Held {
    pub past: Vec<Past>,
    /// The folder has been read.
    pub known: bool,
    pub more: usize,
    /// A summary being written, for which file.
    pub summing: Option<PathBuf>,
    /// Why there is none.
    pub failed: Option<String>,
    /// "Discard" was pressed: on the meeting being recorded, or on the
    /// unfinished one that began then.
    pub discarding: bool,
    pub dropping: Option<u64>,
}

/// The meetings in the folder. Reads each file: off the window's thread.
fn read_past(cfg: &Config) -> Vec<Past> {
    let now = search::now();
    meeting::list(cfg)
        .into_iter()
        .map(|m| {
            let text = std::fs::read_to_string(&m.path).unwrap_or_default();
            let (length, says, summary) = gist(&text);
            let day = day_of(&m.date, now);
            Past {
                when: match length {
                    Some(length) => format!("{day} {}, {length}", m.time),
                    None => format!("{day} {}", m.time),
                },
                // One without a name of its own is called by its day already.
                title: match m.title.starts_with("Meeting, ") {
                    true => "Meeting".into(),
                    false => m.title,
                },
                path: m.path,
                says,
                summary,
            }
        })
        .collect()
}

/// How long a meeting's file says it was, its first line worth reading, and
/// whether it has a summary.
fn gist(text: &str) -> (Option<String>, String, bool) {
    let length = text
        .lines()
        .take(8)
        .find_map(|l| l.strip_prefix("Length "))
        .and_then(|l| {
            let parts: Vec<u64> = l.trim().split(':').map_while(|p| p.parse().ok()).collect();
            let secs = parts.iter().fold(0, |all, p| all * 60 + p);
            (parts.len() > 1).then(|| minutes(secs))
        });
    let under = |heading: &str| {
        let mut lines = text.lines().skip_while(|l| l.trim_end() != heading);
        lines.next()?;
        Some(
            lines
                .take_while(|l| !l.starts_with("## "))
                .map(plain)
                .find(|l| !l.is_empty())
                .unwrap_or_default(),
        )
    };
    let summary = under("## Summary");
    let has = summary.is_some();
    let says = summary.or_else(|| under("## Transcript"));
    (length, says.unwrap_or_default(), has)
}

/// A Markdown line without its marks, and without who said it when. Empty
/// for a heading.
fn plain(line: &str) -> String {
    let line = line.trim();
    if line.starts_with('#') {
        return String::new();
    }
    let line = line.trim_start_matches(['-', '*', ' ']).replace("**", "");
    for who in ["You ", "Others "] {
        if let Some((at, said)) = line.strip_prefix(who).and_then(|l| l.split_once(' '))
            && at.starts_with(|c: char| c.is_ascii_digit())
            && at.contains(':')
        {
            return said.to_string();
        }
    }
    line
}

/// "32 min", "1 h 4 min", "19 s".
fn minutes(secs: u64) -> String {
    match secs {
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => format!("{} min", s / 60),
        s if s / 60 % 60 == 0 => format!("{} h", s / 3600),
        s => format!("{} h {} min", s / 3600, s / 60 % 60),
    }
}

/// "2026-12-24" as "Today", "Yesterday", "Tue 1 Dec" or "1 Dec 2025".
fn day_of(date: &str, now: u64) -> String {
    let name = |at: u64| {
        let l = search::local(at);
        format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
    };
    // Counted in days from today's noon, which no clock change moves to
    // another day.
    let noon = search::day_start(now, 0) + 12 * 3600;
    (0..800u64)
        .map(|back| noon.saturating_sub(back * 86_400))
        .find(|at| name(*at) == date)
        .map(|at| {
            let said = search::date_time(at, now);
            said.rsplit_once(' ')
                .map_or(said.clone(), |(day, _)| day.to_string())
        })
        .unwrap_or_else(|| date.to_string())
}

/// Where a meeting's sound and words go, as one line.
pub(super) fn where_it_goes(destination: &str) -> String {
    let leg = |what: &str| {
        destination.split(" · ").find_map(|l| {
            let (w, to) = l.split_once(" → ")?;
            (w == what && !to.starts_with("on this")).then(|| to.to_string())
        })
    };
    match (leg("audio"), leg("text")) {
        (None, None) => "Audio and text stay on this Mac".into(),
        (Some(a), None) => format!("Audio goes to {a}"),
        (None, Some(t)) => {
            format!("Audio stays on this Mac. The text goes to {t} for the summary")
        }
        (Some(a), Some(t)) if a == t => format!("Audio and text go to {a}"),
        (Some(a), Some(t)) => {
            format!("Audio goes to {a}. The text goes to {t} for the summary")
        }
    }
}

impl Studio {
    /// Read the folder again.
    pub(super) fn load_meetings(&mut self) {
        let cfg = self.cfg.clone();
        let Some(me) = self.me.clone() else {
            self.held.past = read_past(&cfg);
            self.held.known = true;
            return;
        };
        std::thread::spawn(move || {
            let past = read_past(&cfg);
            me.update(move |s: &mut Studio, _| {
                s.held.past = past;
                s.held.known = true;
            });
        });
    }

    /// Who a summary asked for now would send the transcript to, if anyone.
    fn summary_goes_to(&self) -> Option<String> {
        polish::sends_to(&self.cfg.polish.backend, &self.cfg.polish.base_url)
    }

    fn sum_up(&mut self, path: PathBuf) {
        if self.held.summing.is_some() {
            return;
        }
        let Some(me) = self.me.clone() else { return };
        self.held.summing = Some(path.clone());
        self.held.failed = None;
        let cfg = self.cfg.clone();
        std::thread::spawn(move || {
            let done = meeting::summarise(&path, &cfg);
            me.update(move |s: &mut Studio, _| {
                s.held.summing = None;
                s.held.failed = done.err().map(|why| sentence(&why));
                s.load_meetings();
            });
        });
    }
}

/// With a capital, as a sentence of its own.
pub(super) fn sentence(why: &str) -> String {
    let mut c = why.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

pub(super) fn meetings_page(s: &Studio, p: Ink) -> El {
    let m = &s.status.meetings;
    let failed = match &m.last {
        Some(Err(why)) => Some(sentence(why)),
        Some(Ok(done)) => done.warning.as_deref().map(sentence),
        None => None,
    };
    let mut page = col()
        .key("meetings")
        .gap(20.0)
        .child(heading(p, "Meetings", ""))
        .child(match &m.recording {
            Some(r) => live(s, p, r),
            None => start(s, p),
        })
        .children(m.writing.iter().enumerate().map(|(i, w)| writing(p, i, w)))
        .children(failed.map(|why| banner(p, "meeting-failed", &why, amber(p))))
        .children(
            s.held
                .failed
                .as_ref()
                .map(|why| banner(p, "summary-failed", why, amber(p))),
        )
        .children((!s.note.is_empty()).then(|| note(p, &s.note)));
    if !m.unfinished.is_empty() {
        let rows = m.unfinished.iter().map(|w| unfinished(s, p, w)).collect();
        page = page.child(section(p, "unfinished", "Not written up", rows));
    }
    page.child(past(s, p)).child(settings(s, p))
}

/// The panel is dark in either theme, as the overlay is.
fn dark_panel(p: Ink, key: &str) -> (El, Ink) {
    let on_dark = Ink {
        t: tok::theme(true),
        dark: true,
        ..p
    };
    let panel = col()
        .key(key)
        .w_full()
        .radius(16.0)
        .fill(rune::oklch(0.16, 0.012, 285.0))
        .border(p.hair, Color::WHITE.alpha(0.08));
    (panel, on_dark)
}

fn round_button(
    p: Ink,
    key: &str,
    label: &str,
    (fill, ink): (Color, Color),
    icon: Option<El>,
    f: fn(&mut Studio),
) -> El {
    let narrow = p.w < 480.0;
    row()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .h(if narrow { 36.0 } else { 44.0 })
        .px(if narrow { 15.0 } else { 22.0 })
        .gap(9.0)
        .center()
        .radius(22.0)
        .fill(fill)
        .hover(Color::WHITE.alpha(0.1))
        .press(Color::BLACK.alpha(0.12))
        .on_press(f)
        .children(icon.filter(|_| !narrow))
        .child(
            text(label.to_string())
                .font(TextStyle::new(15.0, 620.0))
                .color(ink),
        )
}

/// Start, when no meeting is on.
fn start(s: &Studio, p: Ink) -> El {
    let (panel, d) = dark_panel(p, "meeting-start");
    let combo = s.cfg.hotkey_meeting.as_deref().and_then(Combo::parse);
    let goes = meeting::destination(&s.cfg);
    let away = goes.contains('→') && !goes.contains("→ on this");
    panel
        .items_center()
        .pt(28.0)
        .pb(24.0)
        .px(24.0)
        .gap(16.0)
        .child(glyph(&icons::PEOPLE, 38.0, d.tint))
        .child(
            text("Records you and everyone on the call, and writes down who said what")
                .key("about")
                .font(TextStyle::new(14.0, 420.0).lh(21.0))
                .color(d.t.text)
                .max_w(400.0)
                .align(rune::Align::Center)
                .wrap(),
        )
        .child(round_button(
            p,
            "start-meeting",
            "Start a meeting",
            (p.accent, p.on_accent),
            None,
            |s: &mut Studio| {
                s.held.discarding = false;
                s.send(Cmd::Meeting(Ask::Start));
            },
        ))
        .children(combo.map(|c| {
            row()
                .key("meeting-keys")
                .h(26.0)
                .gap(8.0)
                .center_y()
                .child(keycaps(d, &c, Cap::Row, false))
                .child(
                    text("in any app")
                        .font(type_::LABEL)
                        .color(d.t.text_secondary),
                )
        }))
        .child(
            row()
                .key("goes")
                .gap(7.0)
                .center_y()
                .child(glyph(
                    if away { &icons::GLOBE } else { &icons::LOCK },
                    14.0,
                    d.t.text_secondary,
                ))
                .child(
                    text(where_it_goes(&goes))
                        .key("goes-to")
                        .font(TextStyle::new(12.5, 450.0).lh(18.0))
                        .color(d.t.text_secondary)
                        .shrink()
                        .wrap(),
                ),
        )
}

/// One side of the meeting: who, what hears them, and how loud they have
/// been.
fn side(p: Ink, key: &str, who: &str, hears: &str, levels: &Pixels) -> El {
    row()
        .key(key)
        .w_full()
        .gap(16.0)
        .center_y()
        .child(
            col()
                .key("who")
                .w(WHO)
                .gap(1.0)
                .child(
                    text(who.to_string())
                        .font(TextStyle::new(14.0, 620.0))
                        .color(p.t.text),
                )
                .child(
                    text(hears.to_string())
                        .key("hears")
                        .font(TextStyle::new(11.5, 400.0))
                        .color(p.t.text_secondary)
                        .truncate(),
                ),
        )
        .child(
            // In a narrow window the older end is cut off, not both.
            el().key("levels")
                .grow(1.0)
                .min_w(0.0)
                .h(SIDE.1)
                .clip_fade(20.0, 0.0, 0.0, 0.0)
                .a11y_hidden()
                .child(
                    el().key("bars")
                        .pin(None, Some(0.0), Some(0.0), None)
                        .size(SIDE.0, SIDE.1)
                        .pixels(levels),
                ),
        )
}

/// Points. The column that says who.
const WHO: f32 = 104.0;

/// The clock, both sides, what is being said, and the ways out.
fn live(s: &Studio, p: Ink, r: &Recording) -> El {
    let (panel, d) = dark_panel(p, "meeting-live");
    let m = &s.status.meetings;
    let quiet = (Color::WHITE.alpha(0.14), Color::WHITE);
    let pause = if r.paused {
        round_button(p, "resume-meeting", "Resume", quiet, None, |s| {
            s.send(Cmd::Meeting(Ask::Resume))
        })
    } else {
        let bars = glyph(&icons::PAUSE, 16.0, Color::WHITE);
        round_button(p, "pause-meeting", "Pause", quiet, Some(bars), |s| {
            s.send(Cmd::Meeting(Ask::Pause))
        })
    };
    let mic = s.cfg.device.as_deref().unwrap_or("Microphone");
    let mut panel = panel
        .px(22.0)
        .py(20.0)
        .gap(18.0)
        .child(
            row()
                .key("meeting-clock")
                .gap(12.0)
                .center_y()
                .child(
                    el().key("dot")
                        .size(10.0, 10.0)
                        .radius(5.0)
                        .fill(if r.paused { d.t.control_off } else { red(d) }),
                )
                .child(
                    // It gets the room of what is written here.
                    text(match r.seconds {
                        0..600 => "0:00",
                        600..3600 => "00:00",
                        3600..36000 => "0:00:00",
                        _ => "00:00:00",
                    })
                    .key("clock")
                    .live_text(&m.meters.clock)
                    .font(
                        TextStyle::new(if p.w < 480.0 { 28.0 } else { 38.0 }, 600.0)
                            .features("'tnum' 1"),
                    )
                    .color(d.t.text.alpha(if r.paused { 0.6 } else { 1.0 })),
                )
                .children(r.paused.then(|| {
                    text("Paused")
                        .key("paused")
                        .font(type_::BODY)
                        .color(d.t.text_secondary)
                }))
                .child(el().key("gap").grow(1.0))
                .child(pause)
                .child(round_button(
                    p,
                    "finish-meeting",
                    "Finish",
                    (red(d), Color::WHITE),
                    None,
                    |s| s.send(Cmd::Meeting(Ask::Finish)),
                )),
        )
        .children(
            r.problem
                .as_ref()
                .map(|why| banner(d, "meeting-problem", why, amber(d))),
        )
        .child(side(d, "you", "You", mic, &m.meters.sides[0]))
        .child(side(
            d,
            "others",
            "Others",
            "System audio",
            &m.meters.sides[1],
        ));
    if r.listening {
        panel = panel.child(said(d, &m.lines.said));
    }
    panel.child(if s.held.discarding {
        row()
            .key("discard-ask")
            .min_h(30.0)
            .gap(space::S2)
            .center_y()
            .child(
                text("Delete this recording?")
                    .key("discard-says")
                    .font(type_::BODY)
                    .color(d.t.text)
                    .grow(1.0),
            )
            .child(danger_button(
                d,
                "discard-yes",
                "Delete",
                |s: &mut Studio| {
                    s.held.discarding = false;
                    s.send(Cmd::Meeting(Ask::Discard));
                },
            ))
            .child(button(d, "discard-no", "Keep", |s: &mut Studio| {
                s.held.discarding = false
            }))
    } else {
        row()
            .key("meeting-foot")
            .min_h(30.0)
            .gap(space::S2)
            .center_y()
            .child(
                text("The file is written when you finish")
                    .key("later")
                    .font(type_::LABEL)
                    .color(d.t.text_secondary)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(button(d, "discard-meeting", "Discard", |s: &mut Studio| {
                s.held.discarding = true
            }))
    })
}

/// The latest of what has been said, following along at the bottom.
fn said(p: Ink, lines: &[LiveLine]) -> El {
    let from = lines.len().saturating_sub(LINES);
    let mut list = col().key("lines").w_full().gap(6.0).py(10.0);
    let mut before = None;
    for (i, line) in lines.iter().enumerate().skip(from) {
        // Said once for a run of lines by the same side.
        let who = (before != Some(line.speaker)).then_some(match line.speaker {
            Speaker::You => "You",
            Speaker::Others => "Others",
        });
        before = Some(line.speaker);
        list = list.child(
            row()
                .key(format!("line{i}"))
                .w_full()
                .gap(16.0)
                .child(
                    text(who.unwrap_or_default())
                        .key("who")
                        .font(TextStyle::new(12.0, 600.0).lh(19.0))
                        .color(p.t.text_secondary)
                        .w(WHO - 14.0),
                )
                .child(
                    text(line.text.clone())
                        .key("words")
                        .font(TextStyle::new(13.5, 420.0).lh(19.0))
                        .color(p.t.text.alpha(if line.settled { 1.0 } else { 0.6 }))
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                ),
        );
    }
    let empty = lines.is_empty();
    col()
        .key("said")
        .role("log")
        .label("What is being said")
        .w_full()
        .h(152.0)
        .radius(radius::LG)
        .fill(Color::WHITE.alpha(0.05))
        .px(14.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .children((!empty).then_some(list))
        .children(empty.then(|| {
            row().key("nothing").w_full().h(152.0).center().child(
                text("What is said shows here")
                    .key("empty")
                    .font(type_::BODY)
                    .color(p.t.text_secondary),
            )
        }))
}

/// A meeting being written up.
fn writing(p: Ink, i: usize, w: &WriteUp) -> El {
    let (says, done) = if w.summarising {
        ("Writing the summary", 1.0)
    } else {
        ("Writing down the meeting", w.percent as f32 / 100.0)
    };
    card(p, &format!("writing{i}"))
        .padding(14.0)
        .gap(10.0)
        .child(
            row()
                .key("writing-row")
                .gap(space::S3)
                .center_y()
                .child(glyph(&icons::PEN, 18.0, p.tint))
                .child(
                    text(says)
                        .key("writing-says")
                        .font(type_::TITLE)
                        .color(p.t.text)
                        .grow(1.0),
                )
                .children((!w.summarising).then(|| {
                    text(format!("{}%", w.percent))
                        .key("percent")
                        .font(type_::LABEL)
                        .color(p.t.text_secondary)
                })),
        )
        .child(progress(p, says, done))
}

/// Audio that was never written up: do it now, or delete it.
fn unfinished(s: &Studio, p: Ink, w: &Waiting) -> El {
    let started = w.started;
    let asked = s.held.dropping == Some(started);
    let actions = row().key("actions").gap(space::S2).center_y();
    setting(
        p,
        &format!("waiting{started}"),
        &search::date_time(started, search::now()),
        &if asked {
            "Delete this recording?".to_string()
        } else {
            minutes(w.seconds as u64)
        },
        if asked {
            actions
                .child(danger_button(p, "drop-yes", "Delete", |s: &mut Studio| {
                    if let Some(at) = s.held.dropping.take() {
                        s.send(Cmd::Meeting(Ask::DiscardUnfinished(at)));
                    }
                }))
                .child(button(p, "drop-no", "Keep", |s: &mut Studio| {
                    s.held.dropping = None
                }))
        } else {
            actions
                .child(button_tx(
                    p,
                    "write-up",
                    "Write it up",
                    move |s: &mut Studio, _: &mut Tx| {
                        s.send(Cmd::Meeting(Ask::FinishUnfinished(started)))
                    },
                ))
                .child(icon_button(
                    p,
                    "drop",
                    &icons::CROSS,
                    "Delete the recording",
                    move |s: &mut Studio, _: &mut Tx| s.held.dropping = Some(started),
                ))
        },
        None,
    )
}

/// The meetings that were.
fn past(s: &Studio, p: Ink) -> El {
    let all = &s.held.past;
    if all.is_empty() {
        let words = if s.held.known {
            "Finished meetings show here"
        } else {
            ""
        };
        return col().key("past").h(90.0).center().child(
            text(words)
                .key("empty")
                .font(type_::BODY)
                .color(p.t.text_secondary),
        );
    }
    let shown = PAST + s.held.more;
    let rows = all
        .iter()
        .take(shown)
        .enumerate()
        .map(|(i, m)| past_row(s, p, i, m))
        .collect();
    col()
        .key("past")
        .gap(10.0)
        .child(section(p, "past-list", "Past meetings", rows))
        .children((all.len() > shown).then(|| {
            row()
                .key("more-row")
                .gap(space::S2)
                .center_y()
                .child(button(p, "more-past", "Show more", |s: &mut Studio| {
                    s.held.more += PAST
                }))
                .child(
                    text(format!("{shown} of {}", thousands(all.len())))
                        .font(type_::LABEL)
                        .color(p.t.text_secondary),
                )
        }))
}

/// A press opens the file. New ones stand out until the next meeting.
fn past_row(s: &Studio, p: Ink, i: usize, m: &Past) -> El {
    let t = p.t;
    let new = matches!(&s.status.meetings.last, Some(Ok(done)) if done.path == m.path);
    let summing = s.held.summing.as_ref() == Some(&m.path);
    let can = !s.cfg.polish.backend.is_empty() && !m.summary;
    let (open, show, sum) = (m.path.clone(), m.path.clone(), m.path.clone());
    // Over the end of the words, which have the whole row the rest of the
    // time.
    let mut actions = row()
        .key("actions")
        .pin(None, Some(4.0), Some(8.0), Some(4.0))
        .pl(10.0)
        .gap(4.0)
        .center_y()
        .radius(radius::MD)
        .fill(if new || summing {
            t.card
        } else {
            // Only seen under the pointer, on the row's tint.
            t.card.mix(t.text, if p.dark { 0.016 } else { 0.06 })
        })
        .group_opacity(if new || summing { 1.0 } else { 0.0 }, 1.0);
    if summing {
        actions = actions.child(quiet_button(p, "summing", "Writing the summary…"));
    } else if can {
        let label = match s.summary_goes_to() {
            Some(to) => format!("Write a summary with {to}"),
            None => "Write a summary".into(),
        };
        actions = actions.child(small_button(p, "sum-up", &label, move |s: &mut Studio| {
            s.sum_up(sum.clone())
        }));
    }
    actions = actions.child(icon_button(
        p,
        "reveal",
        &icons::FOLDER,
        "Show in Finder",
        move |_: &mut Studio, _: &mut Tx| reveal(&show),
    ));
    row()
        .key(format!("meeting{i}"))
        .role("button")
        .label(format!("Open {}, {}", m.title, m.when))
        .focusable(true)
        .hover_group()
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(14.0)
        .center_y()
        .radius(radius::MD)
        .hover(t.hover)
        .on_press(move |s: &mut Studio| {
            if open.exists() {
                open_path(&open);
            } else {
                s.note = "That file is no longer there".into();
                s.load_meetings();
            }
        })
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .key("top")
                        .gap(10.0)
                        .center_y()
                        .child(
                            text(m.title.clone())
                                .key("name")
                                .font(TextStyle::new(13.5, 620.0))
                                .color(t.text)
                                .single_line()
                                .truncate()
                                .shrink(),
                        )
                        .child(
                            text(m.when.clone())
                                .key("when")
                                .font(TextStyle::new(12.0, 400.0))
                                .color(t.text_secondary)
                                .single_line(),
                        )
                        .children(new.then(|| pill("new", "New", green(p)))),
                )
                .children((!m.says.is_empty()).then(|| {
                    text(m.says.clone())
                        .key("says")
                        .font(TextStyle::new(12.5, 400.0).lh(18.0))
                        .color(t.text_secondary)
                        .single_line()
                        .truncate()
                })),
        )
        .child(actions)
}

/// The summary, and where the files go.
fn settings(s: &Studio, p: Ink) -> El {
    let backend = &s.cfg.polish.backend;
    let to = s.summary_goes_to();
    let when = s.cfg.meetings.summary;
    let says = match (&to, when) {
        _ if backend.is_empty() => "Needs a rewrite, set up under Post-processing".to_string(),
        (_, Summary::Off) => "Only when asked for".into(),
        (None, _) => format!("Written by {}", polish::backend_label(backend)),
        (Some(to), Summary::Local) => format!("Only when asked for: {to} is online"),
        (Some(to), Summary::Always) => format!("The text goes to {to}"),
    };
    let dir = match s.cfg.meetings.dir.trim() {
        "" => wrat_core::config::Meetings::default().dir,
        set => set.to_string(),
    };
    let rows = vec![
        setting(
            p,
            "meeting-summary",
            "Write a summary",
            &says,
            segmented(
                p,
                "summary-when",
                &[
                    ("local", "On this Mac"),
                    ("always", "Always"),
                    ("off", "Off"),
                ],
                match when {
                    Summary::Local => "local",
                    Summary::Always => "always",
                    Summary::Off => "off",
                },
                |s, v| {
                    s.cfg.meetings.summary = match v {
                        "always" => Summary::Always,
                        "off" => Summary::Off,
                        _ => Summary::Local,
                    };
                    s.changed();
                },
            ),
            None,
        ),
        setting(
            p,
            "meeting-folder",
            "Folder",
            &dir,
            button_tx(p, "meeting-dir", "Change", |_: &mut Studio, tx: &mut Tx| {
                let options = rune::FileDialogOptions {
                    title: "Folder for meetings".into(),
                    ..Default::default()
                };
                tx.open_folder(options, |s: &mut Studio, picked, _| match picked {
                    Ok(Some(dir)) => {
                        s.cfg.meetings.dir = tilde(&dir);
                        s.changed();
                        s.load_meetings();
                    }
                    Ok(None) => {}
                    Err(e) => s.note = e.to_string(),
                });
            }),
            None,
        ),
    ];
    fold(
        s,
        p,
        "meeting-files",
        "Summary and folder",
        &format!(
            "{}, {dir}",
            match when {
                _ if backend.is_empty() => "No summary",
                Summary::Off => "Summary when asked for",
                Summary::Local if to.is_some() => "Summary when asked for",
                _ => "With a summary",
            }
        ),
        rows,
    )
}

/// Open a file in the app it belongs to. A scripted run only says so.
pub(super) fn open_path(path: &Path) {
    if crate::session::scripted() {
        return eprintln!("open: {}", path.display());
    }
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = wrat_core::child::spawn_detached(std::process::Command::new(cmd).arg(path));
}

/// Show a file in Finder. A scripted run only says so.
pub(super) fn reveal(path: &Path) {
    if crate::session::scripted() {
        return eprintln!("reveal: {}", path.display());
    }
    history::reveal(path);
}

/// Another heading for a notice with things to press, in the same place.
pub(super) fn retry_card(p: Ink, words: &str) -> El {
    notice_card(
        p,
        "retry",
        words,
        vec![primary_button(p, "try-again", "Try again", |s| {
            s.send(Cmd::Retry)
        })],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meetings_file_says_what_it_was() {
        let bare = "# Meeting, 4 December 2026, 14:05\n\nLength 32:10\n\n## Transcript\n\n**You** 0:00 Good morning.\n";
        assert_eq!(
            gist(bare),
            (Some("32 min".into()), "Good morning.".into(), false)
        );
        let full = "# Release planning\n\nLength 1:04:00\n\n## Summary\n\n### Decided\n\n- **Publish** on Monday\n\n## Transcript\n\n**Others** 0:00 Hello.\n";
        assert_eq!(
            gist(full),
            (Some("1 h 4 min".into()), "Publish on Monday".into(), true)
        );
        assert_eq!(gist(""), (None, String::new(), false));
        // Someone else's sentence that starts with a name is left alone.
        assert_eq!(plain("You are late"), "You are late");
    }

    #[test]
    fn days_are_named_from_today() {
        let now = search::now();
        let name = |back: u64| {
            let l = search::local(search::day_start(now, 0) + 43_200 - back * 86_400);
            format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
        };
        assert_eq!(day_of(&name(0), now), "Today");
        assert_eq!(day_of(&name(1), now), "Yesterday");
        assert_eq!(day_of("1999-01-02", now), "1999-01-02");
    }

    #[test]
    fn where_a_meeting_goes_is_said_in_words() {
        assert_eq!(
            where_it_goes("on this Mac"),
            "Audio and text stay on this Mac"
        );
        assert_eq!(where_it_goes("audio → Groq"), "Audio goes to Groq");
        assert_eq!(
            where_it_goes("text → OpenRouter"),
            "Audio stays on this Mac. The text goes to OpenRouter for the summary"
        );
        assert_eq!(
            where_it_goes("audio → Groq · text → Groq"),
            "Audio and text go to Groq"
        );
    }
}
