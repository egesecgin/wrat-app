//! What floats over every app while you talk, in one of two shapes: the
//! capsule, a small pill on the edge you chose, or the display, a card with
//! the graph from edge to edge. It never takes focus (so the app you are
//! dictating into stays the app you are typing in), and it says four things:
//! it hears you, what it heard, how long you have been going, and what
//! became of your words.

use crate::place::{self, Grip, Rect};
use crate::session::{
    Ask, Cmd, KEPT, METER, Phase, Span, Status, capsule_size, display_frame, display_size, graph_of,
};
use crate::spoken::{self, Setting, Spoken};
use rune::tok::TextStyle;
use rune::{
    Color, Cursor, Cx, Drag, El, Icon, LiveText, LoopSpec, Pixels, PopupItem, PopupMenu, Spring,
    Tx, col, el, icon, row, text,
};

use std::sync::Arc;
use std::sync::mpsc::Sender;
use wrat_core::live::LiveText as Heard;

pub struct Capsule {
    pub status: Status,
    /// The words of the take as they are made out, and the text it became.
    pub spoken: Spoken,
    pub finished: Spoken,
    /// The icon the pointer is on: its name shows beside it.
    pub named: Option<&'static str>,
    pub graph: Pixels,
    pub clock: LiveText,
    /// "small", "medium" or "large".
    pub size: String,
    /// The palette's name; the accent follows it.
    pub theme: String,
    /// A custom palette's colours, see `Desk::colors`.
    pub colors: Vec<String>,
    /// Keep a quiet pill on screen between takes.
    pub idle_pill: bool,
    /// The main hotkey, spelled for people, for the idle pill.
    pub hint: String,
    pub tx: Option<Sender<Cmd>>,
    /// Bring the main window forward.
    pub open_main: Option<Arc<dyn Fn() + Send + Sync>>,
    /// "pill" or "stage" (as the config spells it): the capsule, or the
    /// display with the graph filling it.
    pub mode: String,
    /// The display's size as asked for, and its graph.
    pub display: (f32, f32),
    pub display_pixels: Pixels,
    /// The view the graph is drawn in: where its middle is depends on it.
    pub viz: String,
    pub set_mode: Option<Arc<dyn Fn(Option<&'static str>) + Send + Sync>>,
    /// Transcribe files dropped on it.
    pub transcribe: Option<Arc<dyn Fn(Vec<std::path::PathBuf>) + Send + Sync>>,
    /// The capsule's size when it was dragged to one; None is the preset
    /// `size` names. (The display's is `display`.)
    pub fit: Option<(f32, f32)>,
    /// The part of the capsule the session was last told to draw in.
    pub told: Option<Span>,
    /// Where it is being dragged to, for the window that holds it to follow.
    pub mover: Option<Arc<dyn Fn(Moved) + Send + Sync>>,
    /// A drag in progress.
    pub held: Option<Held>,
    /// What a press where the pointer is would hold: shown as the pointer.
    pub hover: Grip,
    /// The pointer is over it: the resize grip shows when unlocked.
    pub hovering: bool,
    /// Unlocked for dragging and resizing (during onboarding or when toggled
    /// from the context menu / Look page). Locked by default so the floating
    /// overlay stays clean and never drags or resizes accidentally.
    pub adjusting: bool,
    /// Toggle `adjusting` across the overlay and visibility controller.
    pub set_adjusting: Option<Arc<dyn Fn(bool) + Send + Sync>>,
    /// Where the pointer is on the desktop, and the displays there are: the
    /// system's, except under test.
    pub pointer: fn() -> Option<(f32, f32)>,
    pub screens: fn() -> Vec<Rect>,
}

/// A drag of the capsule or the display, as the window holding it hears it:
/// where it is now, in the desktop's points; at the end, where it stays, or
/// None when the drag was called off and it went back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moved {
    To(Rect),
    Done(Option<Rect>),
}

/// A drag held: what it holds, where the pointer and the shape were when it
/// started, the displays it can go to, and whether it has gone anywhere.
#[derive(Clone, Debug)]
pub struct Held {
    grip: Grip,
    pointer: (f32, f32),
    start: Rect,
    now: Rect,
    displays: Vec<Rect>,
    moved: bool,
}

/// Points. A press that travels less than this is a click.
const STILL: f32 = 3.0;

impl Capsule {
    pub fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    /// The take is in this state now.
    pub fn set_status(&mut self, status: Status) {
        let starts = status.phase == Phase::Recording && self.status.phase != Phase::Recording;
        if starts {
            self.spoken = Spoken::default();
        }
        if matches!(status.phase, Phase::Done { .. }) {
            if self.status.phase != status.phase || self.status.last != status.last {
                // A scratched take went nowhere, so its words are not shown.
                let went = status.last.as_deref().filter(|_| !status.scratched);
                self.finished = Spoken::of(went.unwrap_or_default());
            }
        } else {
            self.finished = Spoken::default();
        }
        self.status = status;
        self.tell_graph();
    }

    /// The part of the capsule the graph has now; None while it is not seen.
    pub fn graph_span(&self) -> Option<Span> {
        Along::of(self).graph
    }

    /// Say where on the capsule the graph goes now, if that is news.
    pub fn tell_graph(&mut self) {
        if self.mode == "stage" {
            return;
        }
        let Some(span) = self.graph_span() else {
            return;
        };
        if self.told != Some(span) {
            self.told = Some(span);
            self.send(Cmd::CapsuleGraph(span));
        }
    }

    /// Points. It shows a meeting rather than a take, and how big.
    pub fn meeting(&self) -> Option<(f32, f32)> {
        if self.status.phase != Phase::Idle || self.adjusting {
            return None;
        }
        self.status.meetings.size()
    }

    /// The words of the take so far. Says whether that is news.
    pub fn hear(&mut self, heard: &Heard) -> bool {
        let (w, h) = self.shape();
        let at = if self.mode == "stage" {
            Sizes::of((w, h)).words
        } else {
            ticker_setting(h, w)
        };
        let news = self.spoken.hear(heard, at);
        self.tell_graph();
        news
    }

    /// Points. The size of what a take shows, as the window holding it is.
    pub fn shape(&self) -> (f32, f32) {
        if self.mode == "stage" {
            display_size(self.display)
        } else {
            self.fit.unwrap_or_else(|| capsule_size(&self.size))
        }
    }

    /// Points. The size of the visible pill or display as drawn right now.
    /// Between takes the pill is drawn smaller than its window, except while
    /// actively resizing so the user sees the full recording size it becomes.
    pub fn drawn_shape(&self) -> (f32, f32) {
        let (w, h) = self.shape();
        if self.mode == "stage" || self.status.phase != Phase::Idle || self.resizing() {
            (w, h)
        } else {
            ((w * 0.52).max(118.0), (h - 8.0).max(28.0))
        }
    }

    /// True while a resize drag has moved past the threshold.
    pub fn resizing(&self) -> bool {
        self.held
            .as_ref()
            .is_some_and(|h| h.moved && !h.grip.moves())
    }

    /// The pointer cursor for the current hover or active drag.
    fn cursor(&self) -> Cursor {
        if !self.adjusting {
            return Cursor::Default;
        }
        match &self.held {
            Some(h) if h.moved => {
                if h.grip.moves() {
                    Cursor::Grabbing
                } else {
                    grip_cursor(h.grip)
                }
            }
            _ => grip_cursor(self.hover),
        }
    }

    /// Take a new size, as a drag or the settings give it.
    pub fn set_shape(&mut self, size: (f32, f32)) {
        if self.mode == "stage" {
            self.display = size;
        } else {
            self.fit = Some(size);
        }
        self.tell_graph();
    }

    /// A step of a drag on it: `drag` from Rune, `pointer` where the pointer
    /// is on the desktop now (the window moves under it, so Rune's own
    /// points can't say how far it went).
    pub fn drag(
        &mut self,
        drag: &Drag,
        pointer: Option<(f32, f32)>,
        displays: impl FnOnce() -> Vec<Rect>,
    ) {
        if !self.adjusting {
            self.held = None;
            return;
        }
        match drag.phase {
            rune::Phase::Down => {
                let [wx, wy] = drag.window_point();
                // No desktop to ask (a headless run): the window stays put
                // under the pointer, so its own points serve.
                let p = pointer.unwrap_or((wx, wy));
                let (w, h) = self.shape();
                let start = [p.0 - wx, p.1 - wy, w, h];
                let grip = place::grip_at(drag.x, drag.y, drag.w, drag.h);
                self.hover = grip;
                self.held = Some(Held {
                    grip,
                    pointer: p,
                    start,
                    now: start,
                    displays: displays(),
                    moved: false,
                });
            }
            rune::Phase::Move => {
                let Some(held) = self.held.as_mut() else {
                    return;
                };
                let [wx, wy] = drag.window_point();
                let p = pointer.unwrap_or((wx, wy));
                let (dx, dy) = (p.0 - held.pointer.0, p.1 - held.pointer.1);
                if !held.moved && dx.abs().max(dy.abs()) < STILL {
                    return;
                }
                held.moved = true;
                let to = place::dragged(
                    held.start,
                    held.grip,
                    dx,
                    dy,
                    place::limits(&self.mode),
                    &held.displays,
                );
                if to == held.now {
                    return;
                }
                held.now = to;
                if !held.grip.moves() {
                    self.set_shape((to[2], to[3]));
                }
                if let Some(mover) = &self.mover {
                    mover(Moved::To(to));
                }
            }
            rune::Phase::Up => {
                let Some(held) = self.held.take() else { return };
                if !held.moved {
                    return;
                }
                let done = if drag.cancelled() {
                    self.set_shape((held.start[2], held.start[3]));
                    if let Some(mover) = &self.mover {
                        mover(Moved::To(held.start));
                    }
                    None
                } else {
                    Some(held.now)
                };
                if let Some(mover) = &self.mover {
                    mover(Moved::Done(done));
                }
            }
        }
    }
}

/// A shortcut the way the platform writes it: ⌃⇧ and ⌘K on a Mac,
/// Ctrl+Shift elsewhere.
pub fn pretty(combo: &wrat_core::onboard::Combo) -> String {
    if !cfg!(target_os = "macos") {
        return combo.human();
    }
    let mut out = String::new();
    for (held, glyph) in [
        (combo.ctrl, '⌃'),
        (combo.alt, '⌥'),
        (combo.shift, '⇧'),
        (combo.cmd, '⌘'),
    ] {
        if held {
            out.push(glyph);
        }
    }
    match combo.key.as_str() {
        "" => {}
        "space" => out.push_str("Space"),
        "enter" => out.push('↩'),
        "tab" => out.push('⇥'),
        key => out.push_str(&key.to_uppercase()),
    }
    out
}

/// An sRGB colour as Rune's.
pub fn srgb([r, g, b]: [u8; 3]) -> Color {
    rune::color::hex(&format!("#{r:02x}{g:02x}{b:02x}")).unwrap_or(Color::WHITE)
}

const INK: Color = Color::WHITE;
/// The colours and the motion one frame of it is drawn with.
struct Look {
    /// The card everything sits on, and what the words fade into.
    card: Color,
    accent: Color,
    /// The accent's partner: the line while the words are rewritten.
    second: Color,
    /// Reduce motion: changes land at once and nothing loops.
    still: bool,
}

impl Look {
    fn of(c: &Capsule, still: bool) -> Look {
        let pal = wrat_core::palette::resolve(&c.theme, &c.colors);
        let accent = pal.rgb(0.85);
        let apart = |m: &[u8; 3]| -> u32 {
            m.iter()
                .zip(accent)
                .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
                .sum()
        };
        let second = pal
            .marks()
            .into_iter()
            .filter(|m| wrat_core::palette::luminance(*m) > 0.12)
            .max_by_key(apart)
            .unwrap_or(accent);
        Look {
            card: rune::oklch(0.15, 0.012, 285.0),
            accent: srgb(accent),
            second: srgb(second),
            still,
        }
    }
}

const RED: fn() -> Color = || rune::oklch(0.66, 0.22, 25.0);
const AMBER: fn() -> Color = || rune::oklch(0.82, 0.15, 80.0);
const GREEN: fn() -> Color = || rune::oklch(0.8, 0.17, 150.0);

/// How bright the quiet things are: names, counts, icons.
const QUIET: f32 = 0.68;

/// The small icons, drawn for this size: one line weight, round ends.
macro_rules! icon {
    ($id:ident, $name:literal, $body:literal) => {
        static $id: Icon = Icon {
            name: $name,
            view: 16.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}
icon!(
    LOCK,
    "wrat-hands-free",
    r#"<rect x="3.2" y="7.2" width="9.6" height="6.6" rx="1.8"/><path d="M5.4 7.2V5.1a2.6 2.6 0 0 1 5.2 0v2.1"/>"#
);
icon!(
    PENCIL,
    "wrat-rewrite",
    r#"<path d="M3 13l.7-2.9 7-7a1.25 1.25 0 0 1 1.75 0l.45.45a1.25 1.25 0 0 1 0 1.75l-7 7z"/><path d="M9.5 4.3l2.2 2.2"/>"#
);
icon!(
    LAPTOP,
    "wrat-this-mac",
    r#"<rect x="3.2" y="3.4" width="9.6" height="6.8" rx="1.3"/><path d="M1.8 12.8h12.4"/>"#
);
icon!(
    CLOUD,
    "wrat-cloud",
    r#"<path d="M4.7 12.4a2.9 2.9 0 0 1-.35-5.78 3.9 3.9 0 0 1 7.5.75 2.55 2.55 0 0 1-.35 5.03z"/>"#
);
icon!(TICK, "wrat-tick", r#"<path d="M3.2 8.6l3.1 3.1 6.5-7"/>"#);
icon!(
    WARN,
    "wrat-warning",
    r#"<path d="M8 2.9l5.9 10.2H2.1z"/><path d="M8 6.7v2.9"/><path d="M8 11.3v.01"/>"#
);

pub fn view(c: &Capsule, cx: &mut Cx<Capsule>) -> El {
    let look = Look::of(c, cx.is_reduced_motion());
    let shape = if let Some(size) = c.meeting() {
        meeting(c, &look, size)
    } else if c.mode == "stage" {
        display(c, &look)
    } else {
        pill(c, &look)
    };
    droppable(
        col()
            .key("capsule")
            .w_full()
            .h_full()
            .center()
            .child(interactive(shape.cursor(c.cursor()))),
    )
}

/// What it says to VoiceOver as a whole.
fn spoken_label(c: &Capsule) -> String {
    match &c.status.phase {
        Phase::Recording => "Recording".into(),
        Phase::Transcribing { polishing: false } => "Transcribing".into(),
        Phase::Transcribing { polishing: true } => "Rewriting".into(),
        Phase::Done { .. } => format!("{}, {}", went(&c.status), word_count(&c.status)),
        Phase::Failed(why) => {
            let (what, todo) = explain(why);
            format!("{what} {todo}").trim().to_string()
        }
        Phase::Idle if c.meeting().is_some() => match meeting_line(c) {
            Some((_, said, more)) => format!("{said}. {more}").trim().to_string(),
            None if paused(c) => "Meeting paused".into(),
            None => "Recording a meeting".into(),
        },
        Phase::Idle => "wrat".into(),
    }
}

/// Where the words went: "Pasted into Notes", "Added to Notes.md", "Copied".
fn went(s: &Status) -> String {
    if let Some(file) = &s.noted {
        return format!("Added to {file}");
    }
    if s.scratched {
        return "Scratched".into();
    }
    match (&s.phase, &s.into) {
        (Phase::Done { pasted: true }, Some(app)) => format!("Pasted into {app}"),
        (Phase::Done { pasted: true }, None) => "Pasted".into(),
        _ => "Copied".into(),
    }
}

fn word_count(s: &Status) -> String {
    if s.scratched {
        return "Kept in History".into();
    }
    match spoken::count(s.last.as_deref().unwrap_or_default()) {
        1 => "1 word".into(),
        n => format!("{n} words"),
    }
}

/// Where a take goes, from `take::destination`: is it sent anywhere, and to
/// whom, for the icon's name.
fn goes_to(destination: &str) -> (bool, String) {
    let legs: Vec<(&str, &str)> = destination
        .split(" · ")
        .filter_map(|leg| leg.split_once(" → "))
        .filter(|(_, to)| !to.starts_with("on this"))
        .collect();
    match legs[..] {
        [] => (false, "On this Mac".into()),
        [(_, a), (_, b)] if a == b => (true, a.into()),
        [("text", a)] => (true, format!("Text to {a}")),
        [(_, a)] => (true, a.into()),
        _ => (
            true,
            legs.iter()
                .map(|(what, to)| format!("{what} to {to}"))
                .collect::<Vec<_>>()
                .join(", "),
        ),
    }
}

/// A failure as what happened and what to do about it.
fn explain(why: &str) -> (String, String) {
    let sentence = |s: &str| {
        let s = s.trim().trim_end_matches(['.', ':', ',', ';']);
        let mut chars = s.chars();
        match chars.next() {
            Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
            None => String::new(),
        }
    };
    // The recording is kept when an engine fails: that is what to do next.
    let (why, safe) = match why.split_once("Your recording is safe") {
        Some((before, _)) => (before, true),
        None => (why, false),
    };
    let low = why.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let kept = if safe {
        "The recording is kept under History."
    } else {
        "Try again in a moment."
    };
    let service = why
        .split(" returned HTTP")
        .next()
        .and_then(|s| s.split(" request failed").next())
        .and_then(|s| s.rsplit([':', ' ']).next())
        .filter(|s| !s.is_empty())
        .unwrap_or("The service");
    if has(&["no speech"]) {
        return (
            "No speech heard.".into(),
            "Check which microphone is chosen under Speech.".into(),
        );
    }
    if has(&["http 401", "http 403"]) {
        return (
            format!("{service} refused the API key."),
            "Check the key under Speech.".into(),
        );
    }
    if has(&["http 429"]) {
        return (format!("{service} is over its limit."), kept.into());
    }
    if has(&["request failed", "http 5"]) {
        return (format!("Could not reach {service}."), kept.into());
    }
    if has(&["microphone access is blocked"]) {
        return (
            "wrat may not use the microphone.".into(),
            "Allow it in System Settings, Privacy & Security.".into(),
        );
    }
    // "What happened. What to do.", or the same with a colon or a comma.
    let cut = [". ", ": ", ", "]
        .iter()
        .find_map(|mark| why.split_once(mark))
        .filter(|(a, b)| a.chars().count() >= 12 && !b.trim().is_empty());
    match cut {
        Some((what, todo)) => (sentence(what), sentence(todo)),
        None if safe => (sentence(why), kept.into()),
        None => (sentence(why), String::new()),
    }
}

/// An icon whose name comes up beside it while the pointer is on it.
fn named(key: &'static str, glyph: &'static Icon, name: &str, size: f32) -> El {
    row()
        .key(key)
        .label(name.to_string())
        .size(size, size)
        .center()
        .child(icon(glyph, size).color(INK.alpha(QUIET)))
        .on_hover_change(move |c: &mut Capsule, inside, _: &mut Tx| {
            if inside {
                c.named = Some(key);
            } else if c.named == Some(key) {
                c.named = None;
            }
            c.tell_graph();
        })
}

/// What is quietly said about a take at its right: the style it is written
/// in, then an icon each for marked to be cleaned, hands-free and where it
/// goes. `room` is what it may take up; the name gives way first.
fn about(c: &Capsule, px: f32, size: f32, room: f32, place: bool) -> (El, f32) {
    let s = &c.status;
    let (cloud, goes) = goes_to(&s.destination);
    let mut icons: Vec<(&'static str, &'static Icon, String)> = Vec::new();
    if s.marked {
        icons.push(("marked", &PENCIL, "Will be cleaned up".into()));
    }
    if s.locked {
        icons.push(("locked", &LOCK, "Hands-free".into()));
    }
    if place && !s.destination.is_empty() {
        let glyph = if cloud { &CLOUD } else { &LAPTOP };
        icons.push(("destination", glyph, goes));
    }
    let gap = size * 0.6;
    let taken = icons.len() as f32 * (size + gap);
    let style = TextStyle::new(px, 500.0);
    let hovered = icons
        .iter()
        .find(|(key, ..)| c.named == Some(*key))
        .map(|(_, _, name)| ("icon-name", name.clone()));
    let name = hovered
        .or_else(|| s.style.clone().map(|name| ("style", name)))
        .map(|(key, name)| {
            let wide = rune::text::measure(&name, &[], style, None).0.ceil();
            (key, name, wide.min(room - taken).max(0.0))
        })
        .filter(|(_, _, wide)| *wide >= 22.0);
    let wide = taken + name.as_ref().map_or(0.0, |(_, _, w)| *w + gap) - gap;
    let el = row()
        .key("about")
        .instant_changes()
        .center_y()
        .gap(gap)
        .children(name.map(|(key, name, wide)| {
            text(name.clone())
                .key(format!("{key}-{name}"))
                .label(if key == "style" {
                    format!("Written as {name}")
                } else {
                    name
                })
                .font(style)
                .color(INK.alpha(QUIET))
                .w(wide)
                .single_line()
                .truncate()
        }))
        .children(
            icons
                .iter()
                .map(|(key, glyph, name)| named(key, glyph, name, size)),
        );
    (el, wide.max(0.0))
}

/// The recording dot, and what it turns into once the take is over: the
/// accent's, steady.
fn dot(c: &Capsule, look: &Look) -> El {
    let recording = c.status.phase == Phase::Recording;
    let dot = el()
        .key(if recording { "dot" } else { "dot-after" })
        .size(7.0, 7.0)
        .radius(3.5)
        .fill(if recording { RED() } else { look.accent });
    if recording && !look.still {
        dot.looping(LoopSpec::opacity(1.6, 0.0, 0.45, 1.0))
    } else {
        dot
    }
}

fn clock(c: &Capsule, px: f32) -> El {
    text("0:00")
        .key("clock")
        .live_text(&c.clock)
        .font(TextStyle::new(px, 550.0).features("'tnum' 1"))
        .color(INK.alpha(0.86))
}

/// The line along the bottom edge while the take is worked on: the accent
/// while it is transcribed, its partner while it is rewritten.
fn working_line(phase: &Phase, look: &Look, w: f32, h: f32, inset: f32) -> Option<El> {
    let Phase::Transcribing { polishing } = phase else {
        return None;
    };
    let color = if *polishing { look.second } else { look.accent };
    let span = w - 2.0 * inset;
    let line = el()
        .key(if *polishing { "line-rewrite" } else { "line" })
        .absolute(inset, h - 2.5)
        .size(span, 2.5);
    Some(if look.still {
        line.fill(color.alpha(0.8))
    } else {
        // Its own width past each end, so it comes and goes out of sight.
        let wide = (span * 0.42).round();
        line.clip_fade(span * 0.06, 0.0, span * 0.06, 0.0).child(
            el().key("run")
                .absolute(0.0, 0.0)
                .size(wide, 2.5)
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [
                        (0.0, color.alpha(0.0)),
                        (0.5, color),
                        (1.0, color.alpha(0.0)),
                    ],
                )
                .looping(LoopSpec::slide(1.5, [-1.0, 0.0], [span / wide, 0.0])),
        )
    })
}

// ── the capsule ─────────────────────────────────────────────────────────────

/// Points. The capsule's ends, and between the things in it.
const PILL_PAD: f32 = 14.0;
const PILL_GAP: f32 = 9.0;
/// Points. Less room than this and the words are left to the display; less
/// than the second and the style's name gives them its own.
const TICKER_MIN: f32 = 60.0;
const TICKER_GOOD: f32 = 130.0;

/// How the words on the capsule are set, `width` points of them.
fn ticker_setting(h: f32, width: f32) -> Setting {
    let px = (h * 0.31).clamp(12.0, 15.0);
    Setting {
        style: TextStyle::new(px, 560.0),
        width,
        leading: (px * 1.4).round(),
        rows: 1,
    }
}

/// The type size of what is said beside the graph on a capsule `h` tall.
fn pill_px(h: f32) -> f32 {
    if h >= 48.0 { 13.5 } else { 12.5 }
}

/// What the capsule says while a take is worked on and there are no words.
fn working_label(phase: &Phase) -> Option<&'static str> {
    match phase {
        Phase::Transcribing { polishing: true } => Some("Rewriting"),
        Phase::Transcribing { polishing: false } => Some("Transcribing"),
        _ => None,
    }
}

/// Points. The graph beside the words, on a capsule `w` wide.
pub fn strip(w: f32) -> f32 {
    (w * 0.17).clamp(40.0, 60.0).round()
}

/// Points. What a take has on the capsule, from left to right: the dot, the
/// graph, the words, what is said about it, the clock. Nothing lies on
/// anything else, so with words the graph is a short strip beside the dot,
/// and it is gone while the take is worked on.
struct Along {
    /// Where what comes after the dot begins, and where the words do.
    left: f32,
    words_at: f32,
    clock: f32,
    /// The room for the style's name and the icons.
    about: f32,
    /// How wide the words are, when they show.
    words: Option<f32>,
    graph: Option<Span>,
}

impl Along {
    fn of(c: &Capsule) -> Along {
        let s = &c.status;
        let (pw, ph) = c.shape();
        let px = pill_px(ph);
        let wide = |t: &str, f| rune::text::measure(t, &[], f, None).0.ceil();
        let clock = wide(
            if s.seconds >= 600.0 { "00:00" } else { "0:00" },
            TextStyle::new(px, 550.0).features("'tnum' 1"),
        );
        let left = PILL_PAD + 7.0 + PILL_GAP;
        let named = (pw * 0.42 - clock).max(0.0);
        // Where the clock and what is before it begin.
        let right = |room: f32| {
            let (_, about) = about(c, px - 1.0, 13.0, room, pw >= 320.0);
            let about = if about > 0.0 { about + PILL_GAP } else { 0.0 };
            pw - PILL_PAD - clock - about
        };
        let label = working_label(&s.phase);
        let strip = strip(pw);
        let beside = left + strip + PILL_GAP;
        let words_at = if label.is_some() { left } else { beside };
        let room = |name: f32, from: f32| right(name) - PILL_GAP - from;
        let heard = !c.spoken.is_empty();
        // The name does not come back between the last word and the paste: it
        // would push the words along.
        let short = match label {
            _ if heard => room(named, beside) < TICKER_GOOD,
            Some(label) => room(named, left) < wide(label, ticker_setting(ph, 0.0).style),
            None => false,
        };
        let mut about = if short { 0.0 } else { named };
        let mut words = Some(room(about, words_at)).filter(|w| heard && *w >= TICKER_MIN);
        if words.is_none() && label.is_none() {
            (about, words) = (named, None);
        }
        let graph = match (label, words) {
            (Some(_), _) => None,
            (None, Some(_)) => Some(Span {
                from: left,
                to: left + strip,
                fade: 7.0,
            }),
            (None, None) => Some(Span {
                from: left - 4.0,
                to: right(about) - 4.0,
                fade: 26.0,
            }),
        };
        Along {
            left,
            words_at,
            clock,
            about,
            words,
            graph,
        }
    }
}

/// The capsule: the graph, the last words where there is room for them, and
/// what is said about the take, each in a place of its own.
fn pill(c: &Capsule, look: &Look) -> El {
    let s = &c.status;
    let idle = s.phase == Phase::Idle && !c.resizing();
    let (pw, ph) = c.drawn_shape();
    let px = pill_px(ph);
    let live = matches!(s.phase, Phase::Recording | Phase::Transcribing { .. });
    let mut base = el()
        .key("base")
        .absolute(0.0, 0.0)
        .size(pw, ph)
        .clip_rounded(ph / 2.0);
    let mut over: Vec<El> = Vec::new();
    if live {
        let along = Along::of(c);
        let clock_wide = along.clock;
        let (about, wide) = about(c, px - 1.0, 13.0, along.about, pw >= 320.0);
        base = base.child(
            el().key("graph")
                .absolute(0.0, 6.0)
                .size(pw, ph - 12.0)
                .pixels(&c.graph)
                .opacity(if along.graph.is_some() { 1.0 } else { 0.0 })
                .opacity_motion(GONE),
        );
        over.push(dot(c, look).absolute(PILL_PAD, ((ph - 7.0) / 2.0).round()));
        // In a place of its own: sharing the clock's row, an icon that turns
        // up mid-take would slide in over the time.
        if wide > 0.0 {
            over.push(
                row()
                    .key("aside")
                    .instant_changes()
                    .pin(
                        None,
                        Some(0.0),
                        Some(PILL_PAD + clock_wide + PILL_GAP),
                        None,
                    )
                    .size(wide, ph)
                    .center_y()
                    .justify_end()
                    .child(about),
            );
        }
        over.push(
            row()
                .key("recording")
                .pin(None, Some(0.0), Some(PILL_PAD), None)
                .h(ph)
                .center_y()
                .child(
                    row()
                        .key("clock-box")
                        .w(clock_wide)
                        .justify_end()
                        .child(clock(c, px)),
                ),
        );
        let at = ticker_setting(ph, along.words.unwrap_or(0.0));
        let top = ((ph - at.leading) / 2.0).round();
        if along.words.is_some() {
            over.push(
                c.spoken
                    .ticker("words", at, INK.alpha(0.96), look.still)
                    .absolute(along.words_at, top),
            );
        } else if let Some(label) = working_label(&s.phase) {
            over.push(
                text(label)
                    .key("label")
                    .font(at.style)
                    .color(INK.alpha(0.86))
                    .single_line()
                    .absolute(along.left, top)
                    .h(at.leading),
            );
        }
    } else {
        over.push(
            settled(c, px, pw - 2.0 * PILL_PAD, true)
                .absolute(PILL_PAD, 0.0)
                .size(pw - 2.0 * PILL_PAD, ph),
        );
    }
    base = base.children(working_line(&s.phase, look, pw, ph, ph * 0.3));
    el().key("pill")
        .label(spoken_label(c))
        .size(pw, ph)
        .radius(ph / 2.0)
        .fill(look.card.alpha(if idle { 0.92 } else { 0.97 }))
        .shadow(6.0, 18.0, Color::BLACK.alpha(0.35))
        .motion(rune::tok::motion::SNAPPY)
        .child(base)
        .children(over)
        .child(rim(c, look, pw, ph, ph / 2.0))
        .children(c.adjusting.then(|| pill_grip(ph)))
}

/// The hairline around it, over everything inside.
fn rim(c: &Capsule, look: &Look, w: f32, h: f32, r: f32) -> El {
    el().key("rim")
        .absolute(0.0, 0.0)
        .size(w, h)
        .radius(r)
        .border(
            1.0,
            if c.adjusting {
                look.accent.alpha(0.6)
            } else {
                INK.alpha(0.13)
            },
        )
}

/// One line for a take that is over, or for none: where the words went, what
/// went wrong, or the mark and the shortcut. `brief`: the capsule, where the
/// line is all there is.
fn settled(c: &Capsule, px: f32, room: f32, brief: bool) -> El {
    let s = &c.status;
    let words = TextStyle::new(px, 550.0);
    let quiet = TextStyle::new(px - 0.5, 500.0);
    match &s.phase {
        Phase::Done { .. } => {
            // A minor problem (it could not paste): the reason has the room
            // the count would have had.
            let flagged = s.warning.is_some();
            let (glyph, tint) = if flagged {
                (&WARN, AMBER())
            } else {
                (&TICK, GREEN())
            };
            let said = went(s);
            let more = match &s.warning {
                Some(why) => explain(why).0,
                None => word_count(s),
            };
            let wide = |t: &str, f| rune::text::measure(t, &[], f, None).0.ceil();
            let left = 15.0 + 7.0 + wide(&said, words) + 14.0;
            let fits = room - left >= if flagged { 80.0 } else { wide(&more, quiet) };
            row()
                .key("done")
                .center_y()
                .gap(7.0)
                .child(icon(glyph, 15.0).key("tick").color(tint))
                .child(
                    text(said)
                        .key("went")
                        .font(words)
                        .color(INK.alpha(0.95))
                        .single_line()
                        .truncate()
                        .shrink(),
                )
                .child(el().key("gap").grow(1.0))
                .children(fits.then(|| {
                    text(more)
                        .key("count")
                        .font(quiet)
                        .color(INK.alpha(QUIET))
                        .single_line()
                        .max_w((room - left).max(0.0))
                        .truncate()
                }))
        }
        Phase::Failed(why) => row()
            .key("failed")
            .center_y()
            .gap(7.0)
            .child(icon(&WARN, 15.0).key("warn").color(AMBER()))
            .child(
                text(if brief {
                    explain(why).0.trim_end_matches('.').to_string()
                } else {
                    if s.note {
                        "Nothing added"
                    } else {
                        "Nothing pasted"
                    }
                    .into()
                })
                .key("went")
                .font(words)
                .color(INK.alpha(0.95))
                .single_line()
                .truncate()
                .shrink(),
            ),
        _ => {
            let shown = if c.hint.is_empty() {
                "wrat".to_string()
            } else {
                c.hint.clone()
            };
            let mut line = row()
                .key("idle")
                .center_y()
                .gap(8.0)
                .child(mark(
                    marks(&wrat_core::palette::resolve(&c.theme, &c.colors), true),
                    13.0,
                ))
                .child(text(shown).key("hint").font(words).color(INK.alpha(QUIET)));
            if brief {
                line = line.justify_center();
            }
            line
        }
    }
}

// ── the display ─────────────────────────────────────────────────────────────

/// How things are sized on a display this big.
#[derive(Clone, Copy, Debug)]
struct Sizes {
    /// Points. In from the edges.
    pad: f32,
    /// The status line: its text, its icons and how tall it is.
    small: f32,
    icon: f32,
    line: f32,
    words: Setting,
}

impl Sizes {
    fn of((w, h): (f32, f32)) -> Sizes {
        let pad = (w * 0.042).clamp(13.0, 24.0).round();
        let px = (14.5 + (w - 220.0) * 0.02).clamp(14.5, 22.5);
        let leading = (px * 1.34).round();
        Sizes {
            pad,
            small: (11.5 + (w - 220.0) * 0.006).clamp(11.5, 13.5),
            icon: (12.5 + (w - 220.0) * 0.008).clamp(12.5, 15.0),
            line: 18.0,
            words: Setting {
                style: TextStyle::new(px, 570.0),
                width: w - 2.0 * pad,
                leading,
                rows: ((h * 0.33 / leading) as usize).clamp(1, 3),
            },
        }
    }
}

/// The capsule's graph as it leaves for the words of a take that is over.
const GONE: Spring = Spring::new(0.25, 0.0);

/// The graph as it steps back behind the words, and forward again.
const DIM: Spring = Spring::new(0.7, 0.0);

/// The display: the graph from edge to edge, the words of the take large
/// over the lower part of it, and one quiet line at the top.
fn display(c: &Capsule, look: &Look) -> El {
    let (w, h) = display_size(c.display);
    let size = Sizes::of((w, h));
    let s = &c.status;
    let pad = size.pad;

    // What is written over the lower part, and how tall that is.
    let (said, tall) = match &s.phase {
        Phase::Recording | Phase::Transcribing { .. } if !c.spoken.is_empty() => (
            Some(block(&c.spoken, "said", size, h, look)),
            c.spoken.rows(size.words) as f32 * size.words.leading,
        ),
        Phase::Recording => match &s.notice {
            Some(note) => {
                let (el, tall) = lines("notice", note, "", size, h);
                (Some(el), tall)
            }
            None => (None, 0.0),
        },
        Phase::Done { .. } if !c.finished.is_empty() => (
            Some(block(&c.finished, "final", size, h, look)),
            c.finished.rows(size.words) as f32 * size.words.leading,
        ),
        Phase::Failed(why) => {
            let (what, todo) = explain(why);
            let (el, tall) = lines("failed-words", &what, &todo, size, h);
            (Some(el), tall)
        }
        _ => (None, 0.0),
    };
    let strength = match s.phase {
        Phase::Idle => 0.4,
        Phase::Failed(_) => 0.35,
        _ => 1.0,
    };

    let up = if tall > 0.0 {
        lift(&c.viz, h, size, pad + tall)
    } else {
        0.0
    };
    let base = el()
        .key("base")
        .absolute(0.0, 0.0)
        .size(w, h)
        .clip_rounded(RADIUS)
        .child(
            el().key("graph")
                .absolute(0.0, 0.0)
                .size(w, h)
                .offset(0.0, -up)
                .offset_motion(DIM)
                .clip_fade(0.0, 0.0, 0.0, if up > 0.0 { 40.0 } else { 0.0 })
                .child(
                    el().key("picture")
                        .absolute(0.0, 0.0)
                        .size(w, h)
                        .pixels(&c.display_pixels)
                        .opacity(strength)
                        .opacity_motion(DIM),
                ),
        )
        .child(top_fade(look.card, w, size))
        .children((tall > 0.0).then(|| bottom_fade(look.card, w, h, pad + tall, size)))
        .children(working_line(&s.phase, look, w, h, 0.0));

    // The said and the final words lie on top of each other while one gives
    // way to the other.
    let words = el()
        .key("words")
        .absolute(0.0, 0.0)
        .size(w, h)
        .dissolve()
        .children(said);

    el().key("display")
        .label(spoken_label(c))
        .size(w, h)
        .radius(RADIUS)
        .fill(look.card.alpha(0.97))
        .shadow(6.0, 18.0, Color::BLACK.alpha(0.35))
        .child(base)
        .child(words)
        .child(status_line(c, look, w, size))
        .child(rim(c, look, w, h, RADIUS))
        .children(c.adjusting.then(corner_grip))
}

/// Points. The display's corners.
const RADIUS: f32 = 20.0;

/// Points. How far up the graph moves to have its middle in the free part of
/// a display `h` tall, once words take up the lowest `under` of it. Views
/// that stand on the bottom edge go up further, to stand on the words.
fn lift(view: &str, h: f32, size: Sizes, under: f32) -> f32 {
    if matches!(view, "ridge" | "pixel" | "waterfall") {
        return (under * 0.62).round();
    }
    let free = (size.pad + size.line, h - under);
    ((h - free.0 - free.1) / 2.0).max(0.0).round()
}

/// The words of `from`, over the bottom of a display `h` tall.
fn block(from: &Spoken, key: &'static str, size: Sizes, h: f32, look: &Look) -> El {
    let at = size.words;
    from.block(key, at, INK.alpha(0.97), look.still)
        .absolute(size.pad, h - size.pad - at.rows as f32 * at.leading)
}

/// A sentence and a second, quieter one, over the bottom of a display `h`
/// tall; and how tall they are.
fn lines(key: &'static str, what: &str, todo: &str, size: Sizes, h: f32) -> (El, f32) {
    let at = size.words;
    let px = at.style.size;
    let head = TextStyle::new(px * 0.92, 600.0).lh((px * 1.22).round());
    let more = TextStyle::new((px * 0.7).max(12.0), 500.0).lh((px * 0.98).max(16.0).round());
    let tall = |t: &str, f: TextStyle| {
        let lines = (rune::text::measure(t, &[], f, Some(at.width)).1 / f.line_height).round();
        lines.clamp(1.0, 2.0) * f.line_height
    };
    let mut total = tall(what, head);
    let mut list = vec![
        text(what.to_string())
            .key("what")
            .font(head)
            .color(INK.alpha(0.97))
            .w(at.width)
            .wrap()
            .max_lines(2),
    ];
    if !todo.is_empty() {
        total += tall(todo, more) + 4.0;
        list.push(
            text(todo.to_string())
                .key("todo")
                .font(more)
                .color(INK.alpha(0.76))
                .w(at.width)
                .wrap()
                .max_lines(2),
        );
    }
    let el = col()
        .key(key)
        .absolute(size.pad, h - size.pad - total)
        .w(at.width)
        .gap(4.0)
        .children(list);
    (el, total)
}

/// Points. How far above the words the graph has its full colour again.
const CLEAR: f32 = 40.0;

/// The card's colour behind the lowest `under` points, where the words are,
/// gone a little above them: the rest of the graph keeps its colours.
fn bottom_fade(card: Color, w: f32, h: f32, under: f32, size: Sizes) -> El {
    let clear = CLEAR * (size.words.leading / 28.0).min(1.0);
    let tall = (under + clear).min(h);
    let edge = under / tall;
    let over = |t: f32| edge + (1.0 - edge) * t;
    let stops = [
        (0.0, 0.94),
        (edge * 0.6, 0.91),
        (edge, 0.84),
        (over(0.2), 0.66),
        (over(0.42), 0.38),
        (over(0.66), 0.14),
        (over(0.85), 0.03),
        (1.0, 0.0),
    ];
    el().key("fade")
        .absolute(0.0, h - tall)
        .size(w, tall)
        .linear_gradient(0.0, stops.map(|(at, a)| (at, card.alpha(a))))
}

/// The same from the top, behind the status line.
fn top_fade(card: Color, w: f32, size: Sizes) -> El {
    let tall = size.pad + size.line + 30.0;
    let stops = [
        (0.0, 0.88),
        (0.5, 0.85),
        (0.7, 0.5),
        (0.87, 0.14),
        (1.0, 0.0),
    ];
    el().key("fade-top")
        .absolute(0.0, 0.0)
        .size(w, tall)
        .linear_gradient(
            std::f32::consts::PI,
            stops.map(|(at, a)| (at, card.alpha(a))),
        )
}

/// The one line at the display's top edge.
fn status_line(c: &Capsule, look: &Look, w: f32, size: Sizes) -> El {
    let s = &c.status;
    let room = w - 2.0 * size.pad;
    let line = match &s.phase {
        Phase::Recording | Phase::Transcribing { .. } => {
            let px = size.small;
            // The dot, the clock and, where there is room for it, the work.
            let label = match s.phase {
                Phase::Transcribing { polishing } if room >= 250.0 => Some(if polishing {
                    "Rewriting"
                } else {
                    "Transcribing"
                }),
                Phase::Recording if s.note => Some("Note"),
                _ => None,
            };
            let left = 7.0 + 8.0 + px * 2.6 + if label.is_some() { px * 7.0 } else { 0.0 };
            let (about, _) = about(c, px, size.icon, room - left - 16.0, true);
            row()
                .key("recording")
                .center_y()
                .justify_between()
                .child(
                    row()
                        .key("now")
                        .center_y()
                        .gap(8.0)
                        .child(dot(c, look))
                        .child(clock(c, px))
                        .children(label.map(|label| {
                            text(label)
                                .key(label)
                                .font(TextStyle::new(px, 500.0))
                                .color(INK.alpha(QUIET))
                                .single_line()
                        })),
                )
                .child(about)
        }
        _ => settled(c, size.small + 0.5, room, false),
    };
    line.absolute(size.pad, (size.pad * 0.8).round())
        .size(room, size.line)
}

// ── a meeting ───────────────────────────────────────────────────────────────

fn paused(c: &Capsule) -> bool {
    let recording = &c.status.meetings.recording;
    recording.as_ref().is_some_and(|r| r.paused)
}

/// What the overlay says about meetings when it is more than the clock: an
/// icon, a few words and a quieter rest.
fn meeting_line(c: &Capsule) -> Option<(Glyph, String, String)> {
    let m = &c.status.meetings;
    if m.news {
        return Some(match m.last.as_ref()? {
            Ok(done) => {
                let file = wrat_core::media::file_name(&done.path);
                match &done.warning {
                    Some(why) => (
                        Some((&WARN, AMBER())),
                        format!("Saved {file}"),
                        explain(why).0,
                    ),
                    None => (Some((&TICK, GREEN())), "Meeting saved".into(), file),
                }
            }
            Err(why) => {
                let (what, todo) = match why.strip_suffix(KEPT) {
                    Some(why) => (explain(why).0, KEPT.to_string()),
                    None => explain(why),
                };
                (Some((&WARN, AMBER())), what, todo)
            }
        });
    }
    if let Some(r) = &m.recording {
        let (what, todo) = explain(r.problem.as_ref()?);
        return Some((Some((&WARN, AMBER())), what, todo));
    }
    let job = m.writing.first()?;
    Some(if job.summarising {
        (None, "Writing the summary".into(), String::new())
    } else {
        (None, "Writing it up".into(), format!("{}%", job.percent))
    })
}

type Glyph = Option<(&'static Icon, Color)>;

/// A meeting being recorded, small: the clock and how loud you and the others
/// are. Then how far writing it up has come, and where it was saved.
fn meeting(c: &Capsule, look: &Look, (w, h): (f32, f32)) -> El {
    let m = &c.status.meetings;
    let base = el()
        .key("meeting")
        .size(w, h)
        .radius(h.min(38.0) / 2.0)
        .fill(look.card.alpha(0.96))
        .label(spoken_label(c));
    let inner = match meeting_line(c) {
        Some((glyph, said, more)) => {
            let tall = h > 40.0;
            let head = text(said)
                .key("said")
                .font(TextStyle::new(12.5, 550.0))
                .color(INK.alpha(0.95))
                .single_line()
                .truncate();
            let rest = (!more.is_empty()).then(|| {
                text(more)
                    .key("more")
                    .font(TextStyle::new(12.0, 500.0).features("'tnum' 1"))
                    .color(INK.alpha(QUIET))
                    .single_line()
                    .truncate()
            });
            let words = if tall {
                col().gap(2.0).child(head).children(rest)
            } else {
                row()
                    .center_y()
                    .justify_between()
                    .gap(8.0)
                    .child(head)
                    .children(rest)
            };
            row()
                .key("line")
                .center_y()
                .gap(9.0)
                .children(glyph.map(|(g, tint)| icon(g, 15.0).key("glyph").color(tint)))
                .child(words.key("words").grow(1.0).min_w(0.0))
        }
        None => {
            let still = paused(c);
            let bars = m
                .meters
                .levels
                .iter()
                .enumerate()
                .fold(col().key("levels").gap(4.0), |bars, (i, level)| {
                    bars.child(
                        el().key(["you", "others"][i])
                            .size(METER.0, METER.1)
                            .pixels(level),
                    )
                })
                .opacity(if still { 0.4 } else { 1.0 });
            row()
                .key("line")
                .center_y()
                .justify_between()
                .child(
                    text("0:00")
                        .key("clock")
                        .live_text(&m.meters.clock)
                        .w(56.0)
                        .font(TextStyle::new(13.0, 550.0).features("'tnum' 1"))
                        .color(INK.alpha(if still { 0.5 } else { 0.95 })),
                )
                .child(bars)
        }
    };
    base.child(inner.absolute(16.0, 0.0).size(w - 32.0, h))
        .child(rim(c, look, w, h, h.min(38.0) / 2.0))
}

/// The right-click menu while a meeting has the overlay.
fn meeting_menu(c: &Capsule) -> PopupMenu {
    let recording = c.status.meetings.recording.is_some();
    let (id, name) = if paused(c) {
        ("resume", "Resume recording")
    } else {
        ("pause", "Pause recording")
    };
    PopupMenu::new()
        .item(PopupItem::new("finish", "Finish the meeting").enabled(recording))
        .item(PopupItem::new(id, name).enabled(recording))
        .separator()
        .item(PopupItem::new("hide", "Hide until the next meeting"))
        .item(PopupItem::new("open", "Open wrat"))
}

/// What a drag and a right-click do, the same on the capsule and the display.
/// A drag moves it (or, from an edge or corner, resizes it) only when unlocked
/// (`adjusting`). Clicking does not start or stop a take — transcription is
/// triggered strictly by shortcut.
fn interactive(el: El) -> El {
    el.on_hover_change(|c: &mut Capsule, inside, _: &mut Tx| {
        c.hovering = inside;
        if !inside {
            c.hover = Grip::default();
        }
    })
    .on_drag(|c: &mut Capsule, d: &mut Drag, _: &mut Tx| c.drag(d, (c.pointer)(), c.screens))
    .on_pointer_move_local(|c: &mut Capsule, p: rune::PointerEvent, _: &mut Tx| {
        if !c.adjusting {
            c.hover = Grip::default();
            return;
        }
        let (w, h) = c.drawn_shape();
        c.hover = place::grip_at(p.x, p.y, w, h);
    })
    .on_secondary_press(|c: &mut Capsule, press, tx: &mut Tx| {
        if c.meeting().is_some() {
            return tx.popup_menu(
                meeting_menu(c),
                press,
                |c: &mut Capsule, picked, _| match picked {
                    Some("finish") => c.send(Cmd::Meeting(Ask::Finish)),
                    Some("pause") => c.send(Cmd::Meeting(Ask::Pause)),
                    Some("resume") => c.send(Cmd::Meeting(Ask::Resume)),
                    Some("hide") => c.send(Cmd::Meeting(Ask::Hide(true))),
                    Some("open") => {
                        if let Some(open) = &c.open_main {
                            open();
                        }
                    }
                    _ => {}
                },
            );
        }
        let recording = c.status.phase == Phase::Recording;
        let display = c.mode == "stage";
        let menu = PopupMenu::new()
            .item(PopupItem::new("cancel", "Discard this take").enabled(recording))
            .separator()
            .item(PopupItem::new("view", "Next view"))
            .item(PopupItem::new("colors", "Next colors"))
            .item(PopupItem::new(
                "mode",
                if display {
                    "Show as a capsule"
                } else {
                    "Show as a display"
                },
            ))
            .item(PopupItem::new(
                "adjust",
                if c.adjusting {
                    "Lock position"
                } else {
                    "Unlock position"
                },
            ))
            .separator()
            .item(PopupItem::new("open", "Open wrat"));
        tx.popup_menu(menu, press, |c: &mut Capsule, picked, _| match picked {
            Some("cancel") => c.send(Cmd::Cancel),
            Some("view") => c.send(Cmd::NextView),
            Some("colors") => c.send(Cmd::NextColors),
            Some("mode") => {
                if let Some(set_mode) = &c.set_mode {
                    set_mode(None);
                }
            }
            Some("adjust") => {
                let next = !c.adjusting;
                c.adjusting = next;
                if !next {
                    c.held = None;
                    c.hover = Grip::default();
                }
                if let Some(set_adjusting) = &c.set_adjusting {
                    set_adjusting(next);
                }
            }
            Some("open") => {
                if let Some(open) = &c.open_main {
                    open();
                }
            }
            _ => {}
        });
    })
}

/// wrat's mark, the icon's four bars, `tall` points high, each bar its own
/// colour.
pub fn mark(colors: [Color; 4], tall: f32) -> El {
    let wide = (tall / 4.5).max(2.0);
    let mut r = row().key("mark").gap(wide / 2.0).center_y().h(tall);
    for (i, share) in crate::icon::BARS.into_iter().enumerate() {
        r = r.child(
            el().key(format!("bar{i}"))
                .size(wide, (tall * share).max(wide))
                .radius(wide / 2.0)
                .fill(colors[i]),
        );
    }
    r
}

/// A palette's four marks as the logo's colours. On a light background the
/// palest are taken down a little, so no bar disappears into the window.
pub fn marks(pal: &wrat_core::palette::Palette, dark: bool) -> [Color; 4] {
    pal.marks().map(|c| {
        if !dark && wrat_core::palette::luminance(c) > 0.55 {
            srgb(c.map(|v| (v as f32 * 0.72) as u8))
        } else {
            srgb(c)
        }
    })
}

/// "custom=ff4f8b,4d9dff" in a preview spec: a custom palette; anything else
/// is a palette's name.
pub fn preview_theme(spec: &str) -> (String, Vec<String>) {
    match spec.strip_prefix("custom=") {
        Some(list) => (
            wrat_core::palette::CUSTOM.to_string(),
            list.split(',')
                .map(|c| format!("#{}", c.trim_start_matches('#')))
                .collect(),
        ),
        None => (spec.to_string(), Vec::new()),
    }
}

/// Files dropped on the capsule or the display are transcribed, as they are
/// on the main window.
fn droppable(root: El) -> El {
    // A scripted run says where on the desktop it is.
    let root = if crate::session::scripted() {
        root.on_screen_layout(|c: &mut Capsule, r| {
            eprintln!("capsule: on screen at {:?}, {}", r.map(f32::round), c.mode)
        })
    } else {
        root
    };
    root.on_drop_files(|c: &mut Capsule, files, _| {
        if let Some(transcribe) = &c.transcribe {
            transcribe(files.to_vec());
        }
    })
}

/// Under the pointer, the capsule's right end shows it can be pulled wider.
fn pill_grip(h: f32) -> El {
    let tall = (h * 0.4).clamp(10.0, 18.0);
    el().key("grip")
        .size(3.0, tall)
        .radius(1.5)
        .fill(INK.alpha(0.32))
        .pin(None, Some(((h - tall) / 2.0).round()), Some(5.0), None)
}

/// Under the pointer, the display's bottom-right corner shows it can be
/// pulled larger: three dots in a corner.
fn corner_grip() -> El {
    let dot = |key: &'static str, right: f32, bottom: f32| {
        el().key(key)
            .size(3.0, 3.0)
            .radius(1.5)
            .fill(INK.alpha(0.38))
            .pin(None, None, Some(right), Some(bottom))
    };
    el().key("grip")
        .size(20.0, 20.0)
        .pin(None, None, Some(6.0), Some(6.0))
        .child(dot("grip-a", 2.0, 2.0))
        .child(dot("grip-b", 8.0, 2.0))
        .child(dot("grip-c", 2.0, 8.0))
}

/// The pointer over a grip: the shape it would take.
fn grip_cursor(g: Grip) -> Cursor {
    match (g.x, g.y) {
        (0, 0) => Cursor::Grab,
        (0, _) => Cursor::ResizeRow,
        _ => Cursor::ResizeColumn,
    }
}

/// A capsule in each state, for previews and headless snapshots.
pub fn demo(phase: Phase, size: &str, theme: &str, view: &str) -> Capsule {
    let (theme, colors) = preview_theme(theme);
    let mut c = Capsule {
        status: Status {
            phase,
            ..Status::default()
        },
        spoken: Spoken::default(),
        finished: Spoken::default(),
        named: None,
        graph: Pixels::new(),
        clock: LiveText::new("0:07"),
        size: size.to_string(),
        theme,
        colors,
        idle_pill: true,
        hint: "⌃⇧".to_string(),
        tx: None,
        open_main: None,
        mode: "pill".to_string(),
        display: (360.0, 280.0),
        display_pixels: Pixels::new(),
        viz: view.to_string(),
        set_mode: None,
        transcribe: None,
        fit: None,
        told: None,
        mover: None,
        held: None,
        hover: Grip::default(),
        hovering: false,
        adjusting: false,
        set_adjusting: None,
        pointer: place::pointer,
        screens: place::displays,
    };
    c.draw_demo(view, &demo_signals(&c.status.phase, 2.6), false);
    c
}

/// The display on made-up sound, for previews and snapshots.
pub fn demo_display(phase: Phase, view: &str, theme: &str, size: (f32, f32)) -> Capsule {
    let mut c = demo(phase, "medium", theme, view);
    c.mode = "stage".to_string();
    c.display = size;
    c.draw_demo(view, &demo_signals(&c.status.phase, 2.6), false);
    c
}

/// Two made-up voices `at` seconds in, come to rest if the take is over.
pub fn demo_signals(phase: &Phase, at: f32) -> [crate::viz::Signal; 2] {
    let quiet = match phase {
        Phase::Recording => 0.0,
        Phase::Transcribing { polishing: false } => 0.8,
        Phase::Transcribing { polishing: true } => 1.8,
        _ => 3.4,
    };
    [at, at + 1.3].map(|at| {
        let mut s = crate::viz::demo_signal(at);
        let silence = std::iter::repeat_n(0.0, 4096).collect();
        for _ in 0..(quiet * 60.0) as usize {
            s.feed(&silence, 0.0, 1.0 / 60.0);
        }
        s
    })
}

impl Capsule {
    /// Draw `signals` the way the session would: one graph, or both.
    pub fn draw_demo(&mut self, view: &str, signals: &[crate::viz::Signal; 2], both: bool) {
        self.draw_demo_done(view, signals, both, None, self.graph_span());
    }

    /// The same, with this much (0..1) of a done effect over it, or in this
    /// part of the capsule.
    pub fn draw_demo_done(
        &mut self,
        view: &str,
        signals: &[crate::viz::Signal; 2],
        both: bool,
        done: Option<f32>,
        span: Option<Span>,
    ) {
        let pal = wrat_core::palette::resolve(&self.theme, &self.colors);
        let stage = self.mode == "stage";
        let (w, h, scale, to) = if stage {
            let f = display_frame(display_size(self.display));
            (f.w, f.h, f.scale, &self.display_pixels)
        } else {
            let (w, h) = graph_of(self.shape());
            ((w * 2.0) as usize, (h * 2.0) as usize, 2.0, &self.graph)
        };
        let mut canvas = crate::viz::Canvas::default();
        let mut draw = |wide: usize| {
            if both {
                crate::viz::render_pair(&mut canvas, view, signals, &pal, wide, h, scale)
            } else {
                crate::viz::render_on(&mut canvas, view, &signals[0], &pal, wide, h, scale)
            }
        };
        let mut rgba = match span.filter(|_| !stage) {
            Some(span) => span.place((w, h), scale, draw),
            None => draw(w),
        };
        if let Some(done) = done {
            let over = crate::viz::render_done("rings", done, 7, &pal, w, h, scale);
            crate::session::composite(&mut rgba, &over);
        }
        to.set(w as u32, h as u32, rgba);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn inside(r: [f32; 4], of: [f32; 4]) -> bool {
        r[0] >= of[0] - 0.5
            && r[1] >= of[1] - 0.5
            && r[0] + r[2] <= of[0] + of[2] + 0.5
            && r[1] + r[3] <= of[1] + of[3] + 0.5
    }

    /// Nothing was asked of the session. Where the graph goes is not a
    /// request: a new size says it.
    fn nothing_asked(rx: &std::sync::mpsc::Receiver<Cmd>) -> bool {
        rx.try_iter().all(|cmd| matches!(cmd, Cmd::CapsuleGraph(_)))
    }

    fn runtime(c: Capsule, room: (f32, f32)) -> rune::Runtime<Capsule> {
        let mut rt = rune::Runtime::new(c, view, room, rune::Env::new(true, 2.0));
        rt.frame(0.0);
        rt
    }

    /// The style, the clean key's mark and the hands-free lock show while a
    /// take records, inside the shape and clear of the clock, at every size.
    #[test]
    fn what_is_said_about_a_take_fits_beside_the_clock() {
        let sizes = [
            ("pill", (196.0, 34.0)),
            ("pill", (256.0, 42.0)),
            ("pill", (348.0, 52.0)),
            ("pill", (560.0, 64.0)),
            ("stage", (220.0, 160.0)),
            ("stage", (300.0, 230.0)),
            ("stage", (540.0, 382.0)),
            ("stage", (640.0, 480.0)),
        ];
        for (mode, size) in sizes {
            let mut c = demo(Phase::Recording, "medium", "magma", "wave");
            c.mode = mode.into();
            c.fit = Some(size);
            c.display = size;
            c.status.destination = "audio → Groq · text → OpenRouter".into();
            let mut rt = runtime(c, (size.0 + 28.0, size.1 + 28.0));
            assert!(rt.find("style-Email").is_none(), "no rewrite, no style");
            assert!(rt.find("locked").is_none() && rt.find("marked").is_none());
            rt.state.status.style = Some("Email".into());
            rt.state.status.locked = true;
            rt.state.status.marked = true;
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            let card = if mode == "pill" { "pill" } else { "display" };
            let (card, _) = rt.presented(card).unwrap();
            let (clock, _) = rt.presented("clock").unwrap();
            assert!(inside(clock, card), "{mode} {size:?}: {clock:?}");
            for key in ["locked", "marked"] {
                let (r, _) = rt.presented(key).unwrap();
                assert!(inside(r, card), "{mode} {size:?} {key}: {r:?} in {card:?}");
                assert!(
                    r[0] >= clock[0] + clock[2] || r[0] + r[2] <= clock[0],
                    "{mode} {size:?} {key}: {r:?} over the clock {clock:?}"
                );
            }
            if let Some((r, _)) = rt.presented("style-Email") {
                assert!(inside(r, card), "{mode} {size:?}: {r:?} in {card:?}");
            } else {
                assert!(size.0 < 256.0, "{mode} {size:?}: room for the style");
            }
            let icon = rt.presented("destination").is_some();
            assert_eq!(icon, mode == "stage" || size.0 >= 320.0, "{mode} {size:?}");
        }
    }

    /// On the capsule nothing lies on anything else: the graph, the words,
    /// what is said about the take and the clock follow each other. The graph
    /// goes while the take is worked on, and the style's name goes before
    /// the words do.
    #[test]
    fn the_graph_and_the_words_have_their_own_room() {
        for size in [(196.0, 34.0), (256.0, 42.0), (348.0, 52.0), (560.0, 64.0)] {
            for flags in 0..8 {
                for phase in [
                    Phase::Recording,
                    Phase::Transcribing { polishing: false },
                    Phase::Transcribing { polishing: true },
                ] {
                    let on = |bit: i32| flags & bit != 0;
                    let mut c = demo(phase.clone(), "medium", "magma", "wave");
                    c.fit = Some(size);
                    c.status.style = on(1).then(|| "Email".into());
                    (c.status.locked, c.status.marked) = (on(2), on(2));
                    if on(4) {
                        c.hear(&spoken::demo(spoken::SAMPLE, 60.0));
                    }
                    let span = c.graph_span();
                    let what = format!("{size:?} {flags} {phase:?}");
                    let rt = runtime(c, (size.0 + 28.0, size.1 + 28.0));
                    let at = |key: &str| rt.presented(key).map(|(r, _)| (r[0], r[0] + r[2]));
                    let card = at("pill").unwrap();
                    let words = at("words").or(at("label"));
                    assert_eq!(
                        span.is_some(),
                        phase == Phase::Recording,
                        "{what}: the graph"
                    );
                    let mut row = vec![at("dot").or(at("dot-after")).unwrap()];
                    row.extend(span.map(|s| (card.0 + s.from, card.0 + s.to)));
                    row.extend(words);
                    row.extend(at("aside"));
                    row.push(at("clock").unwrap());
                    for pair in row.windows(2) {
                        // The graph's ends are faded, so it may touch.
                        assert!(pair[0].1 <= pair[1].0 + 0.5, "{what}: {row:?}");
                    }
                    assert!(row.last().unwrap().1 <= card.1, "{what}: {row:?}");
                    if phase != Phase::Recording {
                        assert!(words.is_some(), "{what}: neither words nor a label");
                    } else if on(4) && (size.0 >= 256.0 || !on(2)) {
                        assert!(at("words").is_some(), "{what}: no words");
                    }
                    if let (Some(w), true) = (at("words"), at("style-Email").is_some()) {
                        assert!(
                            w.1 - w.0 >= TICKER_GOOD,
                            "{what}: the name before the words"
                        );
                    }
                }
            }
        }
    }

    /// The session is told once when the words come, and once when the next
    /// take has none yet.
    #[test]
    fn the_session_hears_where_the_graph_goes() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut c = demo(Phase::Idle, "medium", "magma", "wave");
        c.tx = Some(tx);
        let takes = |c: &mut Capsule, phase: Phase| {
            let mut s = c.status.clone();
            s.phase = phase;
            c.set_status(s);
            rx.try_iter()
                .map(|cmd| match cmd {
                    Cmd::CapsuleGraph(span) => span.to - span.from,
                    _ => panic!("something else was asked"),
                })
                .collect::<Vec<f32>>()
        };
        let whole = takes(&mut c, Phase::Recording);
        assert_eq!(whole.len(), 1);
        c.hear(&spoken::demo(spoken::SAMPLE, 5.0));
        c.hear(&spoken::demo(spoken::SAMPLE, 6.0));
        assert_eq!(takes(&mut c, Phase::Recording), [strip(256.0)]);
        assert!(takes(&mut c, Phase::Transcribing { polishing: false }).is_empty());
        takes(&mut c, Phase::Idle);
        assert_eq!(takes(&mut c, Phase::Recording), whole);
    }

    /// The graph moves over in small steps, gets there, and keeps to its
    /// place on the picture.
    #[test]
    fn the_graph_eases_into_its_place() {
        let (mut now, end) = (
            Span {
                from: 26.0,
                to: 200.0,
                fade: 26.0,
            },
            Span {
                from: 30.0,
                to: 74.0,
                fade: 7.0,
            },
        );
        let mut steps = 0;
        while now != end {
            let next = now.toward(end, 1.0 / 30.0);
            assert!(next.to < now.to && next.to >= end.to && now.to - next.to < 60.0);
            now = next;
            steps += 1;
        }
        assert!((4..30).contains(&steps), "{steps} steps");
        let (w, h) = (400, 4);
        let px = end.place((w, h), 2.0, |wide| vec![255; wide * h * 4]);
        let seen = |x: usize| px[(w + x) * 4 + 3];
        assert!(seen(59) == 0 && seen(148) == 0, "outside its place");
        assert!(seen(60) < 40 && seen(147) < 40 && seen(104) == 255);
    }

    /// The pointer on an icon brings up its name, and only while it is there.
    #[test]
    fn an_icon_says_its_name_under_the_pointer() {
        let mut c = demo_display(Phase::Recording, "wave", "magma", (540.0, 382.0));
        c.status.destination = "audio → Groq · text → Groq".into();
        c.status.style = Some("Email".into());
        let mut rt = runtime(c, (540.0, 382.0));
        let ([x, y, w, h], _) = rt.presented("destination").unwrap();
        assert!(rt.find("icon-name-Groq").is_none());
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.find("icon-name-Groq").is_some());
        rt.pointer_move(200.0, 200.0);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.named, None);
    }

    /// At every size the words stay on the card, under the status line; the
    /// text a take became takes their place.
    #[test]
    fn the_words_stay_on_the_card() {
        for size in [
            (220.0, 160.0),
            (300.0, 220.0),
            (380.0, 290.0),
            (540.0, 382.0),
            (640.0, 480.0),
            (640.0, 160.0),
            (220.0, 480.0),
        ] {
            let mut c = demo_display(Phase::Recording, "wave", "magma", size);
            c.hear(&spoken::demo(spoken::SAMPLE, 60.0));
            let mut rt = runtime(c, size);
            for key in ["said", "final"] {
                let (card, _) = rt.presented("display").unwrap();
                let (words, _) = rt.presented(key).unwrap();
                assert!(inside(words, card), "{size:?} {key}: {words:?}");
                assert!(words[1] >= 40.0, "{size:?} {key}: {words:?} on the status");
                let mut s = rt.state.status.clone();
                s.phase = Phase::Done { pasted: true };
                s.last = Some("Something else that was said, twice over.".into());
                rt.state.set_status(s);
                rt.invalidate();
                rt.frame(1.0 / 60.0);
            }
        }
    }

    /// Under Reduce Motion a new line is where it belongs in the frame it
    /// arrives, and the line along the bottom edge does not travel.
    #[test]
    fn nothing_moves_under_reduce_motion() {
        let still = |reduced: bool| {
            let mut c = demo_display(Phase::Recording, "wave", "magma", (540.0, 382.0));
            c.hear(&spoken::demo("One two three four", 60.0));
            let mut rt = rune::Runtime::new(c, view, (568.0, 410.0), rune::Env::new(true, 2.0));
            rt.set_system_reduced_motion(reduced);
            rt.frame(0.0);
            rt.update(|c: &mut Capsule, tx| {
                c.hear(&spoken::demo(spoken::SAMPLE, 60.0));
                tx.animated();
            });
            let mut seen = Vec::new();
            for i in 1..60 {
                rt.frame(i as f64 / 60.0);
                seen.push(rt.presented("w37.0"));
            }
            let mut s = rt.state.status.clone();
            s.phase = Phase::Transcribing { polishing: false };
            rt.state.set_status(s);
            rt.invalidate();
            rt.frame(1.1);
            (
                seen.windows(2).all(|p| p[0] == p[1]),
                rt.find("run").is_none(),
            )
        };
        assert_eq!(still(true), (true, true));
        assert_eq!(still(false), (false, false), "it moves otherwise");
    }

    #[test]
    fn a_new_take_starts_without_the_words_of_the_last() {
        let mut c = demo_display(Phase::Recording, "wave", "magma", (540.0, 382.0));
        assert!(c.hear(&spoken::demo(spoken::SAMPLE, 5.0)));
        assert!(!c.hear(&spoken::demo(spoken::SAMPLE, 5.0)), "no news");
        let mut to = |phase: Phase| {
            let status = Status {
                phase,
                last: Some("Done and dusted.".into()),
                ..Status::default()
            };
            c.set_status(status);
            (c.spoken.is_empty(), c.finished.is_empty())
        };
        assert_eq!(to(Phase::Transcribing { polishing: false }), (false, true));
        assert_eq!(to(Phase::Done { pasted: false }), (false, false));
        assert_eq!(to(Phase::Idle), (false, true));
        assert_eq!(to(Phase::Recording), (true, true));
    }

    #[test]
    fn a_failure_says_what_happened_and_what_to_do() {
        for (why, what, todo) in [
            (
                "No speech detected.",
                "No speech heard.",
                "Check which microphone is chosen under Speech.",
            ),
            (
                "Groq request failed: dns error. Your recording is safe: /x/y.wav",
                "Could not reach Groq.",
                "The recording is kept under History.",
            ),
            (
                "Groq returned HTTP 401: {\"error\":\"bad key\"}",
                "Groq refused the API key.",
                "Check the key under Speech.",
            ),
            (
                "Nothing was captured. Allow Wrat Audio under Privacy & Security > System Audio Recording.",
                "Nothing was captured.",
                "Allow Wrat Audio under Privacy & Security > System Audio Recording.",
            ),
            (
                crate::session::EDIT_NEEDS_REWRITE,
                "Edit selection needs an AI rewrite.",
                "Choose one under Post-processing.",
            ),
            ("no input devices found", "No input devices found.", ""),
            ("", "", ""),
        ] {
            assert_eq!(explain(why), (what.to_string(), todo.to_string()), "{why}");
        }
    }

    #[test]
    fn the_icon_knows_where_a_take_goes() {
        for (destination, cloud, name) in [
            ("on this Mac", false, "On this Mac"),
            ("audio → on this Mac · text → Groq", true, "Text to Groq"),
            ("audio → Groq", true, "Groq"),
            ("audio → Groq · text → Groq", true, "Groq"),
            (
                "audio → Groq · text → OpenRouter",
                true,
                "audio to Groq, text to OpenRouter",
            ),
        ] {
            assert_eq!(goes_to(destination), (cloud, name.to_string()));
        }
    }

    /// Where the stand-in pointer is on the desktop.
    static POINTER: Mutex<(f32, f32)> = Mutex::new((0.0, 0.0));
    /// Where the window was told to go.
    static MOVED: Mutex<Vec<Moved>> = Mutex::new(Vec::new());

    /// A drag moves it, from an edge resizes it, and is never a click: no
    /// take starts or stops. A click without moving is still a click.
    #[test]
    fn a_drag_moves_or_resizes_and_is_never_a_click() {
        for mode in ["pill", "stage"] {
            let mut c = demo(Phase::Recording, "medium", "magma", "wave");
            c.mode = mode.into();
            c.adjusting = true;
            let (tx, rx) = std::sync::mpsc::channel();
            c.tx = Some(tx);
            c.pointer = || Some(*POINTER.lock().unwrap());
            c.screens = || vec![[0.0, 0.0, 1512.0, 982.0]];
            c.mover = Some(Arc::new(|m| MOVED.lock().unwrap().push(m)));
            let (w, h) = c.shape();
            let mut rt = rune::Runtime::new(c, view, (w, h), rune::Env::new(true, 2.0));
            rt.frame(0.0);
            // The window is at (500, 300) on the desktop: the pointer there
            // is the window's point plus that.
            let at = |x: f32, y: f32| *POINTER.lock().unwrap() = (500.0 + x, 300.0 + y);
            MOVED.lock().unwrap().clear();
            // Moved by its middle, 40 right and 30 down.
            // Rune runs the handlers on the next frame: one per step.
            let step = |rt: &mut rune::Runtime<Capsule>| rt.frame(1.0 / 60.0);
            at(w / 2.0, h / 2.0);
            rt.pointer_down(w / 2.0, h / 2.0);
            step(&mut rt);
            at(w / 2.0 + 40.0, h / 2.0 + 30.0);
            rt.pointer_move(w / 2.0 + 1.0, h / 2.0 + 1.0);
            step(&mut rt);
            rt.pointer_up(w / 2.0 + 1.0, h / 2.0 + 1.0);
            step(&mut rt);
            let moved = MOVED.lock().unwrap().clone();
            assert_eq!(
                moved,
                vec![
                    Moved::To([540.0, 330.0, w, h]),
                    Moved::Done(Some([540.0, 330.0, w, h]))
                ],
                "{mode}"
            );
            assert!(nothing_asked(&rx), "{mode}: a drag is not a click");
            // Resized from the right edge: wider, the left edge stays.
            MOVED.lock().unwrap().clear();
            at(w - 2.0, h / 2.0);
            rt.pointer_down(w - 2.0, h / 2.0);
            step(&mut rt);
            at(w + 58.0, h / 2.0);
            rt.pointer_move(w - 1.0, h / 2.0);
            step(&mut rt);
            rt.pointer_up(w - 1.0, h / 2.0);
            step(&mut rt);
            assert_eq!(
                MOVED.lock().unwrap().last(),
                Some(&Moved::Done(Some([500.0, 300.0, w + 60.0, h]))),
                "{mode}"
            );
            assert_eq!(
                rt.state.shape(),
                (w + 60.0, h),
                "{mode}: drawn at the new size"
            );
            assert!(nothing_asked(&rx));
            // A click that doesn't move never triggers transcription (shortcut only).
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            at(30.0, h / 2.0);
            rt.pointer_down(30.0, h / 2.0);
            step(&mut rt);
            rt.pointer_up(30.0, h / 2.0);
            step(&mut rt);
            assert!(
                nothing_asked(&rx),
                "{mode}: clicking the floating overlay must not toggle transcription"
            );
        }
    }

    /// Both the idle floating pill and the display's visual corner grip resize
    /// smoothly, and clicking never starts or stops a take.
    #[test]
    fn idle_pill_and_display_corner_grip_both_resize_without_toggling() {
        let step = |rt: &mut rune::Runtime<Capsule>| rt.frame(1.0 / 60.0);
        let at = |x: f32, y: f32| *POINTER.lock().unwrap() = (500.0 + x, 300.0 + y);

        // 1. Idle floating pill: dragging its right edge resizes it when unlocked.
        let mut c = demo(Phase::Idle, "medium", "magma", "wave");
        c.adjusting = true;
        let (tx, rx) = std::sync::mpsc::channel();
        c.tx = Some(tx);
        c.pointer = || Some(*POINTER.lock().unwrap());
        c.screens = || vec![[0.0, 0.0, 1512.0, 982.0]];
        c.mover = Some(Arc::new(|m| MOVED.lock().unwrap().push(m)));
        let (w, h) = c.shape();
        let (pw, ph) = c.drawn_shape();
        assert!(pw < w, "idle pill starts narrower than its window");
        let mut rt = rune::Runtime::new(c, view, (w, h), rune::Env::new(true, 2.0));
        rt.frame(0.0);
        // The idle pill is centred inside the (w, h) window.
        let pill_right_x = (w - pw) / 2.0 + pw - 4.0;
        let pill_mid_y = h / 2.0;
        MOVED.lock().unwrap().clear();
        at(pill_right_x, pill_mid_y);
        rt.pointer_down(pill_right_x, pill_mid_y);
        step(&mut rt);
        at(pill_right_x + 50.0, pill_mid_y);
        rt.pointer_move(pill_right_x + 1.0, pill_mid_y);
        step(&mut rt);
        rt.pointer_up(pill_right_x + 1.0, pill_mid_y);
        step(&mut rt);
        assert_eq!(
            MOVED.lock().unwrap().last(),
            Some(&Moved::Done(Some([500.0, 300.0, w + 50.0, h]))),
            "idle pill resizes from its right edge"
        );
        assert_eq!(rt.state.shape(), (w + 50.0, h));
        // Clicking the idle pill does not start dictation.
        at(w / 2.0, h / 2.0);
        rt.pointer_down(w / 2.0, h / 2.0);
        step(&mut rt);
        rt.pointer_up(w / 2.0, h / 2.0);
        step(&mut rt);
        assert!(nothing_asked(&rx), "idle click must not transcribe");
        let _ = ph;

        // 2. Display card: dragging the visual 3-dot corner grip resizes both axes.
        let mut c = demo_display(Phase::Recording, "rings", "magma", (360.0, 280.0));
        c.adjusting = true;
        let (tx, rx) = std::sync::mpsc::channel();
        c.tx = Some(tx);
        c.pointer = || Some(*POINTER.lock().unwrap());
        c.screens = || vec![[0.0, 0.0, 1512.0, 982.0]];
        c.mover = Some(Arc::new(|m| MOVED.lock().unwrap().push(m)));
        let (dw, dh) = c.shape();
        let mut rt = rune::Runtime::new(c, view, (dw, dh), rune::Env::new(true, 2.0));
        rt.frame(0.0);
        MOVED.lock().unwrap().clear();
        // Grab right on the 3-dot corner grip (12px in from bottom-right).
        at(dw - 12.0, dh - 12.0);
        rt.pointer_down(dw - 12.0, dh - 12.0);
        step(&mut rt);
        at(dw + 38.0, dh + 18.0);
        rt.pointer_move(dw - 10.0, dh - 10.0);
        step(&mut rt);
        rt.pointer_up(dw - 10.0, dh - 10.0);
        step(&mut rt);
        assert_eq!(
            MOVED.lock().unwrap().last(),
            Some(&Moved::Done(Some([500.0, 300.0, dw + 50.0, dh + 30.0]))),
            "display corner grip resizes both width and height"
        );
        assert_eq!(rt.state.shape(), (dw + 50.0, dh + 30.0));
        assert!(nothing_asked(&rx));
    }

    /// When locked (`adjusting == false`, the default), the floating overlay
    /// shows no resize grips and ignores accidental drags or edge resizes.
    #[test]
    fn locked_overlay_ignores_drag_and_hides_grips() {
        let step = |rt: &mut rune::Runtime<Capsule>| rt.frame(1.0 / 60.0);
        let at = |x: f32, y: f32| *POINTER.lock().unwrap() = (500.0 + x, 300.0 + y);
        for mode in ["pill", "stage"] {
            let mut c = demo(Phase::Recording, "medium", "magma", "wave");
            c.mode = mode.into();
            c.hovering = true;
            assert!(!c.adjusting, "{mode}: locked by default");
            let (tx, rx) = std::sync::mpsc::channel();
            c.tx = Some(tx);
            let local_moved = Arc::new(Mutex::new(Vec::new()));
            let sink = local_moved.clone();
            c.pointer = || Some(*POINTER.lock().unwrap());
            c.screens = || vec![[0.0, 0.0, 1512.0, 982.0]];
            c.mover = Some(Arc::new(move |m| sink.lock().unwrap().push(m)));
            let (w, h) = c.shape();
            let mut rt = rune::Runtime::new(c, view, (w, h), rune::Env::new(true, 2.0));
            rt.frame(0.0);
            assert!(
                rt.find("grip").is_none(),
                "{mode}: no resize grip while locked"
            );
            assert_eq!(rt.state.cursor(), Cursor::Default);

            // Attempt to drag the body and the right edge: both are ignored.
            at(w / 2.0, h / 2.0);
            rt.pointer_down(w / 2.0, h / 2.0);
            step(&mut rt);
            at(w / 2.0 + 40.0, h / 2.0 + 30.0);
            rt.pointer_move(w / 2.0 + 1.0, h / 2.0 + 1.0);
            step(&mut rt);
            rt.pointer_up(w / 2.0 + 1.0, h / 2.0 + 1.0);
            step(&mut rt);
            at(w - 2.0, h / 2.0);
            rt.pointer_down(w - 2.0, h / 2.0);
            step(&mut rt);
            at(w + 58.0, h / 2.0);
            rt.pointer_move(w - 1.0, h / 2.0);
            step(&mut rt);
            rt.pointer_up(w - 1.0, h / 2.0);
            step(&mut rt);
            assert!(
                local_moved.lock().unwrap().is_empty(),
                "{mode}: no move/resize while locked"
            );
            assert_eq!(rt.state.shape(), (w, h));
            assert!(nothing_asked(&rx));

            // Unlocking shows the grip.
            rt.state.adjusting = true;
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            assert!(
                rt.find("grip").is_some(),
                "{mode}: grip shows once unlocked"
            );
        }
    }

    /// Files dropped on the capsule, or on the display, go to be transcribed.
    #[test]
    fn files_dropped_on_the_capsule_are_transcribed() {
        static GOT: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());
        for mode in ["pill", "stage"] {
            let mut c = demo(Phase::Recording, "medium", "magma", "wave");
            c.mode = mode.into();
            c.adjusting = true;
            c.transcribe = Some(Arc::new(|files| GOT.lock().unwrap().extend(files)));
            let mut rt = rune::Runtime::new(c, view, (300.0, 200.0), rune::Env::new(true, 2.0));
            rt.frame(0.0);
            rt.drop_files(vec!["/tmp/x.wav".into()], Some((150.0, 100.0)));
            rt.frame(1.0 / 60.0);
            assert_eq!(
                GOT.lock().unwrap().drain(..).collect::<Vec<_>>(),
                vec![std::path::PathBuf::from("/tmp/x.wav")],
                "{mode}"
            );
        }
    }
}
