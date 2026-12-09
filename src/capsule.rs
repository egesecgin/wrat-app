//! The capsule: the small floating pill that is all of wrat you see while you
//! talk. It sits above every app on the edge you chose, never takes focus (so
//! the app you are dictating into stays the app you are typing in), and tells
//! you three things: it hears you, how long you have been going, and what
//! became of your words.

use crate::place::{self, Grip, Rect};
use crate::session::{
    Cmd, DISPLAY_BAR, DISPLAY_PAD, Phase, Status, capsule_graph, capsule_size, display_graph,
    display_size, graph_of,
};
use rune::tok::{TextStyle, type_};
use rune::{
    Color, Cursor, Cx, Drag, El, LiveText, LoopSpec, Pixels, PopupItem, PopupMenu, Tx, col, el,
    row, text,
};

use std::sync::Arc;
use std::sync::mpsc::Sender;

pub struct Capsule {
    pub status: Status,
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
    pub set_mode: Option<Arc<dyn Fn(Option<&'static str>) + Send + Sync>>,
    /// Transcribe files dropped on it.
    pub transcribe: Option<Arc<dyn Fn(Vec<std::path::PathBuf>) + Send + Sync>>,
    /// The capsule's size when it was dragged to one; None is the preset
    /// `size` names. (The display's is `display`.)
    pub fit: Option<(f32, f32)>,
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
const TABULAR: TextStyle = TextStyle::new(12.5, 550.0).features("'tnum' 1");

pub fn view(c: &Capsule, _: &mut Cx<Capsule>) -> El {
    let (w, h) = c.shape();
    let pal = wrat_core::palette::resolve(&c.theme, &c.colors);
    let accent = srgb(pal.rgb(0.85));
    if c.mode == "stage" {
        return droppable(
            col()
                .key("capsule")
                .w_full()
                .h_full()
                .center()
                .child(display(c, accent)),
        );
    }
    let big = h >= 48.0;
    let words = if big { type_::BODY } else { type_::LABEL };
    let body = state(c, accent, words, || {
        let (gw, gh) = graph_of((w, h));
        // The style the words will be written in takes its room from the graph.
        let tag = c
            .status
            .style
            .as_deref()
            .map(|name| style_tag(name, accent, c.status.marked));
        let gw = gw
            - c.status
                .style
                .as_deref()
                .map_or(0.0, |n| tag_width(n) + 9.0);
        // Locked on hands-free: the dot gets a ring, and says so in words
        // where the graph can spare the room.
        let spare = c.status.locked && gw - (tag_width(LOCKED) + 9.0) >= 60.0;
        let lock = spare.then(|| lock_tag(accent));
        let gw = if spare {
            gw - (tag_width(LOCKED) + 9.0)
        } else {
            gw
        };
        row()
            .key("recording")
            .center_y()
            .gap(9.0)
            .child(if c.status.locked {
                locked_dot(accent)
            } else {
                recording_dot()
            })
            .child(el().key("graph").size(gw, gh).pixels(&c.graph))
            .children(lock)
            .children(tag)
            .child(
                row().key("clock-box").w(34.0).justify_end().child(
                    text("0:00")
                        .key("clock")
                        .live_text(&c.clock)
                        .font(TABULAR)
                        .color(INK.alpha(0.92)),
                ),
            )
    })
    .w_full()
    .h_full();

    // Between takes the pill is smaller: present, not in the way.
    let idle = c.status.phase == Phase::Idle && !c.resizing();
    let (pw, ph) = c.drawn_shape();
    let pill = row()
        .key("pill")
        .label(match c.status.phase {
            Phase::Recording => "Recording",
            Phase::Transcribing { .. } => "Transcribing",
            _ => "wrat",
        })
        .size(pw, ph)
        .px(if idle { 12.0 } else { 14.0 })
        .radius(ph / 2.0)
        .fill(rune::oklch(0.16, 0.012, 285.0).alpha(0.96))
        .border(
            1.0,
            if c.adjusting {
                accent.alpha(0.55)
            } else {
                INK.alpha(0.13)
            },
        )
        .shadow(6.0, 18.0, Color::BLACK.alpha(0.35))
        .motion(rune::tok::motion::SNAPPY)
        .child(body)
        .children(c.adjusting.then(|| pill_grip(ph)));
    droppable(
        col()
            .key("capsule")
            .w_full()
            .h_full()
            .center()
            .child(interactive(pill.cursor(c.cursor()))),
    )
}

/// What a take is doing, as one centred row: the same on the capsule and the
/// display, in `words`. Recording
/// looks different on each, so the caller draws that.
fn state(c: &Capsule, accent: Color, words: TextStyle, recording: impl FnOnce() -> El) -> El {
    match &c.status.phase {
        Phase::Recording => recording(),
        Phase::Transcribing { polishing } => {
            row().key("working").gap(10.0).child(dots(accent)).child(
                text(if *polishing {
                    "Cleaning up"
                } else {
                    "Transcribing"
                })
                .key("label")
                .font(words)
                .color(INK.alpha(0.92)),
            )
        }
        Phase::Done { pasted } => row()
            .key("done")
            .gap(8.0)
            .child(badge("✓", rune::oklch(0.74, 0.17, 150.0)))
            .child(
                text(if *pasted { "Pasted" } else { "Copied" })
                    .key("label")
                    .font(words)
                    .color(INK.alpha(0.95)),
            )
            .children(c.status.warning.as_ref().map(|_| {
                // Something minor went wrong (could not paste): the main
                // window has the sentence, this is just the flag.
                el().key("flag")
                    .size(6.0, 6.0)
                    .radius(3.0)
                    .fill(rune::oklch(0.8, 0.15, 80.0))
            })),
        Phase::Failed(why) => row()
            .key("failed")
            .gap(8.0)
            .child(badge("!", rune::oklch(0.8, 0.15, 80.0)))
            .child(
                text(short(why))
                    .key("label")
                    .font(words)
                    .color(INK.alpha(0.92))
                    .truncate(),
            ),
        Phase::Idle => row()
            .key("idle")
            .gap(8.0)
            .child(mark(
                marks(&wrat_core::palette::resolve(&c.theme, &c.colors), true),
                13.0,
            ))
            .child(text("wrat").key("label").font(words).color(INK.alpha(0.9)))
            .children((!c.hint.is_empty()).then(|| {
                text(c.hint.clone())
                    .key("hint")
                    .font(words)
                    .color(INK.alpha(0.5))
            })),
    }
    .center()
}

/// Points. How wide a style's tag is drawn.
fn tag_width(name: &str) -> f32 {
    name.chars().count() as f32 * 6.4 + 14.0
}

/// The style a take is written in, as a small tag: "Email". `marked`: the
/// clean key was pressed for it.
fn style_tag(name: &str, accent: Color, marked: bool) -> El {
    row()
        .key("style")
        .label(if marked {
            format!("Will be cleaned, written as {name}")
        } else {
            format!("Written as {name}")
        })
        .w(tag_width(name))
        .h(18.0)
        .center()
        .radius(9.0)
        .fill(accent.alpha(0.22))
        .child(
            text(name.to_string())
                .font(TextStyle::new(10.5, 650.0))
                .color(INK.alpha(0.92)),
        )
}

/// What a take locked on hands-free says.
const LOCKED: &str = "Hands-free";

/// The take goes on by itself until the next press.
fn lock_tag(accent: Color) -> El {
    row()
        .key("locked")
        .label("Recording hands-free")
        .w(tag_width(LOCKED))
        .h(18.0)
        .center()
        .radius(9.0)
        .border(1.0, accent.alpha(0.6))
        .child(
            text(LOCKED)
                .font(TextStyle::new(10.5, 650.0))
                .color(INK.alpha(0.92)),
        )
}

/// The recording dot of a take locked on hands-free: steady, in a ring.
fn locked_dot(accent: Color) -> El {
    el().key("dot-locked")
        .label("Recording hands-free")
        .size(14.0, 14.0)
        .radius(7.0)
        .border(1.5, accent)
        .center()
        .child(
            el().key("dot")
                .size(7.0, 7.0)
                .radius(3.5)
                .fill(rune::oklch(0.66, 0.22, 25.0)),
        )
}

fn recording_dot() -> El {
    el().key("dot")
        .size(8.0, 8.0)
        .radius(4.0)
        .fill(rune::oklch(0.66, 0.22, 25.0))
        .looping(LoopSpec::opacity(1.2, 0.0, 0.35, 1.0))
}

/// Points. The display's words, larger as the display is.
fn display_words(width: f32) -> f32 {
    match width {
        w if w < 330.0 => 12.5,
        w if w < 460.0 => 13.5,
        _ => 15.5,
    }
}

/// Points. Narrower than this, where a take goes is left off the display.
const DESTINATION_MIN: f32 = 110.0;

/// The display: the graph with room to move, the state on a strip under it.
fn display(c: &Capsule, accent: Color) -> El {
    let (w, h) = display_size(c.display);
    let (gw, gh) = display_graph(c.display);
    let px = display_words(w);
    let (words, figures) = (
        TextStyle::new(px, 500.0),
        TextStyle::new(px, 550.0).features("'tnum' 1"),
    );
    // The row never runs past the card: the dot, the clock and the tags keep
    // their size, where the take goes has what is left, cut short, and goes
    // when what is left could not say anything.
    let room = w - 28.0;
    let tags = 12.0
        + 8.0
        + px * 2.6
        + if c.status.locked {
            tag_width(LOCKED) + 8.0
        } else {
            0.0
        }
        + c.status
            .style
            .as_deref()
            .map_or(0.0, |n| tag_width(n) + 8.0);
    let destination = (!c.status.destination.is_empty() && room - tags - 8.0 >= DESTINATION_MIN)
        .then(|| {
            text(c.status.destination.clone())
                .key("destination")
                .font(TextStyle::new(px - 2.0, 500.0))
                .color(INK.alpha(0.6))
                .truncate()
                .shrink()
        });
    let state = state(c, accent, words, || {
        row()
            .key("recording")
            .gap(8.0)
            .center()
            .max_w(room)
            .child(if c.status.locked {
                locked_dot(accent)
            } else {
                recording_dot()
            })
            .child(
                text("0:00")
                    .key("clock")
                    .live_text(&c.clock)
                    .font(figures)
                    .color(INK.alpha(0.92)),
            )
            .children(c.status.locked.then(|| lock_tag(accent)))
            .children(
                c.status
                    .style
                    .as_deref()
                    .map(|name| style_tag(name, accent, c.status.marked)),
            )
            .children(destination)
    });
    let card = col()
        .key("display")
        .label(match c.status.phase {
            Phase::Recording => "Recording",
            Phase::Transcribing { .. } => "Transcribing",
            _ => "wrat",
        })
        .size(w, h)
        .radius(20.0)
        .fill(rune::oklch(0.15, 0.012, 285.0).alpha(0.97))
        .border(
            1.0,
            if c.adjusting {
                accent.alpha(0.55)
            } else {
                INK.alpha(0.13)
            },
        )
        .shadow(6.0, 18.0, Color::BLACK.alpha(0.35))
        .items_center()
        .child(el().key("top").h(DISPLAY_PAD).w_full())
        .child(el().key("graph").size(gw, gh).pixels(&c.display_pixels))
        .child(
            row()
                .key("bar")
                .h(DISPLAY_BAR)
                .w_full()
                .px(14.0)
                .center()
                .child(state),
        )
        .children(c.adjusting.then(corner_grip))
        .cursor(c.cursor());
    interactive(card)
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

/// Three dots taking turns, the universal "working on it".
fn dots(color: Color) -> El {
    let mut r = row().key("dots").gap(4.0).center_y();
    for i in 0..3 {
        r = r.child(
            el().key(format!("dot{i}"))
                .size(5.0, 5.0)
                .radius(2.5)
                .fill(color)
                .looping(LoopSpec::opacity(0.9, i as f64 * 0.18, 0.25, 1.0)),
        );
    }
    r
}

fn badge(glyph: &'static str, color: Color) -> El {
    el().key("badge")
        .size(18.0, 18.0)
        .radius(9.0)
        .fill(color.alpha(0.22))
        .center()
        .child(text(glyph).font(TextStyle::new(11.5, 700.0)).color(color))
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

/// Errors are sentences; the capsule has room for a few words.
fn short(why: &str) -> String {
    let first = why.split(['.', ':', '(']).next().unwrap_or(why).trim();
    let mut out: String = first.chars().take(46).collect();
    if first.chars().count() > 46 {
        out.push('…');
    }
    out
}

/// A capsule in each state, for previews and headless snapshots.
/// Files dropped on the capsule or the display are transcribed, as they are
/// on the main window.
fn droppable(root: El) -> El {
    // A scripted run (`WRAT_STAND_IN`) says where on the desktop it is.
    let root = if crate::session::stand_in_words().is_some() {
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

pub fn demo(phase: Phase, size: &str, theme: &str, view: &str) -> Capsule {
    let (theme, colors) = preview_theme(theme);
    let pal = wrat_core::palette::resolve(&theme, &colors);
    let (gw, gh) = capsule_graph(size);
    let graph = Pixels::new();
    let signal = crate::viz::demo_signal(2.6);
    let (pw, ph) = ((gw * 2.0) as usize, (gh * 2.0) as usize);
    graph.set(
        pw as u32,
        ph as u32,
        crate::viz::render(view, &signal, &pal, pw, ph, 2.0),
    );
    Capsule {
        status: Status {
            phase,
            ..Status::default()
        },
        graph,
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
        set_mode: None,
        transcribe: None,
        fit: None,
        mover: None,
        held: None,
        hover: Grip::default(),
        hovering: false,
        adjusting: false,
        set_adjusting: None,
        pointer: place::pointer,
        screens: place::displays,
    }
}

/// The display on made-up sound, for previews and snapshots.
pub fn demo_display(phase: Phase, view: &str, theme: &str, size: (f32, f32)) -> Capsule {
    let mut c = demo(phase, "medium", theme, view);
    let (gw, gh) = display_graph(size);
    let (pw, ph) = ((gw * 2.0) as usize, (gh * 2.0) as usize);
    let signal = crate::viz::demo_signal(2.6);
    let pal = wrat_core::palette::resolve(&c.theme, &c.colors);
    c.display_pixels.set(
        pw as u32,
        ph as u32,
        crate::viz::render(view, &signal, &pal, pw, ph, 2.0),
    );
    c.mode = "stage".to_string();
    c.display = size;
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The style a take will be written in shows while it records, beside
    /// the graph on the capsule and beside the clock on the display.
    #[test]
    fn the_style_in_use_and_a_hands_free_lock_show_while_recording() {
        for mode in ["pill", "stage"] {
            let mut c = demo(Phase::Recording, "medium", "magma", "wave");
            c.mode = mode.into();
            c.adjusting = true;
            let mut rt = rune::Runtime::new(c, view, (420.0, 340.0), rune::Env::new(true, 2.0));
            rt.frame(0.0);
            assert!(rt.find("style").is_none(), "{mode}: no rewrite, no style");
            let wide = rt.presented("graph").map(|(r, _)| r[2]);
            rt.state.status.style = Some("Email".into());
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            assert!(rt.find("style").is_some(), "{mode}");
            if mode == "pill" {
                let (pill, _) = rt.presented("pill").unwrap();
                let (tag, _) = rt.presented("style").unwrap();
                assert!(
                    rt.presented("graph").map(|(r, _)| r[2]) < wide,
                    "the graph makes room"
                );
                assert!(
                    tag[0] + tag[2] <= pill[0] + pill[2],
                    "inside the capsule: {tag:?} {pill:?}"
                );
            }
            // Locked on hands-free: it says so too, in words where there is room.
            assert!(rt.find("dot-locked").is_none());
            rt.state.status.locked = true;
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            assert!(rt.find("dot-locked").is_some(), "{mode}");
            for size in ["small", "medium", "large"] {
                rt.state.size = size.into();
                rt.invalidate();
                rt.frame(1.0 / 60.0);
                if mode == "pill" {
                    let (pill, _) = rt.presented("pill").unwrap();
                    let (graph, _) = rt.presented("graph").unwrap();
                    let (tag, _) = rt.presented("style").unwrap();
                    assert!(
                        graph[2] >= 40.0,
                        "{size}: the graph keeps some room: {graph:?}"
                    );
                    assert!(
                        tag[0] + tag[2] <= pill[0] + pill[2],
                        "{size}: the tags fit: {tag:?} {pill:?}"
                    );
                    assert_eq!(rt.find("locked").is_some(), size == "large", "{size}");
                }
            }
        }
    }

    /// On the display, the lock, the style and where the take goes share
    /// one row that never runs past the card: where it goes is cut short,
    /// or left off when nothing of it would fit.
    #[test]
    fn the_display_row_fits_with_everything_on() {
        for (w, h) in [
            (220.0, 160.0),
            (300.0, 230.0),
            (380.0, 290.0),
            (520.0, 360.0),
        ] {
            let mut c = demo_display(Phase::Recording, "rings", "magma", (w, h));
            c.mode = "stage".into();
            c.display = (w, h);
            c.status.destination = "audio → Groq · text → OpenRouter".into();
            let mut rt =
                rune::Runtime::new(c, view, (w + 28.0, h + 28.0), rune::Env::new(true, 2.0));
            for (locked, style) in [
                (false, None),
                (true, None),
                (false, Some("Email")),
                (true, Some("Email")),
            ] {
                rt.state.status.locked = locked;
                rt.state.status.style = style.map(str::to_string);
                rt.invalidate();
                rt.frame(1.0 / 60.0);
                let (card, _) = rt.presented("display").unwrap();
                let (row, _) = rt.presented("recording").unwrap();
                assert!(
                    row[0] >= card[0] && row[0] + row[2] <= card[0] + card[2],
                    "{w}x{h} {locked} {style:?}: {row:?} in {card:?}"
                );
                if let Some((d, _)) = rt.presented("destination") {
                    assert!(
                        d[0] + d[2] <= card[0] + card[2] && d[2] >= 60.0,
                        "{w}x{h} {locked} {style:?}: {d:?}"
                    );
                }
                for key in ["clock", "locked", "style"] {
                    if let Some((r, _)) = rt.presented(key) {
                        assert!(
                            r[0] >= card[0] && r[0] + r[2] <= card[0] + card[2],
                            "{w}x{h} {key}: {r:?} in {card:?}"
                        );
                    }
                }
            }
            assert!(
                rt.find("destination").is_some() || w < 330.0,
                "{w}: room enough to say where it goes"
            );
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
            assert!(rx.try_recv().is_err(), "{mode}: a drag is not a click");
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
            assert!(rx.try_recv().is_err());
            // A click that doesn't move never triggers transcription (shortcut only).
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            at(30.0, h / 2.0);
            rt.pointer_down(30.0, h / 2.0);
            step(&mut rt);
            rt.pointer_up(30.0, h / 2.0);
            step(&mut rt);
            assert!(
                rx.try_recv().is_err(),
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
        assert!(rx.try_recv().is_err(), "idle click must not transcribe");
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
        assert!(rx.try_recv().is_err());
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
            assert!(rt.find("grip").is_none(), "{mode}: no resize grip while locked");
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
            assert!(rx.try_recv().is_err());

            // Unlocking shows the grip.
            rt.state.adjusting = true;
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            assert!(rt.find("grip").is_some(), "{mode}: grip shows once unlocked");
        }
    }

    /// At every size it can be dragged to, the capsule keeps its layout: the
    /// graph some room, the tags and the clock inside it.
    #[test]
    fn the_capsule_keeps_its_layout_at_any_size() {
        let ((min_w, min_h), (max_w, max_h)) = crate::place::limits("pill");
        for (w, h) in [
            (min_w, min_h),
            (min_w, max_h),
            (max_w, min_h),
            (max_w, max_h),
            (300.0, 48.0),
        ] {
            let mut c = demo(Phase::Recording, "medium", "magma", "wave");
            c.fit = Some((w, h));
            c.status.style = Some("Email".into());
            c.status.locked = true;
            let mut rt = rune::Runtime::new(c, view, (w, h), rune::Env::new(true, 2.0));
            rt.frame(0.0);
            let (pill, _) = rt.presented("pill").unwrap();
            let (graph, _) = rt.presented("graph").unwrap();
            let (tag, _) = rt.presented("style").unwrap();
            let (clock, _) = rt.presented("clock-box").unwrap();
            assert_eq!((pill[2], pill[3]), (w, h));
            assert!(graph[2] >= 40.0, "{w}x{h}: {graph:?}");
            for r in [tag, clock] {
                assert!(
                    r[0] >= pill[0]
                        && r[0] + r[2] <= pill[0] + pill[2] + 0.5
                        && r[1] >= pill[1]
                        && r[1] + r[3] <= pill[1] + pill[3] + 0.5,
                    "{w}x{h}: {r:?} in {pill:?}"
                );
            }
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
