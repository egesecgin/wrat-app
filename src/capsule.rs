//! The capsule: the small floating pill that is all of wrat you see while you
//! talk. It sits above every app on the edge you chose, never takes focus (so
//! the app you are dictating into stays the app you are typing in), and tells
//! you three things: it hears you, how long you have been going, and what
//! became of your words.

use crate::session::{capsule_graph, capsule_size, display_graph, display_size, Cmd, Phase, Status, DISPLAY_BAR, DISPLAY_PAD};
use rune::tok::{type_, TextStyle};
use rune::{col, el, row, text, Color, Cx, El, LiveText, LoopSpec, Pixels, PopupItem, PopupMenu, Tx};

use std::sync::mpsc::Sender;
use std::sync::Arc;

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
}

impl Capsule {
    pub fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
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
    for (held, glyph) in [(combo.ctrl, '⌃'), (combo.alt, '⌥'), (combo.shift, '⇧'), (combo.cmd, '⌘')] {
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
    let (w, h) = capsule_size(&c.size);
    let pal = wrat_core::palette::resolve(&c.theme, &c.colors);
    let accent = srgb(pal.rgb(0.85));
    if c.mode == "stage" {
        return droppable(col().key("capsule").w_full().h_full().center().child(display(c, accent)));
    }
    let big = c.size == "large";
    let words = if big { type_::BODY } else { type_::LABEL };
    let body = state(c, accent, words, || {
        let (gw, gh) = capsule_graph(&c.size);
        // The style the words will be written in takes its room from the graph.
        let tag = c.status.style.as_deref().map(|name| style_tag(name, accent));
        let gw = gw - c.status.style.as_deref().map_or(0.0, |n| tag_width(n) + 9.0);
        // Locked on hands-free: the dot gets a ring, and says so in words
        // where the graph can spare the room.
        let spare = c.status.locked && gw - (tag_width(LOCKED) + 9.0) >= 60.0;
        let lock = spare.then(|| lock_tag(accent));
        let gw = if spare { gw - (tag_width(LOCKED) + 9.0) } else { gw };
        row()
            .key("recording")
            .center_y()
            .gap(9.0)
            .child(if c.status.locked { locked_dot(accent) } else { recording_dot() })
            .child(el().key("graph").size(gw, gh).pixels(&c.graph))
            .children(lock)
            .children(tag)
            .child(
                row().key("clock-box").w(34.0).justify_end().child(
                    text("0:00").key("clock").live_text(&c.clock).font(TABULAR).color(INK.alpha(0.92)),
                ),
            )
    })
    .w_full()
    .h_full();

    // Between takes the pill is smaller: present, not in the way.
    let idle = c.status.phase == Phase::Idle;
    let (pw, ph) = if idle { ((w * 0.52).max(118.0), (h - 8.0).max(28.0)) } else { (w, h) };
    let pill = row()
        .key("pill")
        .role("button")
        .label(match c.status.phase {
            Phase::Recording => "Stop and transcribe",
            _ => "Start dictation",
        })
        .size(pw, ph)
        .px(if idle { 12.0 } else { 14.0 })
        .radius(ph / 2.0)
        .fill(rune::oklch(0.16, 0.012, 285.0).alpha(0.96))
        .border(1.0, INK.alpha(0.13))
        .shadow(6.0, 18.0, Color::BLACK.alpha(0.35))
        .motion(rune::tok::motion::SNAPPY)
        .child(body);
    droppable(col().key("capsule").w_full().h_full().center().child(interactive(pill)))
}

/// What a take is doing, as one centred row: the same on the capsule and the
/// display, in `words`. Recording
/// looks different on each, so the caller draws that.
fn state(c: &Capsule, accent: Color, words: TextStyle, recording: impl FnOnce() -> El) -> El {
    match &c.status.phase {
        Phase::Recording => recording(),
        Phase::Transcribing { polishing } => row()
            .key("working")
            .gap(10.0)
            .child(dots(accent))
            .child(text(if *polishing { "Cleaning up" } else { "Transcribing" }).key("label").font(words).color(INK.alpha(0.92))),
        Phase::Done { pasted } => row()
            .key("done")
            .gap(8.0)
            .child(badge("✓", rune::oklch(0.74, 0.17, 150.0)))
            .child(text(if *pasted { "Pasted" } else { "Copied" }).key("label").font(words).color(INK.alpha(0.95)))
            .children(c.status.warning.as_ref().map(|_| {
                // Something minor went wrong (could not paste): the main
                // window has the sentence, this is just the flag.
                el().key("flag").size(6.0, 6.0).radius(3.0).fill(rune::oklch(0.8, 0.15, 80.0))
            })),
        Phase::Failed(why) => row()
            .key("failed")
            .gap(8.0)
            .child(badge("!", rune::oklch(0.8, 0.15, 80.0)))
            .child(text(short(why)).key("label").font(words).color(INK.alpha(0.92)).truncate()),
        Phase::Idle => row()
            .key("idle")
            .gap(8.0)
            .child(mark(marks(&wrat_core::palette::resolve(&c.theme, &c.colors), true), 13.0))
            .child(text("wrat").key("label").font(words).color(INK.alpha(0.9)))
            .children((!c.hint.is_empty()).then(|| text(c.hint.clone()).key("hint").font(words).color(INK.alpha(0.5)))),
    }
    .center()
}

/// Points. How wide a style's tag is drawn.
fn tag_width(name: &str) -> f32 {
    name.chars().count() as f32 * 6.4 + 14.0
}

/// The style a take is written in, as a small tag: "Email".
fn style_tag(name: &str, accent: Color) -> El {
    row()
        .key("style")
        .label(format!("Written as {name}"))
        .w(tag_width(name))
        .h(18.0)
        .center()
        .radius(9.0)
        .fill(accent.alpha(0.22))
        .child(text(name.to_string()).font(TextStyle::new(10.5, 650.0)).color(INK.alpha(0.92)))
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
        .child(text(LOCKED).font(TextStyle::new(10.5, 650.0)).color(INK.alpha(0.92)))
}

/// The recording dot of a take locked on hands-free: steady, in a ring.
fn locked_dot(accent: Color) -> El {
    el().key("dot-locked")
        .label("Recording hands-free")
        .size(14.0, 14.0)
        .radius(7.0)
        .border(1.5, accent)
        .center()
        .child(el().key("dot").size(7.0, 7.0).radius(3.5).fill(rune::oklch(0.66, 0.22, 25.0)))
}

fn recording_dot() -> El {
    el().key("dot").size(8.0, 8.0).radius(4.0).fill(rune::oklch(0.66, 0.22, 25.0)).looping(LoopSpec::opacity(1.2, 0.0, 0.35, 1.0))
}

/// Points. The display's words, larger as the display is.
fn display_words(width: f32) -> f32 {
    match width {
        w if w < 330.0 => 12.5,
        w if w < 460.0 => 13.5,
        _ => 15.5,
    }
}

/// The display: the graph with room to move, the state on a strip under it.
fn display(c: &Capsule, accent: Color) -> El {
    let (w, h) = display_size(c.display);
    let (gw, gh) = display_graph(c.display);
    let px = display_words(w);
    let (words, figures) = (TextStyle::new(px, 500.0), TextStyle::new(px, 550.0).features("'tnum' 1"));
    let state = state(c, accent, words, || {
        row()
            .key("recording")
            .gap(8.0)
            .center()
            .child(if c.status.locked { locked_dot(accent) } else { recording_dot() })
            .child(text("0:00").key("clock").live_text(&c.clock).font(figures).color(INK.alpha(0.92)))
            .children(c.status.locked.then(|| lock_tag(accent)))
            .children(c.status.style.as_deref().map(|name| style_tag(name, accent)))
            .children((!c.status.destination.is_empty()).then(|| text(c.status.destination.clone()).key("destination").font(TextStyle::new(px - 2.0, 500.0)).color(INK.alpha(0.6)).truncate()))
    });
    let card = col()
        .key("display")
        .role("button")
        .label(match c.status.phase {
            Phase::Recording => "Stop and transcribe",
            _ => "Start dictation",
        })
        .size(w, h)
        .radius(20.0)
        .fill(rune::oklch(0.15, 0.012, 285.0).alpha(0.97))
        .border(1.0, INK.alpha(0.13))
        .shadow(6.0, 18.0, Color::BLACK.alpha(0.35))
        .items_center()
        .child(el().key("top").h(DISPLAY_PAD).w_full())
        .child(el().key("graph").size(gw, gh).pixels(&c.display_pixels))
        .child(row().key("bar").h(DISPLAY_BAR).w_full().px(14.0).center().child(state));
    interactive(card)
}

/// What a click and a right-click do, the same on the capsule and the display.
fn interactive(el: El) -> El {
    el.on_press(|c: &mut Capsule| c.send(Cmd::Toggle(None))).on_secondary_press(|c: &mut Capsule, press, tx: &mut Tx| {
        let recording = c.status.phase == Phase::Recording;
        let display = c.mode == "stage";
        let menu = PopupMenu::new()
            .item(PopupItem::new("cancel", "Discard this take").enabled(recording))
            .separator()
            .item(PopupItem::new("view", "Next view"))
            .item(PopupItem::new("colors", "Next colors"))
            .item(PopupItem::new("mode", if display { "Show as a capsule" } else { "Show as a display" }))
            .separator()
            .item(PopupItem::new("open", "Open wrat"));
        tx.popup_menu(menu, press, |c: &mut Capsule, picked, _| match picked.as_deref() {
            Some("cancel") => c.send(Cmd::Cancel),
            Some("view") => c.send(Cmd::NextView),
            Some("colors") => c.send(Cmd::NextColors),
            Some("mode") => {
                if let Some(set_mode) = &c.set_mode {
                    set_mode(None);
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
        r = r.child(el().key(format!("bar{i}")).size(wide, (tall * share).max(wide)).radius(wide / 2.0).fill(colors[i]));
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
        Some(list) => (wrat_core::palette::CUSTOM.to_string(), list.split(',').map(|c| format!("#{}", c.trim_start_matches('#'))).collect()),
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
    root.on_drop_files(|c: &mut Capsule, files, _| {
        if let Some(transcribe) = &c.transcribe {
            transcribe(files.to_vec());
        }
    })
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
        status: Status { phase, ..Status::default() },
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
    }
}

/// The display on made-up sound, for previews and snapshots.
pub fn demo_display(phase: Phase, view: &str, theme: &str, size: (f32, f32)) -> Capsule {
    let mut c = demo(phase, "medium", theme, view);
    let (gw, gh) = display_graph(size);
    let (pw, ph) = ((gw * 2.0) as usize, (gh * 2.0) as usize);
    let signal = crate::viz::demo_signal(2.6);
    let pal = wrat_core::palette::resolve(&c.theme, &c.colors);
    c.display_pixels.set(pw as u32, ph as u32, crate::viz::render(view, &signal, &pal, pw, ph, 2.0));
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
                assert!(rt.presented("graph").map(|(r, _)| r[2]) < wide, "the graph makes room");
                assert!(tag[0] + tag[2] <= pill[0] + pill[2], "inside the capsule: {tag:?} {pill:?}");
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
                    assert!(graph[2] >= 40.0, "{size}: the graph keeps some room: {graph:?}");
                    assert!(tag[0] + tag[2] <= pill[0] + pill[2], "{size}: the tags fit: {tag:?} {pill:?}");
                    assert_eq!(rt.find("locked").is_some(), size == "large", "{size}");
                }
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
            c.transcribe = Some(Arc::new(|files| GOT.lock().unwrap().extend(files)));
            let mut rt = rune::Runtime::new(c, view, (300.0, 200.0), rune::Env::new(true, 2.0));
            rt.frame(0.0);
            rt.drop_files(vec!["/tmp/x.wav".into()], Some((150.0, 100.0)));
            rt.frame(1.0 / 60.0);
            assert_eq!(GOT.lock().unwrap().drain(..).collect::<Vec<_>>(), vec![std::path::PathBuf::from("/tmp/x.wav")], "{mode}");
        }
    }
}
