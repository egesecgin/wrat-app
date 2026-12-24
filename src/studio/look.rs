//! Look: the overlay as it will be, the views and colours to pick from, what
//! a take shows and where, and the window itself.

use super::controls::*;
use super::*;

/// Points. The stage the overlay is shown on.
const STAGE_H: f32 = 184.0;
/// The same in a low window.
const STAGE_LOW: f32 = 122.0;

/// The desktop the overlay sits on, made up: soft light and dark ground, so
/// the overlay reads as something that floats.
fn stage(p: Ink) -> El {
    let (a, b) = if p.dark {
        (
            rune::oklch(0.33, 0.035, 265.0),
            rune::oklch(0.24, 0.03, 300.0),
        )
    } else {
        (
            rune::oklch(0.88, 0.035, 250.0),
            rune::oklch(0.8, 0.05, 300.0),
        )
    };
    col()
        .w_full()
        .h(if p.tight { STAGE_LOW } else { STAGE_H })
        .radius(16.0)
        .linear_gradient(2.4, [(0.0, a), (1.0, b)])
        .border(p.hair, p.t.card_border)
        .center()
}

/// How much the overlay is made smaller to fit the stage, for this look.
fn shrink(d: &wrat_core::config::Desk) -> f32 {
    if d.mode != "stage" {
        return 1.0;
    }
    let (w, h) = crate::session::display_size(d.stage);
    ((STAGE_H - 24.0) / h).min(300.0 / w).min(1.0)
}

/// Points. The graph inside the overlay, as drawn on the stage.
fn graph_size(cfg: &wrat_core::config::Config) -> (f32, f32) {
    let d = &cfg.desk;
    if d.mode == "stage" {
        let k = shrink(d);
        let (w, h) = crate::session::display_size(d.stage);
        (w * k, h * k)
    } else {
        // Beside the words it is a short strip, as on the real one.
        let (w, h) = crate::session::capsule_graph(&d.size);
        if cfg.live_words {
            (crate::capsule::strip(w), h)
        } else {
            (w, h)
        }
    }
}

/// What a take will look like: the capsule or the display, in the view,
/// colours and size chosen, with a made-up voice moving in it. Drawn the way
/// `capsule::view` draws the real one.
pub(super) fn overlay(s: &Studio, p: Ink, key: &str) -> El {
    let d = &s.cfg.desk;
    let (gw, gh) = graph_size(&s.cfg);
    let lower = if p.tight && d.mode == "stage" {
        (STAGE_LOW - 24.0) / (STAGE_H - 24.0)
    } else {
        1.0
    };
    let (gw, gh) = (gw * lower, gh * lower);
    let ground = rune::oklch(0.15, 0.012, 285.0);
    let words = s.cfg.live_words;
    let graph = |x: f32, y: f32| {
        el().key("sample")
            .absolute(x, y)
            .size(gw, gh)
            .pixels_fit(&s.sample, rune::SurfaceFit::Fill)
            .a11y_hidden()
    };
    let dot = |size: f32| {
        el().key("dot")
            .size(size, size)
            .radius(size / 2.0)
            .fill(rune::oklch(0.66, 0.22, 25.0))
    };
    let clock = |px: f32| {
        text("0:07")
            .key("clock")
            .font(TextStyle::new(px, 600.0).features("'tnum' 1"))
            .color(Color::WHITE.alpha(0.92))
    };
    let said = |px: f32| TextStyle::new(px, 650.0).lh(px * 1.25);
    let shape = if d.mode == "stage" {
        let bottom = words.then(|| {
            let under = (gh * 0.55).min(84.0);
            col()
                .key("said")
                .absolute(0.0, gh - under)
                .size(gw, under)
                .px(12.0)
                .pb(11.0)
                .justify_end()
                .linear_gradient(
                    std::f32::consts::PI,
                    [(0.0, ground.alpha(0.0)), (0.6, ground.alpha(0.86))],
                )
                .a11y_hidden()
                .child(
                    text("Your words show here while you talk")
                        .key("words")
                        .font(said(15.0))
                        .color(Color::WHITE)
                        .wrap(),
                )
        });
        el().key("shape")
            .size(gw, gh)
            .radius(16.0)
            .clip_rounded(16.0)
            .fill(ground)
            .child(graph(0.0, 0.0))
            .children(bottom)
            .child(
                row()
                    .key("bar")
                    .absolute(12.0, 9.0)
                    .h(16.0)
                    .gap(6.0)
                    .center_y()
                    .child(dot(7.0))
                    .child(clock(11.0)),
            )
            .border(1.0, Color::WHITE.alpha(0.13))
    } else {
        let (w, h) = crate::session::capsule_size(&d.size);
        // The words get what the dot, the graph and the clock leave.
        let ticker = words.then(|| {
            row()
                .key("ticker")
                .grow(1.0)
                .min_w(0.0)
                .justify_end()
                .clip_fade(24.0, 0.0, 0.0, 0.0)
                .a11y_hidden()
                .child(
                    text("your words show here")
                        .key("words")
                        .font(said((h * 0.33).clamp(12.0, 16.0)))
                        .color(Color::WHITE),
                )
        });
        el().key("shape")
            .size(w, h)
            .radius(h / 2.0)
            .clip_rounded(h / 2.0)
            .fill(ground)
            .children((!words).then(|| {
                el().key("back")
                    .absolute(0.0, 0.0)
                    .size(w, h)
                    .clip_fade(h * 0.9, 0.0, h * 1.2, 0.0)
                    .child(graph(0.0, (h - gh) / 2.0))
            }))
            .child(
                row()
                    .key("bar")
                    .absolute(0.0, 0.0)
                    .size(w, h)
                    .px(h * 0.36)
                    .gap(9.0)
                    .center_y()
                    .justify_between()
                    .child(dot(8.0))
                    .children(words.then(|| {
                        el().key("back")
                            .size(gw, gh)
                            .clip_fade(7.0, 0.0, 7.0, 0.0)
                            .child(graph(0.0, 0.0))
                    }))
                    .children(ticker)
                    .child(clock(12.0)),
            )
            .border(1.0, Color::WHITE.alpha(0.13))
    };
    stage(p)
        .key(key)
        .label(if d.mode == "stage" {
            "Preview of the display"
        } else {
            "Preview of the capsule"
        })
        .child(shape)
}

/// Views to pick from, each drawn small in the palette in use. `ids` in
/// the order given.
pub(super) fn view_thumbs(s: &Studio, p: Ink, ids: &[&str]) -> El {
    let across = match (ids.len(), p.w) {
        (n, _) if n <= 6 => n,
        (_, w) if w >= 640.0 => 6,
        (_, w) if w >= 440.0 => 4,
        _ => 3,
    };
    let mut grid = col().key("views").role("radiogroup").w_full().gap(10.0);
    for (i, line) in ids.chunks(across).enumerate() {
        let mut cells = el()
            .key(format!("line{i}"))
            .w_full()
            .equal_columns(across)
            .gap(10.0);
        for id in line {
            let Some(&(id, name)) = viz::VIEWS.iter().find(|(v, _)| v == id) else {
                continue;
            };
            let on = s.cfg.desk.viz == id && !s.cfg.randomize;
            let mut face = el()
                .key("face")
                .w_full()
                .h(46.0)
                .radius(9.0)
                .fill(rune::oklch(0.16, 0.012, 285.0))
                .outline(if on { 2.0 } else { 0.0 }, 2.0, p.accent)
                .a11y_hidden();
            if let Some((_, px)) = s.thumbs.iter().find(|(v, _)| *v == id) {
                face = face.pixels_fit(px, rune::SurfaceFit::Fill);
            }
            cells = cells.child(
                col()
                    .key(id)
                    .role("radio")
                    .label(name)
                    .checked(on)
                    .focusable(true)
                    .min_w(0.0)
                    .gap(6.0)
                    .items_center()
                    .radius(9.0)
                    .on_press(move |s: &mut Studio| {
                        s.cfg.desk.viz = id.to_string();
                        s.cfg.randomize = false;
                        s.changed();
                    })
                    .child(face)
                    .child(
                        text(name)
                            .key("name")
                            .font(TextStyle::new(11.5, if on { 620.0 } else { 450.0 }))
                            .color(if on { p.t.text } else { p.t.text_secondary })
                            .a11y_hidden(),
                    ),
            );
        }
        grid = grid.child(cells);
    }
    grid
}

/// Turn "Open at login" over.
pub(super) fn flip_login(s: &mut Studio) {
    match login::set(!s.at_login) {
        Ok(()) => s.at_login = !s.at_login,
        Err(why) => s.note = why,
    }
}

/// Points. A view's small picture.
const THUMB: (usize, usize) = (112, 46);

impl Studio {
    /// Draw every view small in the palette in use, if it isn't already.
    pub(super) fn draw_thumbs(&mut self) {
        let want = format!("{} {:?}", self.cfg.theme, self.cfg.desk.colors);
        if self.thumbs_in == want {
            return;
        }
        self.thumbs_in = want;
        if self.thumbs.is_empty() {
            self.thumbs = viz::VIEWS
                .iter()
                .map(|(id, _)| (*id, Pixels::new()))
                .collect();
        }
        let (thumbs, pal) = (self.thumbs.clone(), wrat_core::palette::of(&self.cfg));
        let draw = move || {
            // The same moment of the same voice in each, worked out once.
            static VOICE: std::sync::OnceLock<viz::Signal> = std::sync::OnceLock::new();
            let voice = VOICE.get_or_init(|| viz::demo_signal(2.6));
            let (w, h) = (THUMB.0 * 2, THUMB.1 * 2);
            for (id, px) in thumbs {
                px.set(w as u32, h as u32, viz::render(id, voice, &pal, w, h, 2.0));
            }
        };
        // Off the window's thread where there is one to come back to.
        if self.me.is_some() {
            std::thread::spawn(draw);
        } else {
            draw();
        }
    }

    /// The overlay's graph follows the look, and moves for a while after
    /// each change to it while someone is looking.
    pub(super) fn sync_sample(&mut self) {
        let on_page = self.setup == Some(super::setup::LOOK)
            || (self.setup.is_none() && self.tab == Tab::Look);
        let seen = on_page && self.open && self.shown;
        if !seen {
            self.sampler = None;
            self.sampled.clear();
            return;
        }
        let d = &self.cfg.desk;
        let (w, h) = graph_size(&self.cfg);
        let want = format!("{} {} {:?} {w} {h}", d.viz, self.cfg.theme, d.colors);
        if self.sampled == want {
            return;
        }
        self.sampled = want;
        let size = ((w * 2.0) as usize, (h * 2.0) as usize);
        self.sampler = if self.me.is_some() && !access::reduce_motion() {
            Some(meter::Sample::start(
                d.viz.clone(),
                wrat_core::palette::of(&self.cfg),
                self.sample.clone(),
                size,
            ))
        } else {
            self.still_sample();
            None
        };
    }

    /// The overlay's graph, drawn once: with reduced motion, and in made-up
    /// windows.
    pub fn still_sample(&self) {
        let (w, h) = graph_size(&self.cfg);
        let (w, h) = ((w * 2.0) as usize, (h * 2.0) as usize);
        self.sample.set(
            w as u32,
            h as u32,
            viz::render(
                &self.cfg.desk.viz,
                &viz::demo_signal(2.6),
                &wrat_core::palette::of(&self.cfg),
                w,
                h,
                2.0,
            ),
        );
    }
}

fn done_name(id: &str) -> String {
    match id {
        "off" => "Nothing".to_string(),
        id => viz::DONE_FX
            .iter()
            .find(|(fx, _)| *fx == id)
            .map(|(_, name)| name.to_string())
            .unwrap_or_else(|| "A different one each time".into()),
    }
}

/// The shape and its size, under the stage.
fn shape_rows(s: &Studio, p: Ink) -> Vec<El> {
    let d = &s.cfg.desk;
    let sizes = [("small", "Small"), ("medium", "Medium"), ("large", "Large")];
    let mode = setting(
        p,
        "mode",
        "Shown as",
        "",
        segmented(
            p,
            "mode",
            &[("pill", "Capsule"), ("stage", "Display")],
            &d.mode,
            |s, v| {
                s.cfg.desk.mode = v.to_string();
                s.changed();
            },
        ),
        None,
    );
    let size = if d.mode == "stage" {
        setting(
            p,
            "display-size",
            "Size",
            "",
            segmented(p, "display-size", &sizes, display_id(d.stage), |s, v| {
                s.cfg.desk.stage = DISPLAYS
                    .iter()
                    .find(|(id, _)| *id == v)
                    .map(|(_, size)| *size)
                    .unwrap_or(DISPLAYS[1].1);
                s.resize_spot(s.cfg.desk.stage);
                s.changed();
            }),
            None,
        )
    } else {
        setting(
            p,
            "size",
            "Size",
            "",
            segmented(p, "size", &sizes, &d.size, |s, v| {
                s.cfg.desk.size = v.to_string();
                s.resize_spot(crate::session::capsule_size(v));
                s.changed();
            }),
            None,
        )
    };
    vec![mode, size]
}

fn position_row(s: &Studio, p: Ink) -> El {
    let d = &s.cfg.desk;
    let current = if d.custom {
        "custom"
    } else {
        crate::place::preset_id(d)
    };
    let name = if current == "custom" {
        "Where you put it"
    } else {
        crate::place::PRESETS
            .iter()
            .find(|(id, ..)| *id == current)
            .map(|(_, name, ..)| *name)
            .unwrap_or("Top center")
    };
    setting(
        p,
        "position",
        "Position",
        "",
        row()
            .key("position-controls")
            .gap(space::S2)
            .center_y()
            .child(picker(
                p,
                "place-pick",
                name,
                |s: &mut Studio, tx: &mut Tx| {
                    let d = &s.cfg.desk;
                    let mut options: Vec<(String, String)> = crate::place::PRESETS
                        .iter()
                        .map(|(id, name, ..)| (id.to_string(), name.to_string()))
                        .collect();
                    if d.custom || !d.spots.is_empty() {
                        options.push(("custom".into(), "Where you put it".into()));
                    }
                    let current = if d.custom {
                        "custom"
                    } else {
                        crate::place::preset_id(d)
                    };
                    tx.popup_menu(
                        PopupMenu::picker(options, current),
                        "place-pick",
                        |s: &mut Studio, picked, _| {
                            let Some(id) = picked else { return };
                            if id == "custom" {
                                s.cfg.desk.custom = true;
                            } else if let Some((_, _, edge, align)) =
                                crate::place::PRESETS.iter().find(|(p, ..)| *p == id)
                            {
                                s.cfg.desk.custom = false;
                                s.cfg.desk.edge = edge.to_string();
                                s.cfg.desk.align = align.to_string();
                            }
                            s.changed();
                        },
                    );
                },
            ))
            .child(button(p, "reset-place", "Reset", |s: &mut Studio| {
                s.reset_place()
            })),
        None,
    )
}

pub(super) fn look(s: &Studio, p: Ink) -> El {
    let d = &s.cfg.desk;
    let ids: Vec<&str> = viz::VIEWS.iter().map(|(id, _)| *id).collect();
    let mut colors = vec![
        col()
            .key("colors")
            .px(space::S3)
            .py(12.0)
            .child(super::colors::swatches(s, p)),
    ];
    if s.cfg.theme == wrat_core::palette::CUSTOM {
        colors.extend(super::colors::editor(s, p));
    }
    colors.push(setting(
        p,
        "surprise",
        "Surprise me",
        "Another view and other colors for every take",
        toggle(p, s.cfg.randomize),
        Some(|s: &mut Studio| {
            s.cfg.randomize = !s.cfg.randomize;
            s.changed();
        }),
    ));

    let mut during = vec![
        position_row(s, p),
        setting(
            p,
            "adjust-overlay",
            "Move it by hand",
            "Shows it now, to drag and resize",
            toggle(p, s.adjusting),
            Some(|s: &mut Studio| {
                let next = !s.adjusting;
                s.set_adjusting(next);
            }),
        ),
    ];
    if d.mode != "stage" {
        during.push(setting(
            p,
            "show",
            "Visible",
            "",
            segmented(
                p,
                "show",
                &[("recording", "During a take"), ("always", "Always")],
                &d.show,
                |s, v| {
                    s.cfg.desk.show = v.to_string();
                    s.changed();
                },
            ),
            None,
        ));
    }
    let live = wrat_core::live::available(&s.cfg);
    during.push(setting(
        p,
        "live-words",
        "Words while you talk",
        live.as_ref().err().map_or("", String::as_str),
        toggle(p, s.cfg.live_words),
        Some(|s: &mut Studio| {
            s.cfg.live_words = !s.cfg.live_words;
            s.changed();
        }),
    ));
    during.push(setting(
        p,
        "split",
        "Mic and system audio",
        "When both are recorded",
        segmented(
            p,
            "split",
            &[("one", "One graph"), ("two", "Side by side")],
            if d.split { "two" } else { "one" },
            |s, v| {
                s.cfg.desk.split = v == "two";
                s.changed();
            },
        ),
        None,
    ));
    during.push(setting(
        p,
        "done",
        "When the words land",
        "",
        picker(
            p,
            "done-pick",
            &done_name(&d.done),
            |s: &mut Studio, tx: &mut Tx| {
                let mut options: Vec<(String, String)> = ["random", "off"]
                    .map(|id| (id.to_string(), done_name(id)))
                    .to_vec();
                options.extend(
                    viz::DONE_FX
                        .iter()
                        .map(|(id, name)| (id.to_string(), name.to_string())),
                );
                let current = s.cfg.desk.done.clone();
                tx.popup_menu(
                    PopupMenu::picker(options, &current),
                    "done-pick",
                    |s: &mut Studio, picked, _| {
                        if let Some(id) = picked {
                            s.cfg.desk.done = id.to_string();
                            s.changed();
                        }
                    },
                );
            },
        ),
        None,
    ));
    during.push(setting(
        p,
        "private",
        "Hide from screen sharing",
        "Others on a call do not see it",
        toggle(p, d.private),
        Some(|s: &mut Studio| {
            s.cfg.desk.private = !s.cfg.desk.private;
            s.changed();
        }),
    ));

    let mut app = vec![setting(
        p,
        "appearance",
        "Window",
        "",
        segmented(
            p,
            "appearance",
            &[("system", "System"), ("light", "Light"), ("dark", "Dark")],
            &d.appearance,
            |s, v| {
                s.cfg.desk.appearance = v.to_string();
                s.changed();
            },
        ),
        None,
    )];
    if cfg!(target_os = "macos") {
        app.push(setting(
            p,
            "tray-color",
            "Menu-bar icon in color",
            "",
            toggle(p, d.tray_color),
            Some(|s: &mut Studio| {
                s.cfg.desk.tray_color = !s.cfg.desk.tray_color;
                s.changed();
            }),
        ));
        app.push(setting(
            p,
            "login",
            "Open at login",
            "",
            toggle(p, s.at_login),
            Some(flip_login),
        ));
    }

    col()
        .key("look")
        .gap(20.0)
        .child(heading(p, "Look", ""))
        .child(
            col()
                .key("overlay-block")
                .gap(space::S2)
                .child(overlay(s, p, "look-preview"))
                .child(section_bare(p, "shape-card", shape_rows(s, p))),
        )
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(
            p,
            "graph",
            "View",
            vec![
                el().key("view")
                    .px(space::S3)
                    .py(14.0)
                    .child(view_thumbs(s, p, &ids)),
            ],
        ))
        .child(section(p, "palette", "Colors", colors))
        .child(section(p, "on-screen", "During a take", during))
        .child(section(p, "app", "Window and menu bar", app))
}

impl Studio {
    /// A size picked on the page while it sits where it was dragged: the
    /// spot on these displays takes the size, and stays where it is.
    pub(super) fn resize_spot(&mut self, size: (f32, f32)) {
        let screens = crate::place::arrangement(&crate::place::displays());
        let mode = self.cfg.desk.mode.clone();
        if let Some(spot) = self
            .cfg
            .desk
            .spots
            .iter_mut()
            .find(|s| s.screens == screens && s.mode == mode)
        {
            (spot.w, spot.h) = size;
        }
    }

    /// Back to where and how big it starts: top centre, medium, nothing
    /// dragged.
    pub(super) fn reset_place(&mut self) {
        let fresh = wrat_core::config::Desk::default();
        let d = &mut self.cfg.desk;
        (d.edge, d.align, d.size, d.stage, d.custom) =
            (fresh.edge, fresh.align, fresh.size, fresh.stage, false);
        d.spots.clear();
        self.changed();
    }
}

/// The display's sizes, in points.
pub(super) const DISPLAYS: [(&str, (f32, f32)); 3] = [
    ("small", (280.0, 210.0)),
    ("medium", (380.0, 290.0)),
    ("large", (540.0, 400.0)),
];

pub(super) fn display_id(size: (f32, f32)) -> &'static str {
    match size.0 {
        w if w < 330.0 => "small",
        w if w < 460.0 => "medium",
        _ => "large",
    }
}
