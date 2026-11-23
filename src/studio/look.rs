//! Look: the graph, what a take shows and where, and the window itself.

use super::*;
use super::controls::*;

pub(super) fn look(s: &Studio, p: Ink) -> El {
    let d = &s.cfg.desk;
    let mut swatches = row().key("swatches").role("radiogroup").gap(8.0);
    for pal in wrat_core::palette::PALETTES.iter() {
        let name = pal.name;
        let on = s.cfg.theme == name;
        swatches = swatches.child(
            el().key(name)
                .role("radio")
                .label(name)
                .checked(on)
                .focusable(true)
                .size(34.0, 22.0)
                .radius(11.0)
                .linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, srgb(pal.rgb(0.3))), (0.55, srgb(pal.rgb(0.7))), (1.0, srgb(pal.rgb(0.97)))])
                .outline(if on { 2.0 } else { 0.0 }, 2.0, p.t.text)
                .on_press(move |s: &mut Studio| {
                    s.cfg.theme = name.to_string();
                    s.cfg.randomize = false;
                    s.changed();
                }),
        );
    }
    // Twelve views don't fit a segmented control: a block of chips instead.
    let mut views = row().key("views").role("radiogroup").flex_wrap().gaps(6.0, 6.0);
    for (id, title) in viz::VIEWS {
        views = views.child(chip(p, id, title, d.viz == id, false).on_press(move |s: &mut Studio| {
            s.cfg.desk.viz = id.to_string();
            s.cfg.randomize = false;
            s.changed();
        }));
    }
    let done_title = match d.done.as_str() {
        "off" => "Off".to_string(),
        id => viz::DONE_FX.iter().find(|(fx, _)| *fx == id).map(|(_, name)| name.to_string()).unwrap_or_else(|| "Random".into()),
    };
    let graph = section(
        p,
        "graph",
        "Graph",
        vec![
            col().key("view").px(space::S3).py(10.0).gap(8.0).child(text("View").font(type_::BODY).color(p.t.text)).child(views),
            setting(p, "colors", "Colors", "", swatches, None),
            setting(p, "split", "Mic and system audio", "when both are recorded", segmented(p, "split", &[("one", "One graph"), ("two", "Side by side")], if s.cfg.desk.split { "two" } else { "one" }, |s, v| {
                s.cfg.desk.split = v == "two";
                s.changed();
            }), None),
            setting(p, "surprise", "Surprise me", "a different view and colors for every take", toggle(p, s.cfg.randomize), Some(|s: &mut Studio| {
                s.cfg.randomize = !s.cfg.randomize;
                s.changed();
            })),
            setting(p, "done", "When a take lands", "", picker(p, "done-pick", &done_title, |s: &mut Studio, tx: &mut Tx| {
                let mut options = vec![("random".to_string(), "Random".to_string()), ("off".to_string(), "Off".to_string())];
                options.extend(viz::DONE_FX.iter().map(|(id, name)| (id.to_string(), name.to_string())));
                let current = s.cfg.desk.done.clone();
                tx.popup_menu(PopupMenu::picker(options, &current), "done-pick", |s: &mut Studio, picked, _| {
                    if let Some(id) = picked {
                        s.cfg.desk.done = id.to_string();
                        s.changed();
                    }
                });
            }), None),
        ],
    );

    // What a take shows, and where: one card, whichever shape it is.
    let display = d.mode == "stage";
    let mut place = vec![setting(p, "mode", "Shown as", "", segmented(p, "mode", &[("pill", "Capsule"), ("stage", "Display")], &d.mode, |s, v| {
        s.cfg.desk.mode = v.to_string();
        s.changed();
    }), None)];
    place.push(if display {
        setting(p, "display-size", "Size", "", segmented(p, "display-size", &[("small", "Small"), ("medium", "Medium"), ("large", "Large")], display_id(d.stage), |s, v| {
            s.cfg.desk.stage = DISPLAYS.iter().find(|(id, _)| *id == v).map(|(_, size)| *size).unwrap_or(DISPLAYS[1].1);
            s.changed();
        }), None)
    } else {
        setting(p, "size", "Size", "", segmented(p, "size", &[("small", "Small"), ("medium", "Medium"), ("large", "Large")], &d.size, |s, v| {
            s.cfg.desk.size = v.to_string();
            s.changed();
        }), None)
    });
    place.push(setting(p, "edge", "Edge", "", segmented(p, "edge", &[("top", "Top"), ("bottom", "Bottom")], &d.edge, |s, v| {
        s.cfg.desk.edge = v.to_string();
        s.changed();
    }), None));
    place.push(setting(p, "align", "Position", "", segmented(p, "align", &[("left", "Left"), ("center", "Center"), ("right", "Right")], &d.align, |s, v| {
        s.cfg.desk.align = v.to_string();
        s.changed();
    }), None));
    if !display {
        place.push(setting(p, "show", "Visible", "", segmented(p, "show", &[("recording", "While recording"), ("always", "Always")], &d.show, |s, v| {
            s.cfg.desk.show = v.to_string();
            s.changed();
        }), None));
    }

    let mut app = vec![setting(p, "appearance", "Window theme", "", segmented(p, "appearance", &[("system", "System"), ("light", "Light"), ("dark", "Dark")], &d.appearance, |s, v| {
        s.cfg.desk.appearance = v.to_string();
        s.changed();
    }), None)];
    if cfg!(target_os = "macos") {
        app.push(setting(p, "login", "Open at login", "", toggle(p, s.at_login), Some(|s: &mut Studio| {
            match login::set(!s.at_login) {
                Ok(()) => s.at_login = !s.at_login,
                Err(why) => s.note = why,
            }
        })));
    }
    app.push(setting(p, "private", "Hide from screen sharing", "keeps it out of recordings and shared screens", toggle(p, d.private), Some(|s: &mut Studio| {
        s.cfg.desk.private = !s.cfg.desk.private;
        s.changed();
    })));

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

/// The display's sizes, in points.
pub(super) const DISPLAYS: [(&str, (f32, f32)); 3] = [("small", (280.0, 210.0)), ("medium", (380.0, 290.0)), ("large", (540.0, 400.0))];

pub(super) fn display_id(size: (f32, f32)) -> &'static str {
    match size.0 {
        w if w < 330.0 => "small",
        w if w < 460.0 => "medium",
        _ => "large",
    }
}
