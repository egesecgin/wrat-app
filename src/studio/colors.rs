//! Colors: the palettes on the Look page, and the editor for one of your
//! own. The palette paints the graph, the capsule and the display, the
//! window's accent and the logo.

use super::controls::*;
use super::*;
use rune::{Drag, Phase};
use std::f32::consts::FRAC_PI_2;
use wrat_core::palette::{self, CUSTOM, CUSTOM_MAX, CUSTOM_MIN, CUSTOM_START, PALETTES, Palette};

/// A palette's chip, points.
const SWATCH: (f32, f32) = (56.0, 22.0);
/// A slider's track and knob, points.
const TRACK: f32 = 200.0;
const KNOB: f32 = 18.0;

/// "magma" as a label: "Magma".
fn title(name: &str) -> String {
    let mut c = name.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// A palette as its four marks, left to right: what the logo shows in it.
fn swatch(p: Ink, key: &str, title: &str, pal: &Palette, on: bool) -> El {
    let m = pal.marks().map(srgb);
    col()
        .key(key)
        .role("radio")
        .label(title.to_string())
        .checked(on)
        .focusable(true)
        .gap(4.0)
        .center()
        .child(
            el().key("chip")
                .size(SWATCH.0, SWATCH.1)
                .radius(SWATCH.1 / 2.0)
                .linear_gradient(
                    FRAC_PI_2,
                    [(0.0, m[0]), (0.36, m[1]), (0.66, m[2]), (1.0, m[3])],
                )
                .outline(if on { 2.0 } else { 0.0 }, 2.0, p.t.text)
                .a11y_hidden(),
        )
        .child(
            text(title.to_string())
                .key("name")
                .font(TextStyle::new(11.0, if on { 600.0 } else { 450.0 }))
                .color(if on { p.t.text } else { p.t.text_secondary })
                .a11y_hidden(),
        )
}

/// Every built-in palette, then your own.
pub(super) fn swatches(s: &Studio, p: Ink) -> El {
    let in_use = palette::of(&s.cfg).name;
    let mut block = row()
        .key("swatches")
        .role("radiogroup")
        .flex_wrap()
        .gaps(10.0, 10.0);
    for pal in PALETTES.iter() {
        let name = pal.name;
        block = block.child(swatch(p, name, &title(name), pal, in_use == name).on_press(
            move |s: &mut Studio| {
                s.cfg.theme = name.to_string();
                s.cfg.randomize = false;
                s.changed();
            },
        ));
    }
    let start: Vec<String> = CUSTOM_START.iter().map(|c| c.to_string()).collect();
    let colors = if s.cfg.desk.colors.is_empty() {
        &start
    } else {
        &s.cfg.desk.colors
    };
    let mine = palette::resolve(CUSTOM, colors);
    block.child(
        swatch(p, CUSTOM, "Custom", &mine, s.cfg.theme == CUSTOM)
            .on_press(|s: &mut Studio| s.use_custom()),
    )
}

/// The built-in palettes as round dots, for the setup.
pub(super) fn dots(s: &Studio, p: Ink) -> El {
    // By its own name: with none chosen, one is still in use.
    let in_use = wrat_core::palette::of(&s.cfg).name;
    let mut line = row()
        .key("palettes")
        .role("radiogroup")
        .flex_wrap()
        .justify_center()
        .gaps(16.0, 12.0);
    for pal in PALETTES.iter() {
        let name = pal.name;
        let on = in_use == name;
        let m = pal.marks().map(srgb);
        line = line.child(
            el().key(format!("palette-{name}"))
                .role("radio")
                .label(title(name))
                .help(title(name))
                .checked(on)
                .focusable(true)
                .size(30.0, 30.0)
                .radius(15.0)
                .linear_gradient(
                    FRAC_PI_2,
                    [(0.0, m[0]), (0.36, m[1]), (0.66, m[2]), (1.0, m[3])],
                )
                .outline(if on { 2.0 } else { 0.0 }, 3.0, p.t.text)
                .motion(motion::SNAPPY)
                .on_press(move |s: &mut Studio| {
                    s.cfg.theme = name.to_string();
                    s.cfg.randomize = false;
                    s.changed();
                }),
        );
    }
    line
}

/// The colour being edited as hue, saturation and brightness: the kept
/// ones while they still make that colour (a grey has no hue of its own).
fn shown_hsv(s: &Studio) -> (f32, f32, f32) {
    match s
        .cfg
        .desk
        .colors
        .get(s.paint)
        .and_then(|c| palette::parse_hex(c))
    {
        Some(c) if palette::from_hsv(s.hsv.0, s.hsv.1, s.hsv.2) == c => s.hsv,
        Some(c) => palette::to_hsv(c),
        None => s.hsv,
    }
}

/// A track to drag along, 0.0 to 1.0, its colours showing where each end
/// goes. Arrow keys step it. `set` gets the value, and whether to save
/// (not until the drag lets go).
fn slider(
    p: Ink,
    key: &'static str,
    label: &str,
    value: f32,
    stops: Vec<(f32, Color)>,
    knob: Color,
    set: fn(&mut Studio, f32, bool),
) -> El {
    let travel = TRACK - KNOB;
    el().key(key)
        .role("slider")
        .label(label.to_string())
        .size(TRACK, 22.0)
        .range_value(value as f64, 0.0, 1.0)
        .on_step(move |s: &mut Studio, step, _| {
            set(s, (value + step as f32 * 0.02).clamp(0.0, 1.0), true)
        })
        .on_drag(move |s: &mut Studio, d: &mut Drag, _| {
            let v = ((d.x - KNOB / 2.0) / travel).clamp(0.0, 1.0);
            match d.phase {
                Phase::Up if d.cancelled() => s.changed(),
                Phase::Up => set(s, v, true),
                _ => set(s, v, false),
            }
        })
        .child(
            el().key("track")
                .absolute(0.0, 4.0)
                .size(TRACK, 14.0)
                .radius(7.0)
                .linear_gradient(FRAC_PI_2, stops)
                .border(p.hair, p.t.card_border)
                .a11y_hidden(),
        )
        .child(
            el().key("knob")
                .absolute(value * travel, 2.0)
                .size(KNOB, KNOB)
                .radius(KNOB / 2.0)
                .fill(knob)
                .border(3.0, Color::WHITE)
                .shadow(1.0, 3.0, p.t.knob_shadow)
                .a11y_hidden(),
        )
}

/// The rows under the palettes while "Custom" is chosen: your colours, a
/// live strip of the palette they make, and the controls for the one picked.
pub(super) fn editor(s: &Studio, p: Ink) -> Vec<El> {
    let colors = &s.cfg.desk.colors;
    let pal = palette::of(&s.cfg);
    let mut paints = row().key("paints").role("radiogroup").gap(8.0).center_y();
    for (i, c) in colors.iter().enumerate() {
        let on = i == s.paint;
        paints = paints.child(
            el().key(format!("paint{i}"))
                .role("radio")
                .label(format!("Color {}", i + 1))
                .checked(on)
                .focusable(true)
                .size(24.0, 24.0)
                .radius(12.0)
                .fill(srgb(palette::parse_hex(c).unwrap_or([0, 0, 0])))
                .border(p.hair, p.t.card_border)
                .outline(if on { 2.0 } else { 0.0 }, 2.0, p.t.text)
                .on_press(move |s: &mut Studio| s.edit_paint(i)),
        );
    }
    if colors.len() < CUSTOM_MAX {
        paints = paints.child(small_button(p, "add-paint", "Add", |s: &mut Studio| {
            s.add_paint()
        }));
    }
    if colors.len() > CUSTOM_MIN {
        paints = paints.child(small_button(
            p,
            "remove-paint",
            "Remove",
            |s: &mut Studio| s.remove_paint(),
        ));
    }
    // The whole palette from quiet to loud, and the logo in it: they change
    // as the sliders move.
    let strip: Vec<(f32, Color)> = (0..=8)
        .map(|k| (k as f32 / 8.0, srgb(pal.rgb(0.2 + 0.8 * k as f32 / 8.0))))
        .collect();
    let top = row()
        .key("custom-colors")
        .px(space::S3)
        .py(10.0)
        .gap(space::S3)
        .center_y()
        .child(paints)
        .child(
            el().key("strip")
                .h(14.0)
                .grow(1.0)
                .min_w(40.0)
                .radius(7.0)
                .linear_gradient(FRAC_PI_2, strip)
                .a11y_hidden(),
        )
        .child(crate::capsule::mark(p.marks, 20.0));

    let (h, sa, v) = shown_hsv(s);
    let now = srgb(palette::from_hsv(h, sa, v));
    let hues = (0..=6)
        .map(|k| {
            (
                k as f32 / 6.0,
                srgb(palette::from_hsv(k as f32 * 60.0, 1.0, 1.0)),
            )
        })
        .collect();
    let sats = vec![
        (0.0, srgb(palette::from_hsv(h, 0.0, v))),
        (1.0, srgb(palette::from_hsv(h, 1.0, v))),
    ];
    let vals = vec![
        (0.0, srgb(palette::from_hsv(h, sa, 0.0))),
        (1.0, srgb(palette::from_hsv(h, sa, 1.0))),
    ];
    let hex_edit = row()
        .key("hex-edit")
        .w(TRACK)
        .gap(8.0)
        .center_y()
        .child(field_box(
            p,
            &s.hex,
            "#ff4f8b",
            false,
            |s: &mut Studio| &mut s.hex,
            |s: &mut Studio| s.apply_hex(),
        ))
        .child(small_button(p, "hex-apply", "Apply", |s: &mut Studio| {
            s.apply_hex()
        }));
    vec![
        top,
        setting(
            p,
            "hue",
            "Hue",
            "",
            slider(
                p,
                "hue-slider",
                "Hue",
                h / 360.0,
                hues,
                now,
                |s, x, save| {
                    let (_, sa, v) = shown_hsv(s);
                    s.set_hsv((x * 360.0, sa, v), save);
                },
            ),
            None,
        ),
        setting(
            p,
            "saturation",
            "Saturation",
            "",
            slider(
                p,
                "saturation-slider",
                "Saturation",
                sa,
                sats,
                now,
                |s, x, save| {
                    let (h, _, v) = shown_hsv(s);
                    s.set_hsv((h, x, v), save);
                },
            ),
            None,
        ),
        setting(
            p,
            "brightness",
            "Brightness",
            "",
            slider(
                p,
                "brightness-slider",
                "Brightness",
                v,
                vals,
                now,
                |s, x, save| {
                    let (h, sa, _) = shown_hsv(s);
                    s.set_hsv((h, sa, x), save);
                },
            ),
            None,
        ),
        setting(p, "hex", "Hex", "", hex_edit, None),
    ]
}

impl Studio {
    /// Switch to your own palette, starting from the icon's colours the
    /// first time.
    pub fn use_custom(&mut self) {
        if self
            .cfg
            .desk
            .colors
            .iter()
            .filter(|c| palette::parse_hex(c).is_some())
            .count()
            < CUSTOM_MIN
        {
            self.cfg.desk.colors = CUSTOM_START.iter().map(|c| c.to_string()).collect();
        }
        self.cfg.theme = CUSTOM.into();
        self.cfg.randomize = false;
        self.edit_paint(self.paint.min(self.cfg.desk.colors.len() - 1));
        self.changed();
    }

    /// Edit the custom palette's colour `i`.
    pub fn edit_paint(&mut self, i: usize) {
        self.paint = i;
        let c = self
            .cfg
            .desk
            .colors
            .get(i)
            .and_then(|c| palette::parse_hex(c))
            .unwrap_or([0xff, 0x4f, 0x8b]);
        self.hsv = palette::to_hsv(c);
        self.hex = TextEdit::new(palette::hex(c));
    }

    /// The colour being edited, from the sliders: shown at once, written
    /// to the settings with `save`.
    pub fn set_hsv(&mut self, hsv: (f32, f32, f32), save: bool) {
        self.hsv = hsv;
        let c = palette::hex(palette::from_hsv(hsv.0, hsv.1, hsv.2));
        if let Some(slot) = self.cfg.desk.colors.get_mut(self.paint) {
            *slot = c.clone();
        }
        self.hex = TextEdit::new(c);
        if save {
            self.changed();
        }
    }

    /// The colour typed into the hex field. One that doesn't read is put
    /// back to the colour it was.
    pub fn apply_hex(&mut self) {
        match palette::parse_hex(&self.hex.text) {
            Some(c) => {
                self.hsv = palette::to_hsv(c);
                if let Some(slot) = self.cfg.desk.colors.get_mut(self.paint) {
                    *slot = palette::hex(c);
                }
                self.hex = TextEdit::new(palette::hex(c));
                self.changed();
            }
            None => self.edit_paint(self.paint),
        }
    }

    /// One more colour, a step round the wheel from the last.
    pub fn add_paint(&mut self) {
        let colors = &mut self.cfg.desk.colors;
        if colors.len() >= CUSTOM_MAX {
            return;
        }
        let last = colors
            .last()
            .and_then(|c| palette::parse_hex(c))
            .unwrap_or([0xff, 0x4f, 0x8b]);
        let (h, s, v) = palette::to_hsv(last);
        colors.push(palette::hex(palette::from_hsv(
            h + 50.0,
            s.max(0.5),
            v.max(0.7),
        )));
        let at = colors.len() - 1;
        self.edit_paint(at);
        self.changed();
    }

    /// Drop the colour being edited, down to two.
    pub fn remove_paint(&mut self) {
        let colors = &mut self.cfg.desk.colors;
        if colors.len() <= CUSTOM_MIN || self.paint >= colors.len() {
            return;
        }
        colors.remove(self.paint);
        let at = self.paint.min(colors.len() - 1);
        self.edit_paint(at);
        self.changed();
    }
}
