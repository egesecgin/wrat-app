//! Look: the graph, what a take shows and where, and the window itself.

use super::controls::*;
use super::*;

pub(super) fn look(s: &Studio, p: Ink) -> El {
    let d = &s.cfg.desk;
    // Twelve views don't fit a segmented control: a block of chips instead.
    let mut views = row()
        .key("views")
        .role("radiogroup")
        .flex_wrap()
        .gaps(6.0, 6.0);
    for (id, title) in viz::VIEWS {
        views = views.child(chip(p, id, title, d.viz == id, false).on_press(
            move |s: &mut Studio| {
                s.cfg.desk.viz = id.to_string();
                s.cfg.randomize = false;
                s.changed();
            },
        ));
    }
    let done_title = match d.done.as_str() {
        "off" => "Off".to_string(),
        id => viz::DONE_FX
            .iter()
            .find(|(fx, _)| *fx == id)
            .map(|(_, name)| name.to_string())
            .unwrap_or_else(|| "Random".into()),
    };
    let mut rows = vec![
        col()
            .key("view")
            .px(space::S3)
            .py(10.0)
            .gap(8.0)
            .child(text("View").font(type_::BODY).color(p.t.text))
            .child(views),
        col()
            .key("colors")
            .px(space::S3)
            .py(10.0)
            .gap(10.0)
            .child(text("Colors").font(type_::BODY).color(p.t.text))
            .child(super::colors::swatches(s, p)),
    ];
    if s.cfg.theme == wrat_core::palette::CUSTOM {
        rows.extend(super::colors::editor(s, p));
    }
    rows.extend([
        setting(
            p,
            "split",
            "Mic and system audio",
            "when both are recorded",
            segmented(
                p,
                "split",
                &[("one", "One graph"), ("two", "Side by side")],
                if s.cfg.desk.split { "two" } else { "one" },
                |s, v| {
                    s.cfg.desk.split = v == "two";
                    s.changed();
                },
            ),
            None,
        ),
        setting(
            p,
            "surprise",
            "Surprise me",
            "a different view and colors for every take",
            toggle(p, s.cfg.randomize),
            Some(|s: &mut Studio| {
                s.cfg.randomize = !s.cfg.randomize;
                s.changed();
            }),
        ),
        setting(
            p,
            "done",
            "When a take lands",
            "",
            picker(
                p,
                "done-pick",
                &done_title,
                |s: &mut Studio, tx: &mut Tx| {
                    let mut options = vec![
                        ("random".to_string(), "Random".to_string()),
                        ("off".to_string(), "Off".to_string()),
                    ];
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
        ),
    ]);
    let graph = section(p, "graph", "Graph", rows);

    // What a take shows, and where: one card, whichever shape it is.
    let display = d.mode == "stage";
    let mut place = vec![setting(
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
    )];
    place.push(if display {
        setting(
            p,
            "display-size",
            "Size",
            "",
            segmented(
                p,
                "display-size",
                &[("small", "Small"), ("medium", "Medium"), ("large", "Large")],
                display_id(d.stage),
                |s, v| {
                    s.cfg.desk.stage = DISPLAYS
                        .iter()
                        .find(|(id, _)| *id == v)
                        .map(|(_, size)| *size)
                        .unwrap_or(DISPLAYS[1].1);
                    s.resize_spot(s.cfg.desk.stage);
                    s.changed();
                },
            ),
            None,
        )
    } else {
        setting(
            p,
            "size",
            "Size",
            "",
            segmented(
                p,
                "size",
                &[("small", "Small"), ("medium", "Medium"), ("large", "Large")],
                &d.size,
                |s, v| {
                    s.cfg.desk.size = v.to_string();
                    s.resize_spot(crate::session::capsule_size(v));
                    s.changed();
                },
            ),
            None,
        )
    });
    place.push(setting(
        p,
        "adjust-overlay",
        "Adjust floating position",
        "unlock dragging and resizing on the floating overlay",
        toggle(p, s.adjusting),
        Some(|s: &mut Studio| {
            let next = !s.adjusting;
            s.set_adjusting(next);
        }),
    ));
    let current = if d.custom {
        "custom"
    } else {
        crate::place::preset_id(d)
    };
    let current_name = if current == "custom" {
        "Custom"
    } else {
        crate::place::PRESETS
            .iter()
            .find(|(id, ..)| *id == current)
            .map(|(_, name, ..)| *name)
            .unwrap_or("Top center")
    };
    place.push(setting(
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
                current_name,
                |s: &mut Studio, tx: &mut Tx| {
                    let d = &s.cfg.desk;
                    let mut options: Vec<(String, String)> = crate::place::PRESETS
                        .iter()
                        .map(|(id, name, ..)| (id.to_string(), name.to_string()))
                        .collect();
                    if d.custom || !d.spots.is_empty() {
                        options.push(("custom".into(), "Custom".into()));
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
    ));
    if !display {
        place.push(setting(
            p,
            "show",
            "Visible",
            "",
            segmented(
                p,
                "show",
                &[("recording", "While recording"), ("always", "Always")],
                &d.show,
                |s, v| {
                    s.cfg.desk.show = v.to_string();
                    s.changed();
                },
            ),
            None,
        ));
    }

    let mut app = vec![setting(
        p,
        "appearance",
        "Window theme",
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
            "login",
            "Open at login",
            "",
            toggle(p, s.at_login),
            Some(|s: &mut Studio| match login::set(!s.at_login) {
                Ok(()) => s.at_login = !s.at_login,
                Err(why) => s.note = why,
            }),
        ));
    }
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
    }
    app.push(setting(
        p,
        "private",
        "Hide from screen sharing",
        "keeps it out of recordings and shared screens",
        toggle(p, d.private),
        Some(|s: &mut Studio| {
            s.cfg.desk.private = !s.cfg.desk.private;
            s.changed();
        }),
    ));

    col()
        .key("look")
        .gap(16.0)
        .child(heading(p, "Look", ""))
        .child(preview_panel(s, p, "look-preview").py(14.0))
        .child(graph)
        .child(section(p, "on-screen", "During a take", place))
        .child(section(p, "app", "App", app))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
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
