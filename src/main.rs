//! wrat, without the terminal: a menu-bar item, a floating capsule, and a
//! window for everything else. The recording, the engines, the clean-up and
//! the hotkeys are wrat-core, the same code the terminal app runs.

mod capsule;
mod icon;
mod place;
mod script;
mod session;
mod sheet;
mod spoken;
mod studio;
mod tray;
mod update;
mod viz;

use capsule::{Capsule, Moved};
use rune::{
    App, AppSpec, ConfiguredOverlay, DisplayTarget, KeyPolicy, LiveText, OverlayHandle,
    OverlayInput, OverlayPlacement, Pixels,
};
use session::{Cmd, Outputs, Phase, Status, capsule_size};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use studio::Studio;
use wrat_core::config::{Config, Desk};
use wrat_core::onboard::Combo;

/// Where what a take shows goes, how big it is, and on which display: where
/// it was dragged to on the displays there are now, else its preset.
fn whereabouts(desk: &Desk) -> (OverlayPlacement, DisplayTarget, (f32, f32)) {
    let displays = place::displays();
    let size = match place::where_to(desk, overlay_size(desk), &displays, place::pointer()) {
        place::Placed::Dragged(r) => {
            return (
                OverlayPlacement::Rect {
                    x: r[0],
                    y: r[1],
                    width: r[2],
                    height: r[3],
                },
                DisplayTarget::Primary,
                (r[2], r[3]),
            );
        }
        place::Placed::Preset(size) => size,
    };
    let under = if desk.edge == "middle" {
        place::display_under_pointer(&displays)
    } else {
        None
    };
    (
        place::preset(desk, size, under),
        DisplayTarget::UnderPointer,
        size,
    )
}

/// Put what a take shows where `desk` says, at its size, and tell the
/// capsule and the session how big it is now. For a meeting, `meeting` points
/// big, it goes in the same place and the size of a take is left alone.
/// Says where it went, for the log.
fn locate(
    overlay: &OverlayHandle<Capsule>,
    tx: &mpsc::Sender<Cmd>,
    desk: &Desk,
    meeting: Option<(f32, f32)>,
) -> String {
    let (mut placement, display, mut size) = whereabouts(desk);
    if let Some(small) = meeting {
        size = small;
        placement = match placement {
            OverlayPlacement::Rect {
                x,
                y,
                width,
                height,
            } => {
                let [x, y, width, height] =
                    place::instead_of([x, y, width, height], small, &place::displays());
                OverlayPlacement::Rect {
                    x,
                    y,
                    width,
                    height,
                }
            }
            edge => edge,
        };
    }
    let said = format!(
        "placed: {placement:?} on {display:?}; displays {:?}, pointer {:?}",
        place::displays(),
        place::pointer().map(|(x, y)| (x.round(), y.round()))
    );
    if session::scripted() {
        eprintln!("{said}");
    }
    overlay.set_display(display);
    overlay.resize(size);
    overlay.set_placement(Some(placement));
    if meeting.is_some() {
        return said;
    }
    let stage = desk.mode == "stage";
    let fit = (!stage && size != capsule_size(&desk.size)).then_some(size);
    overlay.update(move |c: &mut Capsule, _| {
        if stage {
            c.display = size;
        } else {
            c.fit = fit;
        }
        c.tell_graph();
    });
    let _ = tx.send(Cmd::CapsuleSize(fit));
    let _ = tx.send(Cmd::Display(stage.then_some(size)));
    said
}

/// A line in `~/Library/Logs/Wrat/capsule.log`: where the capsule was put
/// and whether it could be shown, so a capsule that did not appear leaves a
/// trace. Places and sizes only; never what was said. Kept small.
fn capsule_log(line: &str) {
    use std::io::Write;
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let dir = std::path::PathBuf::from(home).join("Library/Logs/Wrat");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("capsule.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::rename(&path, dir.join("capsule.old.log"));
    }
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{at} {line}");
    }
}

/// How long the capsule or the display takes to go.
const FADE_OUT: Duration = Duration::from_millis(220);

fn hint(cfg: &Config) -> String {
    cfg.hotkey
        .as_deref()
        .and_then(Combo::parse)
        .map(|c| capsule::pretty(&c))
        .unwrap_or_default()
}

/// What the pieces that decide what is on screen all need to know.
struct Shown {
    desk: Desk,
    /// A take is in some state other than idle.
    active: bool,
    /// The capsule is on screen right now, as far as this side knows.
    visible: bool,
    /// A take just started: it goes on screen, in place, even if it is
    /// thought to be there already. Asking again costs nothing, and a show
    /// that went missing never leaves a take without its capsule.
    started: bool,
    /// Show the capsule until then regardless: it just moved, and where it
    /// landed is the whole point of having moved it.
    peek: Option<std::time::Instant>,
    /// Unlocked for positioning/resizing (onboarding or user toggle): kept on
    /// screen until locked again.
    adjusting: bool,
    /// Points. How big a meeting is shown, when there is one to show.
    meeting: Option<(f32, f32)>,
    /// What it was last put in place for, as `form` says it.
    placed: Option<(f32, f32)>,
}

impl Shown {
    /// Whether the capsule should now be shown (Some(true)), put away
    /// (Some(false)) or left as it is (None). The display is there for a take
    /// and gone after it; only the capsule can be asked to stay. A take that
    /// just started always shows it, even if it is thought to be up already.
    fn next(&mut self, now: std::time::Instant) -> Option<bool> {
        let want = self.wanted(now);
        let started = std::mem::take(&mut self.started);
        if want == self.visible && !(want && started) {
            return None;
        }
        self.visible = want;
        Some(want)
    }

    /// Whether it has a reason to be on screen.
    fn wanted(&self, now: std::time::Instant) -> bool {
        self.active
            || self.adjusting
            || self.meeting.is_some()
            || self.peek.is_some_and(|until| now < until)
            || (self.desk.mode != "stage" && self.desk.show == "always")
    }

    /// The size of the meeting it shows, if that is what it shows: a take
    /// comes first.
    fn form(&self) -> Option<(f32, f32)> {
        self.meeting.filter(|_| !self.active && !self.adjusting)
    }

    /// A take is in some state other than idle, or not.
    fn set_active(&mut self, active: bool) {
        self.started |= active && !self.active;
        self.active = active;
    }
}

/// Points. What a take shows: the capsule, or the display.
fn overlay_size(desk: &Desk) -> (f32, f32) {
    if desk.mode == "stage" {
        session::display_size(desk.stage)
    } else {
        capsule_size(&desk.size)
    }
}

/// Points. Main Studio window size bounds and default.
const MAIN_MIN: (f32, f32) = (600.0, 460.0);
const MAIN_DEFAULT: (f32, f32) = (800.0, 620.0);
const MAIN_MAX: (f32, f32) = (3840.0, 2160.0);

fn window_size_path() -> Option<std::path::PathBuf> {
    Some(Config::path()?.with_file_name("window.size"))
}

fn parse_window_size(s: &str) -> Option<(f32, f32)> {
    let mut parts = s.split_whitespace();
    let w: f32 = parts.next()?.parse().ok()?;
    let h: f32 = parts.next()?.parse().ok()?;
    if w.is_finite() && h.is_finite() && w >= MAIN_MIN.0 && h >= MAIN_MIN.1 {
        Some((
            w.clamp(MAIN_MIN.0, MAIN_MAX.0),
            h.clamp(MAIN_MIN.1, MAIN_MAX.1),
        ))
    } else {
        None
    }
}

fn load_window_size() -> (f32, f32) {
    window_size_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| parse_window_size(&s))
        .unwrap_or(MAIN_DEFAULT)
}

fn save_window_size(size: (f32, f32)) {
    let Some(path) = window_size_path() else {
        return;
    };
    let (w, h) = (
        size.0.round().clamp(MAIN_MIN.0, MAIN_MAX.0),
        size.1.round().clamp(MAIN_MIN.1, MAIN_MAX.1),
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, format!("{} {}\n", w as u32, h as u32));
}

fn run() {
    let cfg = Config::load();
    let first_run = Config::path().map(|p| !p.exists()).unwrap_or(false)
        || cfg.hotkeys().is_empty()
        || studio::setup::left_at().is_some();
    let (tx, rx) = mpsc::channel::<Cmd>();
    let (preview, graph, display_pixels, clock) = (
        Pixels::new(),
        Pixels::new(),
        Pixels::new(),
        LiveText::new("0:00"),
    );
    // Open at login points at the app where it was when it was switched on:
    // follow it if it has moved since.
    studio::login::follow();

    let initial_size = load_window_size();
    let last_size = Arc::new(Mutex::new((
        initial_size.0.round() as u32,
        initial_size.1.round() as u32,
    )));
    let spec = AppSpec::<Studio> {
        min_size: Some(MAIN_MIN),
        on_key: Some(studio::on_key),
        poll: Some(studio::poll),
        ..AppSpec::new(
            "wrat",
            initial_size,
            || unreachable!("the app supplies its own first state"),
            studio::view,
        )
    };
    let (init_cfg, init_preview, init_clock) = (cfg.clone(), preview.clone(), clock.clone());
    let mut app = App::new(spec)
        .init(move || Studio::new(init_cfg, init_preview, init_clock))
        .keep_running()
        .accessory()
        .standard_menus()
        .on_frame_drawn({
            let last_size = last_size.clone();
            move |rt: &rune::Runtime<Studio>| {
                let cur = (rt.viewport.0.round() as u32, rt.viewport.1.round() as u32);
                if cur.0 < MAIN_MIN.0 as u32 || cur.1 < MAIN_MIN.1 as u32 {
                    return;
                }
                if let Ok(mut prev) = last_size.lock()
                    && *prev != cur
                {
                    *prev = cur;
                    save_window_size((cur.0 as f32, cur.1 as f32));
                }
            }
        })
        .on_close(|s: &mut Studio, _| {
            // Closed while recording a shortcut: the shortcuts work again.
            s.end_capture();
            s.open = false;
            s.sync_preview();
        })
        // Nobody is looking at the preview: it stops drawing.
        .on_visibility(|s: &mut Studio, shown, _| {
            s.shown = shown;
            s.sync_preview();
        })
        .on_focus(|s: &mut Studio, focused, _| {
            s.focused = focused;
            if focused {
                s.refresh_access();
            }
            s.sync_preview();
        })
        .on_reopen(|s: &mut Studio, _, _| {
            if let Some(open) = &s.open_main {
                open();
            }
            true
        });
    if !first_run {
        app = app.windowless();
    }
    let main = app.handle();

    let (first_place, first_display, _) = whereabouts(&cfg.desk);
    let mut overlay_spec: ConfiguredOverlay<Capsule> =
        rune::OverlaySpec::new("wrat", overlay_size(&cfg.desk), capsule::view).options(
            rune::OverlayOptions {
                placement: Some(first_place),
                // Wherever you are looking: the display the pointer is on; or
                // where it was dragged to.
                display: first_display,
                input: OverlayInput::All,
                exclude_from_capture: cfg.desk.private,
                ..Default::default()
            },
        );
    overlay_spec.spec.interactive = true;
    let overlay = app.overlay(
        overlay_spec,
        Capsule {
            status: Status::default(),
            spoken: Default::default(),
            finished: Default::default(),
            named: None,
            graph: graph.clone(),
            clock: clock.clone(),
            size: cfg.desk.size.clone(),
            theme: cfg.theme.clone(),
            colors: cfg.desk.colors.clone(),
            idle_pill: cfg.desk.show == "always",
            hint: hint(&cfg),
            tx: Some(tx.clone()),
            open_main: None,
            mode: cfg.desk.mode.clone(),
            display: cfg.desk.stage,
            display_pixels: display_pixels.clone(),
            viz: cfg.desk.viz.clone(),
            set_mode: None,
            transcribe: None,
            fit: None,
            told: None,
            mover: None,
            held: None,
            hover: place::Grip::default(),
            hovering: false,
            adjusting: false,
            set_adjusting: None,
            pointer: place::pointer,
            screens: place::displays,
        },
    );

    // The shortcut sheet: hidden until asked for, then over everything, with
    // the keys (for Esc) but never taking them from the app in front.
    let sheet_cfg = sheet::groups(&cfg);
    let mut sheet_spec: ConfiguredOverlay<sheet::Sheet> =
        rune::OverlaySpec::new("wrat shortcuts", sheet::size(&sheet_cfg), sheet::view)
            .options(rune::OverlayOptions {
                placement: Some(OverlayPlacement::Edge {
                    edge: rune::ScreenEdge::Top,
                    margin: 140.0,
                    align: rune::Align::Center,
                    inset: 0.0,
                }),
                display: DisplayTarget::UnderPointer,
                input: OverlayInput::All,
                keys: KeyPolicy::OnDemand,
                level: rune::OverlayLevel::AboveOverlays,
                ..Default::default()
            })
            .on_key(sheet::on_key)
            .on_focus(sheet::on_focus);
    sheet_spec.spec.interactive = true;
    let sheet_overlay = app.overlay(
        sheet_spec,
        sheet::Sheet {
            groups: sheet_cfg,
            appearance: cfg.desk.appearance.clone(),
            close: None,
        },
    );
    let sheet_open = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Open it (with the settings as they are now), or put it away.
    let show_sheet: Arc<dyn Fn(bool) + Send + Sync> = {
        let (overlay, open) = (sheet_overlay.clone(), sheet_open.clone());
        Arc::new(move |on: bool| {
            use std::sync::atomic::Ordering;
            let said = session::scripted();
            if !on {
                if open.swap(false, Ordering::SeqCst) {
                    overlay.fade_out(Duration::from_millis(120));
                    if said {
                        eprintln!("sheet: closed");
                    }
                }
                return;
            }
            let cfg = Config::load();
            let groups = sheet::groups(&cfg);
            if said {
                let rows: Vec<String> = groups
                    .iter()
                    .map(|g| format!("{} {}", g.title, g.rows.len()))
                    .collect();
                eprintln!("sheet: open, {}", rows.join(", "));
            }
            let size = sheet::size(&groups);
            let displays = place::displays();
            let mut middle = cfg.desk.clone();
            middle.edge = "middle".into();
            overlay.resize(size);
            overlay.set_placement(Some(place::preset(
                &middle,
                size,
                place::display_under_pointer(&displays),
            )));
            overlay.set_exclude_from_capture(cfg.desk.private);
            overlay.update(move |s: &mut sheet::Sheet, _| {
                s.groups = groups;
                s.appearance = cfg.desk.appearance.clone();
            });
            open.store(true, Ordering::SeqCst);
            overlay.fade_in(Duration::from_millis(120));
            overlay.request_keys();
        })
    };
    let toggle_sheet: Arc<dyn Fn() + Send + Sync> = {
        let (show, open) = (show_sheet.clone(), sheet_open.clone());
        Arc::new(move || show(!open.load(std::sync::atomic::Ordering::SeqCst)))
    };
    {
        let show = show_sheet.clone();
        sheet_overlay
            .update(move |s: &mut sheet::Sheet, _| s.close = Some(Arc::new(move || show(false))));
    }

    let shown = Arc::new(Mutex::new(Shown {
        desk: cfg.desk.clone(),
        active: false,
        visible: false,
        started: false,
        peek: None,
        adjusting: false,
        meeting: None,
        placed: None,
    }));
    // One place decides whether the capsule is on screen: while a take is in
    // any state but idle, or always if you asked for the idle pill.
    let sync = {
        let (shown, overlay, tx) = (shown.clone(), overlay.clone(), tx.clone());
        move || {
            let Ok(mut s) = shown.lock() else { return };
            let started = s.started;
            let form = s.form();
            let Some(want) = s.next(std::time::Instant::now()) else {
                // A take gives way to a meeting, or the other way round.
                if s.visible && s.placed != form {
                    s.placed = form;
                    locate(&overlay, &tx, &s.desk, form);
                }
                return;
            };
            if want {
                s.placed = form;
                // The pointer may be on another display by now, or the
                // displays may have changed since it was dragged.
                let said = locate(&overlay, &tx, &s.desk, form);
                overlay.fade_in(Duration::from_millis(140));
                // Whether it made it: Rune knows a moment later.
                let overlay = overlay.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(400));
                    capsule_log(&format!(
                        "show{}: {said}; {:?} {}",
                        if started { " for a take" } else { "" },
                        overlay.availability(),
                        overlay.failure().unwrap_or_default()
                    ));
                });
            } else {
                overlay.fade_out(FADE_OUT);
            }
        }
    };

    let open_main: Arc<dyn Fn() + Send + Sync> = {
        let main = main.clone();
        Arc::new(move || {
            main.update(|s: &mut Studio, _| {
                // The terminal app may have changed the settings meanwhile:
                // show them as they are now, here and on the capsule.
                if s.cfg.refresh() {
                    s.instructions = rune::TextEdit::new(s.cfg.polish.instructions.clone());
                    s.base_url = rune::TextEdit::new(s.cfg.polish.base_url.clone());
                    if let Some(apply) = &s.apply {
                        apply(&s.cfg);
                    }
                }
                s.reload();
                s.refresh_access();
                s.open = true;
                s.sync_preview();
            });
            main.open();
        })
    };

    // Files to transcribe from outside the main window (the capsule, the
    // Dock or Finder): the window comes forward on the Dictate page, where
    // they show going through.
    let transcribe: Arc<dyn Fn(Vec<std::path::PathBuf>) + Send + Sync> = {
        let (main, open_main) = (main.clone(), open_main.clone());
        Arc::new(move |files| {
            open_main();
            main.update(move |s: &mut Studio, _| s.transcribe_files(&files));
        })
    };

    // The look changed (in the window, from the menu, by surprise): restyle,
    // resize and re-place what a take shows.
    let apply: Arc<dyn Fn(&Config) + Send + Sync> = {
        let (shown, overlay, sync, tx, main) = (
            shown.clone(),
            overlay.clone(),
            sync.clone(),
            tx.clone(),
            main.clone(),
        );
        Arc::new(move |cfg: &Config| {
            let mut form = None;
            let moved = match shown.lock() {
                Ok(mut s) => {
                    form = s.form();
                    let (a, b) = (&s.desk, &cfg.desk);
                    let moved = a.edge != b.edge
                        || a.align != b.align
                        || a.size != b.size
                        || a.mode != b.mode
                        || a.stage != b.stage
                        || a.custom != b.custom
                        || a.spots != b.spots;
                    s.desk = cfg.desk.clone();
                    if moved {
                        s.peek = Some(std::time::Instant::now() + Duration::from_millis(1800));
                    }
                    moved
                }
                Err(_) => false,
            };
            locate(&overlay, &tx, &cfg.desk, form);
            overlay.set_exclude_from_capture(cfg.desk.private);
            let (desk, theme, hint_text) = (cfg.desk.clone(), cfg.theme.clone(), hint(cfg));
            // The menu-bar item names the main shortcut too.
            let menu_hint = hint_text.clone();
            let tray_colors = cfg
                .desk
                .tray_color
                .then(|| wrat_core::palette::of(cfg).marks());
            let tray_style = cfg.polish.style.clone();
            main.update(move |s: &mut Studio, _| {
                if let Some(tray) = &s.tray {
                    tray.set_hint(&menu_hint);
                    tray.set_colors(tray_colors);
                    tray.set_style(&tray_style);
                }
            });
            overlay.update(move |c: &mut Capsule, _| {
                c.size = desk.size;
                c.theme = theme;
                c.colors = desk.colors.clone();
                c.idle_pill = desk.show == "always";
                c.hint = hint_text;
                c.mode = desk.mode;
                c.viz = desk.viz;
                c.tell_graph();
            });
            sync();
            if moved {
                // Take the peek away again once it has been seen.
                let sync = sync.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1900));
                    sync();
                });
            }
        })
    };

    // The capsule or the display, switched from outside the main window (the
    // right-click menu, the menu bar): it goes through the same door. None
    // flips it.
    let set_mode: Arc<dyn Fn(Option<&'static str>) + Send + Sync> = {
        let main = main.clone();
        Arc::new(move |mode| {
            main.update(move |s: &mut Studio, _| {
                s.cfg.refresh();
                let next = mode.unwrap_or(if s.cfg.desk.mode == "stage" {
                    "pill"
                } else {
                    "stage"
                });
                s.cfg.desk.mode = next.to_string();
                s.changed();
            });
        })
    };

    // Unlock or lock dragging/resizing on the floating overlay (onboarding,
    // Look page, or the overlay's right-click menu).
    let set_adjusting: Arc<dyn Fn(bool) + Send + Sync> = {
        let (shown, overlay, sync) = (shown.clone(), overlay.clone(), sync.clone());
        Arc::new(move |on: bool| {
            if let Ok(mut s) = shown.lock() {
                s.adjusting = on;
            }
            overlay.update(move |c: &mut Capsule, _| {
                c.adjusting = on;
                if !on {
                    c.held = None;
                    c.hover = place::Grip::default();
                }
            });
            sync();
        })
    };

    // The capsule or the display being dragged: the window follows, and
    // where it ends up is kept for these displays.
    let mover: Arc<dyn Fn(Moved) + Send + Sync> = {
        let (overlay, tx, main, shown) = (overlay.clone(), tx.clone(), main.clone(), shown.clone());
        Arc::new(move |m: Moved| match m {
            Moved::To(r) => {
                overlay.set_display(DisplayTarget::Primary);
                overlay.resize((r[2], r[3]));
                overlay.set_placement(Some(OverlayPlacement::Rect {
                    x: r[0],
                    y: r[1],
                    width: r[2],
                    height: r[3],
                }));
                let stage = shown
                    .lock()
                    .map(|s| s.desk.mode == "stage")
                    .unwrap_or(false);
                let _ = tx.send(if stage {
                    Cmd::Display(Some((r[2], r[3])))
                } else {
                    Cmd::CapsuleSize(Some((r[2], r[3])))
                });
            }
            Moved::Done(Some(r)) => main.update(move |s: &mut Studio, _| s.dragged_to(r)),
            Moved::Done(None) => {
                if let Ok(s) = shown.lock() {
                    locate(&overlay, &tx, &s.desk, None);
                }
            }
        })
    };

    let session = session::spawn(
        rx,
        Outputs {
            publish: {
                let (main, overlay, shown, sync) =
                    (main.clone(), overlay.clone(), shown.clone(), sync.clone());
                let said = session::scripted();
                let turn = Arc::new(AtomicU64::new(0));
                Box::new(move |status: Status| {
                    if said {
                        eprintln!(
                            "stand-in: {:?}, style {:?}, marked {}, last {:?}",
                            status.phase, status.style, status.marked, status.last
                        );
                        if status.meetings != Default::default() {
                            eprintln!("stand-in: {:?}", status.meetings);
                        }
                    }
                    let mut stays = true;
                    if let Ok(mut s) = shown.lock() {
                        s.set_active(status.phase != Phase::Idle);
                        s.meeting = status.meetings.size();
                        stays = s.wanted(std::time::Instant::now());
                    }
                    let for_capsule = status.clone();
                    let now = turn.fetch_add(1, Ordering::SeqCst) + 1;
                    if stays {
                        overlay.update(move |c: &mut Capsule, tx| {
                            let before = c.meeting().is_some();
                            c.set_status(for_capsule);
                            // The window changes its size with it: a take and
                            // a meeting are never seen half and half.
                            if c.meeting().is_some() == before {
                                tx.animated();
                            } else {
                                tx.instant();
                            }
                        });
                    } else {
                        // It is on its way out: it leaves as it was, and is
                        // idle by the time it is seen again.
                        let (overlay, turn) = (overlay.clone(), turn.clone());
                        std::thread::spawn(move || {
                            std::thread::sleep(FADE_OUT + Duration::from_millis(60));
                            if turn.load(Ordering::SeqCst) == now {
                                overlay.update(move |c: &mut Capsule, _| c.set_status(for_capsule));
                            }
                        });
                    }
                    // A take started or ended: its shortcuts come or go.
                    main.update(move |s: &mut Studio, _| s.set_status(status));
                    sync();
                })
            },
            heard: {
                let overlay = overlay.clone();
                Box::new(move |heard| {
                    overlay.update(move |c: &mut Capsule, tx| {
                        if c.hear(&heard) {
                            tx.animated();
                        }
                    })
                })
            },
            history_changed: {
                let main = main.clone();
                Box::new(move || main.update(|s: &mut Studio, _| s.reload()))
            },
            look_changed: {
                let (main, apply) = (main.clone(), apply.clone());
                Box::new(move |cfg: &Config| {
                    apply(cfg);
                    main.update(|s: &mut Studio, _| {
                        s.cfg.refresh();
                    });
                })
            },
            adjusting_changed: {
                let set_adjusting = set_adjusting.clone();
                Box::new(move |on: bool| set_adjusting(on))
            },
            capsule: graph,
            preview,
            display: display_pixels,
            clock,
        },
    );

    if let Ok(mut last) = LAST.lock() {
        *last = Some((tx.clone(), session));
    }
    rune::fast_exit(leave);

    // Everything that has to happen on the main thread once the loop runs:
    // the menu-bar item and the global hotkeys.
    {
        let (tx, open_main, apply, main_quit) =
            (tx.clone(), open_main.clone(), apply.clone(), main.clone());
        let hint = hint(&cfg);
        overlay.update({
            let (open_main, set_mode, transcribe, set_adjusting) = (
                open_main.clone(),
                set_mode.clone(),
                transcribe.clone(),
                set_adjusting.clone(),
            );
            move |c: &mut Capsule, _| {
                c.open_main = Some(open_main);
                c.set_mode = Some(set_mode);
                c.transcribe = Some(transcribe);
                c.mover = Some(mover);
                c.set_adjusting = Some(set_adjusting);
            }
        });
        let (first_look, me, files_main) = (cfg.clone(), main.clone(), main.clone());
        let sheet = toggle_sheet.clone();
        main.update(move |s: &mut Studio, _| {
            s.tx = Some(tx.clone());
            s.me = Some(me);
            s.sheet = Some(sheet.clone());
            apply(&first_look);
            s.apply = Some(apply);
            s.open_main = Some(open_main.clone());
            s.listen();
            s.resume_models();
            // Something wrat needs is not allowed: say so now, with the way
            // to fix it in front, rather than when a take quietly fails.
            // A scripted run takes nothing from the app in front.
            if !first_run && session::script().is_none() && !s.access_missing().is_empty() {
                s.tab = studio::Tab::Access;
                open_main();
            }
            // Files dropped on the app's icon or opened with it.
            #[cfg(target_os = "macos")]
            wrat_core::macapp::open_files::listen({
                let transcribe = transcribe.clone();
                move |files| transcribe(files)
            });
            let menu_tx = tx.clone();
            // `WRAT_NO_TRAY=1`: a scripted run that leaves the menu bar alone.
            let tray_wanted = std::env::var_os("WRAT_NO_TRAY").is_none();
            let installed = if !tray_wanted {
                Err("left out by WRAT_NO_TRAY".to_string())
            } else {
                tray::install(&hint, move |pick| match pick {
                    tray::Pick::Toggle => drop(menu_tx.send(Cmd::Toggle(None))),
                    tray::Pick::System => drop(menu_tx.send(Cmd::Toggle(Some("desktop")))),
                    tray::Pick::Both => drop(menu_tx.send(Cmd::Toggle(Some("both")))),
                    tray::Pick::Note | tray::Pick::Meeting => {
                        let which = match pick {
                            tray::Pick::Note => wrat_core::hotkeys::NOTE,
                            _ => wrat_core::hotkeys::MEETING,
                        };
                        let press = wrat_core::hotkeys::Fired::Press(Some(which));
                        drop(menu_tx.send(Cmd::Fired(press)));
                    }
                    tray::Pick::PasteLast => drop(menu_tx.send(Cmd::PasteLast)),
                    tray::Pick::Open => open_main(),
                    tray::Pick::Search => studio::search_from_anywhere(&files_main),
                    tray::Pick::Shortcuts => sheet(),
                    tray::Pick::File => {
                        // The picker is a sheet on the main window: it comes first.
                        open_main();
                        files_main.update(|_: &mut Studio, tx| studio::pick_file(tx));
                    }
                    tray::Pick::Recordings => studio::open_recordings(),
                    tray::Pick::Display => set_mode(None),
                    tray::Pick::Style(style) => {
                        files_main.update(move |s: &mut Studio, _| {
                            s.cfg.refresh();
                            s.cfg.polish.style = style.to_string();
                            s.changed();
                        });
                    }
                    tray::Pick::Update => update::from_menu(&files_main, &open_main),
                    tray::Pick::Quit => {
                        let _ = menu_tx.send(Cmd::Quit);
                        main_quit.quit();
                    }
                })
            };
            match installed {
                Ok(tray) => {
                    if s.cfg.desk.tray_color {
                        tray.set_colors(Some(wrat_core::palette::of(&s.cfg).marks()));
                    }
                    tray.set_style(&s.cfg.polish.style);
                    s.tray = Some(tray);
                }
                Err(e) => eprintln!("wrat: no menu-bar item ({e})"),
            }
            // A look for a new version soon after launch, then daily.
            if let Some(me) = s.me.clone() {
                update::spawn_daily(me);
            }
            // The first run opens with the window showing, on the setup
            // unless it was finished or skipped before.
            if first_run {
                s.open = true;
                if !s.cfg.setup_done {
                    s.open_setup();
                }
                s.sync_preview();
            }
        });
    }
    sync();

    // Who hears the hotkeys: the terminal app's daemon while it runs (it
    // passes the presses on through a file), else this app itself. Never
    // both, or every press arrives twice and the take ends as it starts.
    // Checked every few seconds; the file is read only while the daemon has
    // the keys.
    wrat_core::daemon::mark_app();
    {
        let (tx, main) = (tx.clone(), main.clone());
        std::thread::spawn(move || {
            const CHECK_EVERY: Duration = Duration::from_secs(3);
            const READ_EVERY: Duration = Duration::from_millis(50);
            let mut owned = wrat_core::daemon::daemon_alive();
            let mut checked = std::time::Instant::now();
            loop {
                std::thread::sleep(if owned { READ_EVERY } else { CHECK_EVERY });
                if checked.elapsed() >= CHECK_EVERY {
                    checked = std::time::Instant::now();
                    let now = wrat_core::daemon::daemon_alive();
                    if now != owned {
                        owned = now;
                        main.update(|s: &mut Studio, _| s.relisten());
                    }
                }
                if !owned {
                    continue;
                }
                for fired in wrat_core::daemon::take_app_signals() {
                    if !studio::route(fired, &tx, Some(&main)) {
                        return;
                    }
                }
            }
        });
    }

    // `WRAT_STAND_IN_KEYS="1.5:clean,3:stop"`, with `WRAT_STAND_IN`: once a
    // take records, these during-a-take shortcuts arrive at these seconds
    // into it, by the road the registered keys take. Every change of state
    // is said on stderr.
    if let (Some(_), Ok(plan)) = (
        session::stand_in_words(),
        std::env::var("WRAT_STAND_IN_KEYS"),
    ) {
        let (tx, shown, main) = (tx.clone(), shown.clone(), main.clone());
        let plan: Vec<(f32, wrat_core::hotkeys::TakeKey)> = plan
            .split(',')
            .filter_map(|step| {
                let (at, id) = step.split_once(':')?;
                let key = wrat_core::hotkeys::TAKE_KEYS
                    .iter()
                    .find(|(_, k, _)| *k == id.trim())?
                    .0;
                Some((at.trim().parse().ok()?, key))
            })
            .collect();
        std::thread::spawn(move || {
            while !shown.lock().map(|s| s.active).unwrap_or(false) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let started = std::time::Instant::now();
            for (at, key) in plan {
                std::thread::sleep(Duration::from_secs_f32(at).saturating_sub(started.elapsed()));
                eprintln!("stand-in: {} pressed", key.id());
                studio::route(wrat_core::hotkeys::Fired::Take(key), &tx, Some(&main));
            }
        });
    }

    // `WRAT_STAND_IN_DRAG="x,y,w,h"`, with `WRAT_STAND_IN`: a second into a
    // take, what it shows is dragged there, by the road a drag on it takes.
    if let (Some(_), Some(to)) = (
        session::stand_in_words(),
        std::env::var("WRAT_STAND_IN_DRAG").ok().and_then(|v| {
            let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (n.len() == 4).then(|| [n[0], n[1], n[2], n[3]])
        }),
    ) {
        let (shown, overlay) = (shown.clone(), overlay.clone());
        std::thread::spawn(move || {
            while !shown.lock().map(|s| s.active).unwrap_or(false) {
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(Duration::from_secs(1));
            eprintln!("stand-in: dragged to {to:?}");
            overlay.update(move |c: &mut Capsule, _| {
                c.set_shape((to[2], to[3]));
                if let Some(mover) = c.mover.clone() {
                    mover(Moved::To(to));
                    mover(Moved::Done(Some(to)));
                }
            });
        });
    }

    // `WRAT_DEMO_TAKE=6`: the real app, with its windows and menu-bar item,
    // records system audio for that many seconds by itself, says on stderr
    // what happened, and quits. For checking a build without touching a key.
    if let Some(seconds) = std::env::var("WRAT_DEMO_TAKE")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
    {
        let (tx, shown, overlay, main) = (tx.clone(), shown.clone(), overlay.clone(), main.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            let _ = tx.send(Cmd::Toggle(Some("desktop")));
            std::thread::sleep(Duration::from_secs(seconds));
            let visible = shown.lock().map(|s| s.visible).unwrap_or(false);
            eprintln!(
                "demo: capsule {:?}, shown {visible}, failure {:?}",
                overlay.availability(),
                overlay.failure()
            );
            let _ = tx.send(Cmd::Toggle(None));
            for _ in 0..600 {
                std::thread::sleep(Duration::from_millis(100));
                if !shown.lock().map(|s| s.active).unwrap_or(false) {
                    break;
                }
            }
            let (said_tx, said) = mpsc::channel();
            main.update(move |s: &mut Studio, _| {
                let _ = said_tx.send((
                    s.status.last.clone(),
                    s.status.warning.clone(),
                    s.note.clone(),
                    s.tray.is_some(),
                ));
            });
            if let Ok((last, warning, note, kept)) = said.recv_timeout(Duration::from_secs(5)) {
                eprintln!(
                    "demo: transcript {last:?}, warning {warning:?}, note {note:?}, menu-bar item {}",
                    if kept { "installed" } else { "missing" }
                );
            }
            let _ = tx.send(Cmd::Quit);
            main.quit();
        });
    }
    if let Some(plan) = session::script() {
        script::play(plan, tx.clone(), main.clone());
    }
    app.run();
    // Not reached when the app quits by itself, see `leave`.
    leave();
}

/// The session, for the end of the app to wait for.
type Session = (mpsc::Sender<Cmd>, std::thread::JoinHandle<()>);
static LAST: Mutex<Option<Session>> = Mutex::new(None);

/// The last thing the app does, however it was told to quit: a meeting still
/// recording has its audio closed, and is offered again at the next launch.
fn leave() {
    wrat_core::daemon::clear_app();
    let Some((tx, session)) = LAST.lock().ok().and_then(|mut last| last.take()) else {
        return;
    };
    let _ = tx.send(Cmd::Quit);
    let started = std::time::Instant::now();
    while !session.is_finished() && started.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `wrat-app --check [seconds]`: one whole take with no window at all. Records
/// system audio for a few seconds, transcribes it with your engine and prints
/// every step, so "it does nothing" has somewhere to start. Also what the
/// end-to-end test drives.
fn check(seconds: u64) -> i32 {
    let (tx, rx) = mpsc::channel::<Cmd>();
    let (seen_tx, seen) = mpsc::channel::<Status>();
    session::spawn(
        rx,
        Outputs {
            publish: Box::new(move |status| drop(seen_tx.send(status))),
            heard: Box::new(|_| {}),
            history_changed: Box::new(|| {}),
            look_changed: Box::new(|_| {}),
            adjusting_changed: Box::new(|_| {}),
            capsule: Pixels::new(),
            preview: Pixels::new(),
            display: Pixels::new(),
            clock: LiveText::new("0:00"),
        },
    );
    // Drawn as the app would draw it, so what this costs is what a take costs.
    let desk = Config::load().desk;
    if desk.mode == "stage" {
        let _ = tx.send(Cmd::Display(Some(session::display_size(desk.stage))));
    }
    let _ = tx.send(Cmd::Toggle(Some("desktop")));
    let started = std::time::Instant::now();
    let mut stopped = false;
    let mut stopped_at = started;
    loop {
        if !stopped && started.elapsed() >= Duration::from_secs(seconds) {
            stopped = true;
            stopped_at = std::time::Instant::now();
            let _ = tx.send(Cmd::Toggle(None));
        }
        let Ok(status) = seen.recv_timeout(Duration::from_millis(100)) else {
            if started.elapsed() > Duration::from_secs(seconds + 180) {
                eprintln!("gave up waiting");
                return 1;
            }
            continue;
        };
        match &status.phase {
            Phase::Recording if status.notice.is_none() => {
                println!(
                    "recording from {} ({}), {} ms after the press",
                    status.device,
                    status.source,
                    started.elapsed().as_millis()
                )
            }
            Phase::Recording => {}
            Phase::Transcribing { polishing } => println!(
                "{}",
                if *polishing {
                    "cleaning up"
                } else {
                    "transcribing"
                }
            ),
            Phase::Done { pasted } => {
                println!(
                    "done{} {} ms after stopping: {}",
                    if *pasted {
                        ", pasted"
                    } else {
                        ", on the clipboard"
                    },
                    stopped_at.elapsed().as_millis(),
                    status.last.clone().unwrap_or_default()
                );
                if let Some(w) = &status.warning {
                    println!("note: {w}");
                }
                return 0;
            }
            Phase::Failed(why) => {
                println!("failed: {why}");
                return 1;
            }
            Phase::Idle if stopped => {
                println!("nothing was recorded");
                return 1;
            }
            Phase::Idle => {}
        }
        if let Some(n) = &status.notice {
            println!("note: {n}");
        }
    }
}

// ── previews ────────────────────────────────────────────────────────────────

/// `WRAT_PREVIEW=capsule:recording:medium:wave:magma wrat-app --snap out.png`
/// draws one piece of the app on its own: for snapshots, and for looking at a
/// state without having to get the app into it. Reads no settings and opens
/// no microphone.
fn preview(what: &str) -> bool {
    let parts: Vec<&str> = what.split(':').collect();
    match parts.first().copied() {
        Some("capsule") => {
            let size = preview_capsule().shape();
            // Room to be dragged wider in a scripted run.
            let room = if std::env::var_os("WRAT_PREVIEW_ROOM").is_some() {
                140.0
            } else {
                0.0
            };
            rune::run(AppSpec {
                poll: Some(play),
                ..AppSpec::new(
                    "capsule",
                    (size.0 + 28.0 + room, size.1 + 28.0 + room / 4.0),
                    preview_capsule,
                    capsule::view,
                )
            });
            true
        }
        Some("display") => {
            let size = session::display_size(preview_display_size(&parts));
            rune::run(AppSpec {
                poll: Some(play),
                ..AppSpec::new(
                    "capsule",
                    (size.0 + 28.0, size.1 + 28.0),
                    preview_display,
                    capsule::view,
                )
            });
            true
        }
        Some("studio") => {
            rune::run(AppSpec::new(
                "wrat",
                (800.0, 620.0),
                preview_studio,
                studio::view,
            ));
            true
        }
        Some("sheet") => {
            let s = preview_sheet();
            let size = sheet::size(&s.groups);
            rune::run(AppSpec::new(
                "shortcuts",
                (size.0 + 28.0, size.1 + 28.0),
                preview_sheet,
                sheet::view,
            ));
            true
        }
        _ => false,
    }
}

/// `capsule:<phase>:<size>:<view>:<theme>:<style>`, then flags, see
/// `preview_take`.
fn preview_capsule() -> Capsule {
    let spec = std::env::var("WRAT_PREVIEW").unwrap_or_default();
    let parts: Vec<&str> = spec.split(':').collect();
    let part = |i: usize, default: &'static str| {
        let given = parts.get(i).copied().filter(|p| !p.is_empty());
        given.unwrap_or(default).to_string()
    };
    let size = part(2, "medium");
    // A size as `300x48`: where it was dragged to.
    let fit = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)));
    let mut c = capsule::demo(
        preview_phase(&part(1, "recording")),
        if fit.is_some() { "medium" } else { &size },
        &part(4, "magma"),
        &part(3, "wave"),
    );
    c.fit = fit;
    preview_take(
        &mut c,
        &part(3, "wave"),
        &part(5, ""),
        &parts[parts.len().min(6)..],
    );
    c
}

/// `sheet:<appearance>:<clean mode>`: the shortcut sheet on made-up
/// bindings.
fn preview_sheet() -> sheet::Sheet {
    let spec = std::env::var("WRAT_PREVIEW").unwrap_or_default();
    let parts: Vec<&str> = spec.split(':').collect();
    let mut cfg = Config::default();
    cfg.hotkey = Some("ctrl+shift".into());
    cfg.hotkey_desktop = Some("ctrl+k".into());
    cfg.hotkey_command = Some("alt+e".into());
    cfg.hotkey_sheet = Some("f19".into());
    cfg.polish.backend = "ollama".into();
    cfg.polish.clean =
        wrat_core::config::CleanMode::from_id(parts.get(2).copied().unwrap_or("key"));
    cfg.take_keys.stop = Some("ctrl+enter".into());
    cfg.take_keys.view = Some("ctrl+v".into());
    sheet::Sheet {
        groups: sheet::groups(&cfg),
        appearance: parts.get(1).copied().unwrap_or("dark").to_string(),
        close: None,
    }
}

fn preview_display_size(parts: &[&str]) -> (f32, f32) {
    (
        parts.get(4).and_then(|v| v.parse().ok()).unwrap_or(380.0),
        parts.get(5).and_then(|v| v.parse().ok()).unwrap_or(290.0),
    )
}

/// `display:<phase>:<view>:<theme>:<width>:<height>:<style>:<destination>`,
/// then any of the flags of a capsule. A phase is `recording`,
/// `transcribing`, `polishing`, `pasted`, `copied`, `failed`, `idle`, or
/// `play`: a whole take from start to end, for a moving picture.
fn preview_display() -> Capsule {
    let spec = std::env::var("WRAT_PREVIEW").unwrap_or_default();
    let parts: Vec<&str> = spec.split(':').collect();
    let part = |i: usize, default: &'static str| {
        let given = parts.get(i).copied().filter(|p| !p.is_empty());
        given.unwrap_or(default).to_string()
    };
    let mut c = capsule::demo_display(
        preview_phase(&part(1, "recording")),
        &part(2, "rings"),
        &part(3, "magma"),
        preview_display_size(&parts),
    );
    c.status.destination = part(7, "");
    preview_take(
        &mut c,
        &part(2, "rings"),
        &part(6, ""),
        &parts[parts.len().min(8)..],
    );
    c
}

fn preview_phase(name: &str) -> Phase {
    match name {
        "transcribing" => Phase::Transcribing { polishing: false },
        "polishing" => Phase::Transcribing { polishing: true },
        "copied" => Phase::Done { pasted: false },
        "pasted" => Phase::Done { pasted: true },
        "failed" => Phase::Failed("No speech detected.".into()),
        "offline" => Phase::Failed(
            "Groq request failed: dns error. Your recording is safe: /tmp/wrat-unsent.wav".into(),
        ),
        "idle" => Phase::Idle,
        _ => Phase::Recording,
    }
}

/// `WRAT_PREVIEW_AT=3.1`: this many seconds into the made-up take, so a run
/// of snapshots can be strung into a moving picture.
fn preview_at() -> Option<f32> {
    std::env::var("WRAT_PREVIEW_AT").ok()?.parse().ok()
}

/// The parts of a preview the capsule and the display share: the style, and
/// the flags `locked` (hands-free), `marked` (by the clean key), `words`
/// (heard as you talk), `split` (mic and system audio), `warned` (it could
/// not paste), `notice`, `named` (the pointer on where it goes) and `note`.
/// Those of a meeting, for an idle one: see `session::demo_meeting`.
fn preview_take(c: &mut Capsule, view: &str, style: &str, flags: &[&str]) {
    let has = |flag: &str| flags.contains(&flag);
    c.status.style = (!style.is_empty()).then(|| style.to_string());
    c.status.locked = has("locked");
    c.status.marked = has("marked");
    c.status.into = Some("Notes".into());
    c.status.warning = has("warned").then(|| session::AWAY.into());
    c.status.notice = has("notice")
        .then(|| "Waiting for system audio. If macOS is asking, allow Wrat Audio.".into());
    c.named = has("named").then_some("destination");
    c.status.last = Some(spoken::SAMPLE.into());
    c.status.note = has("note");
    c.status.noted =
        (has("note") && c.status.phase == Phase::Done { pasted: false }).then(|| "Notes.md".into());
    session::demo_meeting(&mut c.status.meetings, flags);
    let status = c.status.clone();
    // As if it had just come to this state.
    c.status.phase = Phase::Idle;
    c.set_status(status);
    let at = preview_at();
    if let Some(at) = at {
        c.clock
            .set(format!("{}:{:02}", at as u32 / 60, at as u32 % 60));
    }
    if has("words") {
        // Once the take is over, all of it was heard.
        let heard = match c.status.phase {
            Phase::Recording => at.unwrap_or(7.2),
            _ => 60.0,
        };
        c.hear(&spoken::demo(spoken::SAMPLE, heard));
    }
    let signals = capsule::demo_signals(&c.status.phase, at.unwrap_or(2.6));
    c.draw_demo(view, &signals, has("split"));
    // A scripted drag has no desktop: it moves on the window's points, and
    // says where it would put it.
    c.pointer = || None;
    c.screens = || vec![[0.0, 0.0, 1512.0, 982.0]];
    c.mover = Some(Arc::new(|m| eprintln!("capsule: {m:?}")));
    // The same for what is picked from its menu.
    let (tx, rx) = mpsc::channel::<Cmd>();
    std::thread::spawn(move || rx.iter().for_each(|cmd| eprintln!("capsule: {cmd:?}")));
    c.tx = Some(tx);
}

/// Seconds. When each part of a played take ends: talking, transcribing,
/// rewriting, done.
const PLAY: [f64; 4] = [12.6, 14.0, 15.4, 17.1];

/// The made-up voice so far, the samples it is made of, and up to when; and
/// the part of the capsule its graph had then.
type Voice = (
    [viz::Signal; 2],
    std::collections::VecDeque<f32>,
    f64,
    Option<session::Span>,
);

/// `…:play:…`: moves the made-up take on to `now`.
fn play(c: &mut Capsule, now: f64, tx: &mut rune::Tx) -> bool {
    use std::cell::RefCell;
    thread_local! {
        static VOICE: RefCell<Option<Voice>> = const { RefCell::new(None) };
    }
    let spec = std::env::var("WRAT_PREVIEW").unwrap_or_default();
    let parts: Vec<&str> = spec.split(':').collect();
    if parts.get(1) != Some(&"play") {
        return false;
    }
    let view = parts[if parts[0] == "display" { 2 } else { 3 }];
    let phase = match PLAY.iter().position(|end| now < *end) {
        Some(0) => Phase::Recording,
        Some(1) => Phase::Transcribing { polishing: false },
        Some(2) => Phase::Transcribing { polishing: true },
        _ => Phase::Done { pasted: true },
    };
    VOICE.with_borrow_mut(|v| {
        let (signals, heard, last, span) = v.get_or_insert_with(|| {
            let fresh = || viz::Signal::new(16_000);
            ([fresh(), fresh()], Default::default(), now, None)
        });
        // The session's own pace.
        if now - *last >= 1.0 / 31.0 || now == *last {
            let dt = (now - *last) as f32;
            let peak = if phase == Phase::Recording {
                viz::demo_voice(heard, now as f32, dt, 16_000)
            } else {
                heard.iter_mut().for_each(|s| *s = 0.0);
                0.0
            };
            for s in signals.iter_mut() {
                s.feed(heard, peak, dt);
            }
            *last = now;
            let done = (now - PLAY[2]) as f32 / session::DONE_SECS;
            let done = Some(done).filter(|d| (0.0..1.0).contains(d) && parts[0] == "display");
            *span = match (*span, c.graph_span()) {
                (Some(now), Some(end)) => Some(now.toward(end, dt)),
                (now, end) => end.or(now),
            };
            c.draw_demo_done(view, signals, false, done, *span);
        }
    });
    tx.wake_after(Duration::from_millis(16));
    c.clock.set(format!("0:{:02}", now.min(PLAY[0]) as u32));
    let mut changed = false;
    if phase == Phase::Recording {
        changed = c.hear(&spoken::demo(spoken::SAMPLE, now as f32));
    }
    if phase != c.status.phase {
        let mut status = c.status.clone();
        status.phase = phase;
        c.set_status(status);
        changed = true;
    }
    if changed {
        tx.animated();
    }
    changed
}

/// `studio:<tab>:<appearance>:<view>:<theme>:<extra>`, with made-up content.
/// `<extra>` is the rewrite backend on the post-processing page and the
/// engine on the Dictate and Speech pages.
fn preview_studio() -> Studio {
    let spec = std::env::var("WRAT_PREVIEW").unwrap_or_default();
    let parts: Vec<&str> = spec.split(':').collect();
    let get = |i: usize, default: &'static str| {
        parts
            .get(i)
            .copied()
            .filter(|p| !p.is_empty())
            .unwrap_or(default)
            .to_string()
    };
    let mut cfg = Config::default();
    cfg.engine = "parakeet".into();
    cfg.hotkey = Some("ctrl+shift".into());
    cfg.hotkey_desktop = Some("ctrl+k".into());
    (cfg.theme, cfg.desk.colors) = capsule::preview_theme(&get(4, "magma"));
    cfg.desk.viz = get(3, "wave");
    cfg.desk.appearance = get(2, "dark");
    cfg.keep_recordings = true;
    cfg.auto_paste = true;
    let preview = Pixels::new();
    let (w, h) = (
        (session::PREVIEW.0 * 2.0) as usize,
        (session::PREVIEW.1 * 2.0) as usize,
    );
    let signal = viz::demo_signal(6.6);
    preview.set(
        w as u32,
        h as u32,
        viz::render(
            &cfg.desk.viz,
            &signal,
            &wrat_core::palette::of(&cfg),
            w,
            h,
            2.0,
        ),
    );
    let mut s = Studio::new(cfg, preview, LiveText::new("0:07"));
    s.tab = match get(1, "home").as_str() {
        "history" => studio::Tab::History,
        "look" => studio::Tab::Look,
        "engine" => studio::Tab::Engine,
        "shortcuts" => studio::Tab::Shortcuts,
        "cleanup" => studio::Tab::Cleanup,
        "access" => studio::Tab::Access,
        "about" => studio::Tab::About,
        _ => studio::Tab::Home,
    };
    // `meetings`, `meeting`, `notes`: with something made up on them.
    studio::demo::dress(&mut s, &get(1, "home"));
    if s.tab == studio::Tab::About {
        s.update = update::demo(parts.get(5).copied().unwrap_or(""));
    }
    // `studio:setup<step>:<appearance>`: the first-run setup on that step.
    if let Some(step) = parts.get(1).and_then(|t| t.strip_prefix("setup")) {
        s.cfg.engine = String::new();
        s.setup = Some(step.parse().unwrap_or(0));
    }
    if matches!(s.tab, studio::Tab::Engine | studio::Tab::Home)
        && let Some(engine) = parts
            .get(5)
            .filter(|e| !["", "file", "empty", "stage", "denied"].contains(e))
    {
        // "none": no engine chosen, as on a fresh install.
        s.cfg.engine = if *engine == "none" {
            String::new()
        } else {
            engine.to_string()
        };
        s.models = wrat_core::engine::models(&s.engine_id());
        // A made-up key, half typed: shows how the field hides it.
        s.api_key = rune::TextEdit::new("not-a-real-key");
        // `…:<engine>:<model>@<percent>`: a download part of the way in.
        // Made up: the id asked for is no model, so nothing is fetched.
        if let Some((model, percent)) = parts.get(6).and_then(|d| d.split_once('@')) {
            let mut dl = wrat_core::engine::Download::start(
                engine,
                "not-a-model",
                String::new(),
                std::path::PathBuf::new(),
            );
            if let Some(d) = Arc::get_mut(&mut dl) {
                d.model_id = model.to_string();
            }
            if let Ok(mut done) = dl.done.lock() {
                *done = None;
            }
            dl.total.store(1000, std::sync::atomic::Ordering::Relaxed);
            dl.received.store(
                percent.parse::<u64>().unwrap_or(40) * 10,
                std::sync::atomic::Ordering::Relaxed,
            );
            s.download = Some(dl);
        }
    }
    if s.tab == studio::Tab::Cleanup {
        s.cfg.polish.backend = "ollama".into();
        s.cfg
            .polish
            .models
            .insert("ollama".into(), "gemma3:4b".into());
        s.cfg.polish.style = "email".into();
        s.polish_models = vec!["gemma3:4b".into(), "qwen3:8b".into()];
        s.instructions = rune::TextEdit::new("British spelling. Sign off as Sam.");
        s.cfg.polish.instructions = s.instructions.text.clone();
        if let Some(backend) = parts.get(5).filter(|b| !b.is_empty()) {
            // "off": the rewrite switched off.
            s.cfg.polish.backend = if *backend == "off" {
                String::new()
            } else {
                backend.to_string()
            };
            s.polish_models = wrat_core::polish::fallback_models(backend)
                .iter()
                .map(|m| m.to_string())
                .collect();
        }
        s.trial = Some(Ok("Hello,\n\nThe plumber is coming on Tuesday at three. We need to move the boxes, the bike and the piano.\n\nSam".into()));
        s.cfg.polish.dictionary = ["Wren Halloway", "Worcestershire", "Ljubljana", "quokka"]
            .map(String::from)
            .to_vec();
        let say = |say: &str, text: &str| wrat_core::config::Replacement {
            say: say.into(),
            text: text.into(),
        };
        s.cfg.polish.replacements = vec![
            say("my email", "sam@example.com"),
            say("my link", "https://example.com/book"),
            say("sign off", "Thanks,\nSam"),
        ];
        let app = |app: &str, name: &str, style: &str, translate: &str, instructions: &str| {
            wrat_core::config::AppStyle {
                app: app.into(),
                name: name.into(),
                style: style.into(),
                translate: translate.into(),
                instructions: instructions.into(),
            }
        };
        s.cfg.polish.apps = vec![
            app("com.apple.mail", "Mail", "email", "", "Sign off as Sam."),
            app("com.apple.MobileSMS", "Messages", "casual", "off", ""),
            app("com.apple.Terminal", "Terminal", "code", "", ""),
        ];
        s.list_apps = || {
            vec![
                ("Notes".into(), "com.apple.Notes".into()),
                ("Safari".into(), "com.apple.Safari".into()),
            ]
        };
        // `studio:cleanup:…:<backend>:<clean mode>`
        if let Some(mode) = parts.get(6) {
            s.cfg.polish.clean = wrat_core::config::CleanMode::from_id(mode);
        }
    }
    // `studio:shortcuts:…:key`: clean on a key, with a rewrite, and a stop key.
    if s.tab == studio::Tab::Shortcuts && parts.get(5) == Some(&"key") {
        s.cfg.polish.backend = "ollama".into();
        s.cfg.polish.clean = wrat_core::config::CleanMode::Key;
        s.cfg.take_keys.stop = Some("ctrl+enter".into());
        s.cfg.hotkey_sheet = Some("f19".into());
    }
    // `studio:look:…:custom`: it was dragged somewhere.
    if s.tab == studio::Tab::Look && parts.get(5) == Some(&"custom") {
        s.cfg.desk.custom = true;
        s.cfg.desk.set_spot(wrat_core::config::Spot {
            screens: String::new(),
            mode: "pill".into(),
            x: 600.0,
            y: 500.0,
            w: 320.0,
            h: 48.0,
        });
    }
    // Never the real history in a picture: a few lines that show the shape.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let sample = |ago: u64, text: &str| wrat_core::history::Entry {
        before: None,
        text: text.to_string(),
        timestamp: now - ago,
        engine: "parakeet".into(),
        model: "tdt-0.6b-v3".into(),
        audio: None,
        raw: None,
    };
    let mut entries = vec![
        sample(4 * 86_400, "Ask the plumber why the tap sings."),
        sample(
            86_400,
            "The plumber says the piano has to move first. He did not say where.",
        ),
        sample(
            7200,
            "Note to self: the tent is behind the paint, and the paint is behind the ladder.",
        ),
        sample(
            900,
            "Can you feed the cat on Thursday? She will say she has not eaten. Do not believe her.",
        ),
        sample(
            40,
            "The plumber is coming on Tuesday at three. We need to move the boxes, the bike and the piano.",
        ),
    ];
    if let Some(last) = entries.last_mut() {
        last.raw = Some("um so the the plumber is coming on tuesday at two actually no at three and we need to uh move the boxes the bike and the piano".into());
        // `studio:home:…:file`: it was a file.
        if s.tab == studio::Tab::Home && parts.get(5) == Some(&"file") {
            last.text =
                "Nobody has opened this door since the war. Then who is paying the electricity?"
                    .into();
            last.audio = Some("/tmp/The cellar.mp4".into());
            last.raw = None;
            s.status.timed = Some("/tmp/The cellar.mp4".into());
        }
        s.status.last = Some(last.text.clone());
        s.status.raw = last.raw.clone();
    }
    s.index = wrat_core::search::Index::build(entries);
    s.research();
    s.usage = (523 << 20, 685);
    studio::demo::finish(&mut s, &get(1, "home"), parts.get(5).copied().unwrap_or(""));
    s
}

/// Tests write settings: only ever into a scratch home, never a real one.
#[cfg(test)]
pub fn test_home() {
    assert!(
        std::env::var_os("WRAT_TEST_HOME").is_some(),
        "run the tests with WRAT_TEST_HOME=1 and HOME set to a scratch folder"
    );
    let home = std::path::PathBuf::from(std::env::var_os("HOME").expect("HOME is set"));
    let home = home.canonicalize().unwrap_or(home);
    let mut temps = vec![
        std::env::temp_dir(),
        "/tmp".into(),
        "/private/tmp".into(),
        "/var/folders".into(),
        "/private/var/folders".into(),
    ];
    temps.extend(
        temps
            .clone()
            .into_iter()
            .filter_map(|t| t.canonicalize().ok()),
    );
    assert!(
        temps.iter().any(|t| home.starts_with(t)),
        "HOME {home:?} is not under a temporary folder"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The system-audio helper is this same binary inside its own little app
    // bundle (see wrat-core's systap): this is its entry point.
    #[cfg(target_os = "macos")]
    if args.first().map(String::as_str) == Some("audio-helper") {
        let fifo = args.get(1).cloned().unwrap_or_default();
        let parent = args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0);
        if let Err(e) = wrat_core::systap::run_helper(&fifo, parent) {
            eprintln!("wrat-audio: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("wrat-app {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // Used by bundle.sh: the app icon is drawn by wrat-core, not shipped.
    #[cfg(target_os = "macos")]
    if let Some(i) = args.iter().position(|a| a == "--write-icon") {
        let out = args
            .get(i + 1)
            .cloned()
            .unwrap_or_else(|| "AppIcon.icns".into());
        if out.ends_with(".png") {
            // One size as a PNG, for looking at it.
            let size = args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(512);
            if let Err(e) =
                wrat_core::icon::write_png(std::path::Path::new(&out), size, &icon::render(size))
            {
                eprintln!("wrat-app: {e}");
                std::process::exit(1);
            }
            return;
        }
        if let Err(e) = wrat_core::macapp::write_icns(std::path::Path::new(&out), &icon::render) {
            eprintln!("wrat-app: {e}");
            std::process::exit(1);
        }
        return;
    }
    // Check for a new version and install it into this bundle, from a
    // terminal: `--update`, or `--update --check` to only look.
    if args.iter().any(|a| a == "--update") {
        std::process::exit(update::cli(args.iter().any(|a| a == "--check")));
    }
    if let Some(i) = args.iter().position(|a| a == "--check") {
        let seconds = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(6);
        std::process::exit(check(seconds));
    }
    if let Ok(what) = std::env::var("WRAT_PREVIEW")
        && preview(&what)
    {
        return;
    }
    // A second launch hands over to the first and leaves.
    if !rune::single_instance(session::BUNDLE_ID) {
        return;
    }
    run();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every take puts the capsule on screen, whatever this side thought was
    /// up before; and it goes once the take is over.
    #[test]
    fn every_take_shows_it_and_it_goes_after() {
        let now = std::time::Instant::now();
        for (mode, show) in [
            ("stage", "recording"),
            ("pill", "recording"),
            ("pill", "always"),
        ] {
            let mut s = Shown {
                desk: Desk {
                    mode: mode.into(),
                    show: show.into(),
                    ..Desk::default()
                },
                active: false,
                visible: false,
                started: false,
                peek: None,
                adjusting: false,
                meeting: None,
                placed: None,
            };
            let always = show == "always";
            assert_eq!(
                s.next(now),
                always.then_some(true),
                "{mode} {show}: at launch"
            );
            for take in 0..3 {
                s.set_active(true);
                assert_eq!(s.next(now), Some(true), "{mode} {show}: take {take} starts");
                // Later states of the same take: no need to ask again.
                s.set_active(true);
                assert_eq!(s.next(now), None, "{mode} {show}: take {take} goes on");
                s.set_active(false);
                assert_eq!(
                    s.next(now),
                    (!always).then_some(false),
                    "{mode} {show}: take {take} ends"
                );
            }
            // Thought to be on screen when a take starts (a peek, or a show
            // that went missing): it is shown again all the same.
            s.peek = Some(now + Duration::from_secs(2));
            s.next(now);
            assert!(s.visible);
            s.set_active(true);
            assert_eq!(s.next(now), Some(true), "{mode} {show}: shown again");
            s.set_active(false);
            s.peek = None;
            assert_eq!(s.next(now), (!always).then_some(false));
            // Unlocking for positioning keeps it visible until locked again.
            s.adjusting = true;
            assert_eq!(s.next(now), (!always).then_some(true));
            s.adjusting = false;
            assert_eq!(s.next(now), (!always).then_some(false));
        }
    }

    #[test]
    fn main_window_size_parses_clamps_and_rejects_invalid() {
        assert_eq!(parse_window_size("640 480\n"), Some((640.0, 480.0)));
        assert_eq!(parse_window_size("600 460"), Some(MAIN_MIN));
        assert_eq!(parse_window_size("9999 9999"), Some(MAIN_MAX));
        assert_eq!(parse_window_size("500 460"), None);
        assert_eq!(parse_window_size("600 400"), None);
        assert_eq!(parse_window_size("NaN 500"), None);
        assert_eq!(parse_window_size("not a size"), None);
    }
}
