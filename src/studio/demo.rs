//! Pages and rows for what core is still learning to do: meetings, spoken
//! commands, notes and subtitles. Laid out on made-up content and reachable
//! only from the preview specs: a real window never sets `Studio::later`.

use super::controls::*;
use super::*;

/// The made-up state a preview asked for, by the spec's tab: `meetings`,
/// `meeting` (one being recorded), `notes`, `commands` (on Shortcuts), `file` (one just transcribed).
/// False for any other.
pub fn dress(s: &mut Studio, tab: &str) -> bool {
    s.tab = match tab {
        "meetings" | "meeting" => Tab::Meetings,
        "notes" => Tab::Notes,
        "commands" => Tab::Shortcuts,
        "file" => Tab::Home,
        _ => return false,
    };
    s.later = Some(tab.to_string());
    true
}

/// The last touches on a made-up window: a setup step in the state asked
/// for (`denied`, `allowed`, `heard`, `pressed`, `said`), the display in
/// place of the capsule (`stage`), and the pictures
/// a real window draws when it needs them.
pub fn finish(s: &mut Studio, state: &str) {
    if s.setup.is_some() {
        s.access = match state {
            "" | "ask" => (State::NotAsked, false),
            "denied" => (State::Denied, false),
            _ => (State::Allowed, true),
        };
        s.heard = state == "heard";
        s.practised = state == "pressed";
        s.pressed = s.practised.then(std::time::Instant::now);
        if state != "said" {
            s.status.last = None;
            s.status.raw = None;
        }
    } else {
        s.access = (State::Allowed, state != "denied");
        if state == "stage" {
            s.cfg.desk.mode = "stage".into();
        }
    }
    s.draw_thumbs();
    s.still_sample();
}

/// The pages' entries in the sidebar, after History.
pub(super) const LATER: [Nav; 2] = [
    (Tab::Meetings, "meetings", "Meetings", &icons::PEOPLE),
    (Tab::Notes, "notes", "Notes", &icons::BUBBLE),
];

/// How loud a made-up voice was over the last seconds, 0 to 1.
fn loudness(i: usize, voice: f32) -> f32 {
    let t = i as f32 * 0.31 + voice * 7.0;
    let phrase = ((t * 0.42 + voice * 2.2).sin() * 1.6).clamp(0.0, 1.0);
    let syllable = 0.55 + 0.45 * (t * 2.7).sin() * (t * 1.3 + 1.0).cos();
    (phrase * syllable).clamp(0.05, 1.0)
}

/// One side of a meeting: who, and how loud they have been.
fn side(p: Ink, key: &str, who: &str, hears: &str, voice: f32, tint: Color) -> El {
    let mut bars = row()
        .key("bars")
        .grow(1.0)
        .min_w(0.0)
        .h(34.0)
        .center_y()
        .justify_between()
        .a11y_hidden();
    let n = if p.w > 560.0 { 64 } else { 36 };
    for i in 0..n {
        let h = 3.0 + 31.0 * loudness(i, voice);
        bars = bars.child(
            el().key(format!("b{i}"))
                .size(3.0, h)
                .radius(1.5)
                .fill(tint.alpha(0.35 + 0.65 * i as f32 / n as f32)),
        );
    }
    row()
        .key(key)
        .w_full()
        .gap(16.0)
        .center_y()
        .child(
            col()
                .key("who")
                .w(104.0)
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
        .child(bars)
}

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

fn round_button(p: Ink, key: &str, label: &str, fill: Color, ink: Color, icon: Option<El>) -> El {
    let narrow = p.w < 480.0;
    row()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .h(if narrow { 36.0 } else { 46.0 })
        .px(if narrow { 15.0 } else { 24.0 })
        .gap(10.0)
        .center()
        .radius(23.0)
        .fill(fill)
        .hover(Color::WHITE.alpha(0.1))
        .press(Color::BLACK.alpha(0.12))
        .on_press(|_: &mut Studio| {})
        .children(icon.filter(|_| !narrow))
        .child(
            text(label.to_string())
                .font(TextStyle::new(15.0, 620.0))
                .color(ink),
        )
}

/// Start, when no meeting is on.
fn meeting_start(p: Ink) -> El {
    let (panel, d) = dark_panel(p, "meeting-start");
    let combo = Combo::parse("ctrl+alt+m");
    panel
        .items_center()
        .pt(34.0)
        .pb(26.0)
        .px(24.0)
        .gap(18.0)
        .child(glyph(&icons::PEOPLE, 40.0, d.accent))
        .child(
            text("Records you and everyone on the call, and writes down who said what.")
                .key("about")
                .font(TextStyle::new(14.0, 420.0).lh(21.0))
                .color(d.t.text_secondary)
                .max_w(380.0)
                .align(rune::Align::Center)
                .wrap(),
        )
        .child(round_button(
            p,
            "start-meeting",
            "Start a meeting",
            d.accent,
            d.on_accent,
            None,
        ))
        .child(
            row()
                .key("meeting-keys")
                .h(26.0)
                .gap(8.0)
                .center_y()
                .children(combo.map(|c| keycaps(d, &c, Cap::Row, false)))
                .child(
                    text("in any app")
                        .font(type_::LABEL)
                        .color(d.t.text_secondary),
                ),
        )
}

/// The clock, both sides, and the two ways on.
fn meeting_live(p: Ink) -> El {
    let (panel, d) = dark_panel(p, "meeting-live");
    let paused = Color::WHITE.alpha(0.14);
    panel
        .px(24.0)
        .py(22.0)
        .gap(20.0)
        .child(
            row()
                .key("meeting-clock")
                .gap(12.0)
                .center_y()
                .child(el().key("dot").size(10.0, 10.0).radius(5.0).fill(red(d)))
                .child(
                    text("24:07")
                        .key("clock")
                        .font(
                            TextStyle::new(if p.w < 480.0 { 28.0 } else { 38.0 }, 600.0)
                                .features("'tnum' 1"),
                        )
                        .color(d.t.text)
                        .grow(1.0),
                )
                .child(round_button(
                    p,
                    "pause-meeting",
                    "Pause",
                    paused,
                    Color::WHITE,
                    Some(glyph(&icons::PAUSE, 16.0, Color::WHITE)),
                ))
                .child(round_button(
                    p,
                    "finish-meeting",
                    "Finish",
                    red(d),
                    Color::WHITE,
                    None,
                )),
        )
        .child(side(d, "you", "You", "MacBook microphone", 0.2, d.accent))
        .child(side(
            d,
            "others",
            "Others",
            "System audio",
            1.4,
            Color::WHITE.alpha(0.85),
        ))
        .child(
            col().key("just-said").gap(6.0).pt(4.0).children(
                [
                    (
                        "Others",
                        "So we ship the small one first and see who asks for the rest.",
                    ),
                    ("You", "Yes. I will write that up today."),
                ]
                .iter()
                .enumerate()
                .map(|(i, (who, words))| {
                    row()
                        .key(format!("said{i}"))
                        .gap(16.0)
                        .child(
                            text(*who)
                                .key("who")
                                .font(TextStyle::new(12.0, 600.0).lh(19.0))
                                .color(d.t.text_secondary)
                                .w(104.0),
                        )
                        .child(
                            text(*words)
                                .key("words")
                                .font(TextStyle::new(13.5, 420.0).lh(19.0))
                                .color(d.t.text)
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap(),
                        )
                }),
            ),
        )
}

/// A meeting that was: its name, when and how long, and the first line of
/// its summary.
fn past_row(p: Ink, i: usize, name: &str, when: &str, says: &str) -> El {
    row()
        .key(format!("meeting{i}"))
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .hover_group()
        .w_full()
        .px(12.0)
        .py(11.0)
        .gap(14.0)
        .center_y()
        .radius(radius::MD)
        .hover(p.t.hover)
        .on_press(|_: &mut Studio| {})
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
                            text(name.to_string())
                                .key("name")
                                .font(TextStyle::new(13.5, 620.0))
                                .color(p.t.text)
                                .truncate(),
                        )
                        .child(
                            text(when.to_string())
                                .key("when")
                                .font(TextStyle::new(12.0, 400.0))
                                .color(p.t.text_secondary)
                                .shrink(),
                        ),
                )
                .child(
                    text(says.to_string())
                        .key("says")
                        .font(TextStyle::new(12.5, 400.0).lh(18.0))
                        .color(p.t.text_secondary)
                        .truncate(),
                ),
        )
        .child(
            row()
                .key("actions")
                .gap(2.0)
                .group_opacity(0.0, 1.0)
                .child(icon_button(
                    p,
                    "reveal",
                    &icons::FOLDER,
                    "Show in Finder",
                    |_: &mut Studio, _: &mut Tx| {},
                ))
                .child(icon_button(
                    p,
                    "copy",
                    &icons::COPY,
                    "Copy the transcript",
                    |_: &mut Studio, _: &mut Tx| {},
                )),
        )
}

pub(super) fn meetings(s: &Studio, p: Ink) -> El {
    let live = s.later.as_deref() == Some("meeting");
    let past = [
        (
            "Weekly planning",
            "Today, 32 min",
            "Move the launch by a week. The trial ends on the 14th.",
        ),
        (
            "Design review",
            "Yesterday, 51 min",
            "The second layout wins. Icons need one more round.",
        ),
        (
            "Call with the printer",
            "Tue 1 Dec, 12 min",
            "500 copies, matte paper, ready in nine days.",
        ),
        (
            "Interview notes",
            "Mon 30 Nov, 44 min",
            "Wants to search old recordings by topic.",
        ),
    ];
    let rows: Vec<El> = past
        .iter()
        .enumerate()
        .map(|(i, (name, when, says))| past_row(p, i, name, when, says))
        .collect();
    col()
        .key("meetings")
        .gap(20.0)
        .child(heading(p, "Meetings", ""))
        .child(if live {
            meeting_live(p)
        } else {
            meeting_start(p)
        })
        .child(section(p, "past", "Past meetings", rows))
        .child(fold(
            s,
            p,
            "meeting-files",
            "Summary and folder",
            "With Ollama, saved in Documents",
            vec![
                setting(
                    p,
                    "meeting-summary",
                    "Write a summary",
                    "Uses the rewrite under Post-processing",
                    toggle(p, true),
                    None,
                ),
                setting(
                    p,
                    "meeting-folder",
                    "Folder",
                    "~/Documents/Meetings",
                    button(p, "meeting-dir", "Change", |_: &mut Studio| {}),
                    None,
                ),
            ],
        ))
}

/// What you say, and what it does.
fn command_row(p: Ink, i: usize, say: &str, does: &str) -> El {
    row()
        .key(format!("command{i}"))
        .min_h(38.0)
        .px(space::S3)
        .gap(space::S3)
        .center_y()
        .child(
            text(format!("\"{say}\""))
                .key("say")
                .font(TextStyle::new(13.0, 580.0))
                .color(p.t.text)
                .w(150.0),
        )
        .child(
            text(does.to_string())
                .key("does")
                .font(TextStyle::new(13.0, 400.0))
                .color(p.t.text_secondary)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
}

/// Spoken commands, on the Shortcuts page: they are shortcuts too, said
/// instead of pressed.
pub(super) fn commands(s: &Studio, p: Ink) -> Option<El> {
    s.later.as_ref()?;
    let mut rows = vec![setting(
        p,
        "commands-on",
        "Listen for commands",
        "Said on their own, between two pauses",
        toggle(p, true),
        None,
    )];
    rows.extend(
        [
            ("New line", "Starts a new line"),
            ("New paragraph", "Leaves an empty line"),
            ("Scratch that", "Drops the last sentence"),
            ("Send it", "Presses Return after the paste"),
        ]
        .iter()
        .enumerate()
        .map(|(i, (say, does))| command_row(p, i, say, does)),
    );
    Some(section(p, "commands", "Said during a take", rows))
}

fn key_setting(p: Ink, key: &str, label: &str, about: &str, combo: &str) -> El {
    setting(
        p,
        key,
        label,
        about,
        row()
            .key("keys")
            .h(34.0)
            .px(6.0)
            .center()
            .radius(radius::MD)
            .fill(p.t.control_track)
            .border(p.hair, p.t.card_border)
            .children(Combo::parse(combo).map(|c| keycaps(p, &c, Cap::Row, false))),
        None,
    )
}

pub(super) fn notes_page(_: &Studio, p: Ink) -> El {
    let notes = vec![
        key_setting(
            p,
            "note-key",
            "Take a note",
            "Goes to the notes file, not to the app in front",
            "ctrl+alt+n",
        ),
        setting(
            p,
            "note-file",
            "Notes file",
            "~/Documents/Notes.md",
            row()
                .key("note-actions")
                .gap(space::S2)
                .child(button(p, "note-open", "Open", |_: &mut Studio| {}))
                .child(button(p, "note-change", "Change", |_: &mut Studio| {})),
            None,
        ),
    ];
    let last: Vec<El> = [
        ("14:32", "Ask about the storage lease before Friday."),
        ("11:05", "The bridge in the second verse should be shorter."),
        ("09:48", "Buy lamp oil."),
    ]
    .iter()
    .enumerate()
    .map(|(i, (at, words))| {
        row()
            .key(format!("note{i}"))
            .px(space::S3)
            .py(9.0)
            .gap(14.0)
            .child(
                text(*at)
                    .key("at")
                    .font(TextStyle::new(12.0, 500.0).lh(19.0).features("'tnum' 1"))
                    .color(p.t.text_secondary)
                    .w(40.0),
            )
            .child(
                text(*words)
                    .key("words")
                    .font(TextStyle::new(13.5, 400.0).lh(19.0))
                    .color(p.t.text)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            )
    })
    .collect();
    col()
        .key("notes-page")
        .gap(20.0)
        .child(heading(p, "Notes", ""))
        .child(section_bare(p, "notes", notes))
        .child(section(p, "last-notes", "Today", last))
}

/// A file that has been transcribed: what to save it as.
pub(super) fn file_done(s: &Studio, p: Ink) -> Option<El> {
    if s.later.as_deref() != Some("file") {
        return None;
    }
    Some(
        card(p, "file-done")
            .padding(16.0)
            .gap(14.0)
            .child(
                row()
                    .key("file-top")
                    .gap(space::S3)
                    .center_y()
                    .child(glyph(&icons::FILE, 22.0, p.tint))
                    .child(
                        col()
                            .key("file-words")
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Lecture 4.mp4")
                                    .font(type_::TITLE)
                                    .color(p.t.text)
                                    .truncate(),
                            )
                            .child(
                                text("48 min, 6,204 words")
                                    .key("file-about")
                                    .font(type_::LABEL)
                                    .color(p.t.text_secondary),
                            ),
                    )
                    .child(glyph(&icons::CHECK, 18.0, green(p))),
            )
            .child(
                row()
                    .key("file-save")
                    .gap(space::S3)
                    .center_y()
                    .flex_wrap()
                    .child(segmented(
                        p,
                        "file-as",
                        &[
                            ("text", "Text"),
                            ("md", "Markdown"),
                            ("srt", "SRT"),
                            ("vtt", "VTT"),
                        ],
                        "srt",
                        |_, _| {},
                    ))
                    .child(
                        text("Subtitles, for most players")
                            .key("file-as-says")
                            .font(type_::LABEL)
                            .color(p.t.text_secondary)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(button(p, "file-copy", "Copy", |_: &mut Studio| {}))
                    .child(primary_button(
                        p,
                        "file-save-as",
                        "Save…",
                        |_: &mut Studio| {},
                    )),
            ),
    )
}
