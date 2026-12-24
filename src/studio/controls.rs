//! The window's controls: cards and rows, switches, segmented pickers,
//! menus, buttons and text fields, drawn the same on every page.

use super::*;
use rune::Icon;

/// An amber for what is missing or went wrong.
pub(super) fn amber(p: Ink) -> Color {
    rune::oklch(if p.dark { 0.8 } else { 0.62 }, 0.15, 70.0)
}

/// Green for what is on, allowed or ready.
pub(super) fn green(p: Ink) -> Color {
    rune::oklch(if p.dark { 0.76 } else { 0.56 }, 0.16, 150.0)
}

/// Red for a take going on, and for what can't be taken back.
pub(super) fn red(p: Ink) -> Color {
    rune::oklch(if p.dark { 0.66 } else { 0.58 }, 0.21, 25.0)
}

/// One of the drawn icons, tinted, silent to a screen reader.
pub(super) fn glyph(icon: &'static Icon, size: f32, tint: Color) -> El {
    rune::icon(icon, size).color(tint).a11y_hidden()
}

/// A round button with only an icon on it. `label` is what a screen reader
/// says and what hovering shows.
pub(super) fn icon_button(
    p: Ink,
    key: &str,
    icon: &'static Icon,
    label: &str,
    f: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(label.to_string())
        .focusable(true)
        .size(26.0, 26.0)
        .center()
        .radius(radius::MD)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press_tx(f)
        .child(glyph(icon, 15.0, p.t.text_secondary))
}

/// How big a drawn key is: beside a label, in a row, or the one thing on
/// the screen.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Cap {
    Small,
    Row,
    Huge,
}

/// The keys of a shortcut, one by one, as they are printed on the keyboard.
pub(super) fn caps_of(combo: &Combo) -> Vec<String> {
    if !cfg!(target_os = "macos") {
        return combo.human().split('+').map(str::to_string).collect();
    }
    if let Some(name) = combo.sided() {
        let said = match name {
            "fn" => "fn".to_string(),
            n => {
                let side = if n.starts_with('l') { "Left" } else { "Right" };
                let sign = match &n[1..] {
                    "ctrl" => "⌃",
                    "alt" => "⌥",
                    "shift" => "⇧",
                    _ => "⌘",
                };
                format!("{side} {sign}")
            }
        };
        return vec![said];
    }
    let mut caps: Vec<String> = [
        (combo.ctrl, "⌃"),
        (combo.alt, "⌥"),
        (combo.shift, "⇧"),
        (combo.cmd, "⌘"),
    ]
    .into_iter()
    .filter(|(held, _)| *held)
    .map(|(_, sign)| sign.to_string())
    .collect();
    if !combo.key.is_empty() {
        caps.push(match combo.key.as_str() {
            "left" => "←".into(),
            "right" => "→".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "backspace" => "⌫".into(),
            "minus" => "-".into(),
            "equal" => "=".into(),
            "comma" => ",".into(),
            "period" => ".".into(),
            "slash" => "/".into(),
            "backquote" => "`".into(),
            "semicolon" => ";".into(),
            "quote" => "'".into(),
            "backslash" => "\\".into(),
            "bracketleft" => "[".into(),
            "bracketright" => "]".into(),
            _ => crate::capsule::pretty(&Combo {
                key: combo.key.clone(),
                ..Combo::default()
            }),
        });
    }
    caps
}

/// What the keyboard prints beside a modifier's sign.
fn cap_name(sign: &str) -> Option<&'static str> {
    Some(match sign {
        "⌃" => "control",
        "⌥" => "option",
        "⇧" => "shift",
        "⌘" => "command",
        _ => return None,
    })
}

/// One key, drawn: a raised cap with its sign. `lit`: it is being pressed.
fn keycap(p: Ink, key: String, sign: String, size: Cap, lit: bool) -> El {
    let (h, pad, font, round, depth) = match size {
        Cap::Small => (18.0, 5.0, 11.0, 4.5, 1.0),
        Cap::Row => (24.0, 7.0, 12.5, 6.0, 1.5),
        Cap::Huge => (72.0, 16.0, 24.0, 13.0, 4.0),
    };
    let (face, side) = if lit {
        (p.accent, p.accent.alpha(0.55))
    } else if p.dark {
        (
            rune::oklch(0.335, 0.006, 265.0),
            rune::oklch(0.14, 0.004, 265.0),
        )
    } else {
        (Color::WHITE, rune::oklch(0.8, 0.006, 265.0))
    };
    let ink = if lit { p.on_accent } else { p.t.text };
    // The cap sits above its side; pressed, it goes down onto it.
    let down = if lit { depth - 0.5 } else { 0.0 };
    row()
        .key(key)
        .h(h + depth)
        .pt(down)
        .motion(motion::SNAPPY)
        .child(
            row()
                .key("cap")
                .h(h)
                .min_w(h)
                .px(pad)
                .center()
                .radius(round)
                .fill(face)
                .border(
                    p.hair,
                    if p.dark {
                        Color::WHITE.alpha(0.12)
                    } else {
                        Color::BLACK.alpha(0.14)
                    },
                )
                .shadow(depth - down, 0.0, side)
                .motion(motion::SNAPPY)
                .child(
                    col()
                        .key("print")
                        .items_center()
                        .child(
                            text(sign.clone())
                                .font(TextStyle::new(font, 550.0))
                                .color(ink),
                        )
                        // Big enough to say its name, as the keyboard does.
                        .children((size == Cap::Huge).then(|| cap_name(&sign)).flatten().map(
                            |name| {
                                text(name)
                                    .key("name")
                                    .font(TextStyle::new(11.5, 500.0))
                                    .color(ink.alpha(0.75))
                            },
                        )),
                ),
        )
}

/// A shortcut as the keys it is.
pub(super) fn keycaps(p: Ink, combo: &Combo, size: Cap, lit: bool) -> El {
    let gap = match size {
        Cap::Small => 2.0,
        Cap::Row => 4.0,
        Cap::Huge => 12.0,
    };
    let mut keys = row().key("keycaps").gap(gap).center_y().a11y_hidden();
    for (i, sign) in caps_of(combo).into_iter().enumerate() {
        keys = keys.child(keycap(p, format!("key{i}"), sign, size, lit));
    }
    keys
}

/// A round mark for one choice of several: filled when it is the one.
pub(super) fn radio_dot(p: Ink, on: bool) -> El {
    el().key("radio")
        .size(18.0, 18.0)
        .radius(9.0)
        .center()
        .fill(if on { p.accent } else { Color::TRANSPARENT })
        .border(if on { 0.0 } else { 1.5 }, p.t.text_secondary.alpha(0.45))
        .motion(motion::SNAPPY)
        .a11y_hidden()
        .child(
            el().key("pip")
                .size(if on { 7.0 } else { 0.0 }, if on { 7.0 } else { 0.0 })
                .radius(3.5)
                .fill(p.on_accent),
        )
}

/// A thin line that fills up.
pub(super) fn progress(p: Ink, label: &str, done: f32) -> El {
    let done = done.clamp(0.0, 1.0);
    row()
        .key("track")
        .role("progressbar")
        .label(label.to_string())
        .w_full()
        .h(4.0)
        .radius(2.0)
        .fill(p.t.control_off)
        .child(
            el().key("fill")
                .h(4.0)
                .min_w(4.0)
                .grow(done.max(0.001))
                .radius(2.0)
                .fill(p.accent),
        )
        .child(el().key("rest").h(4.0).grow((1.0 - done).max(0.0)))
}

/// A section that is put away until it is asked for: its title, what is in
/// it in a few words, and the rows once it is open.
pub(super) fn fold(
    s: &Studio,
    p: Ink,
    key: &'static str,
    title: &str,
    says: &str,
    rows: Vec<El>,
) -> El {
    let open = s.unfolded.contains(&key);
    let head = row()
        .key(format!("{key}-fold"))
        .role("button")
        .label(title)
        .expanded(open)
        .focusable(true)
        .min_h(44.0)
        .px(space::S3)
        .gap(space::S3)
        .center_y()
        .radius(radius::MD)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press(move |s: &mut Studio| s.fold(key))
        .child(
            text(title.to_string())
                .key("fold-title")
                .font(type_::TITLE)
                .color(p.t.text),
        )
        .child(
            text(says.to_string())
                .key("fold-says")
                .font(TextStyle::new(11.5, 400.0))
                .color(p.t.text_secondary)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(glyph(
            if open { &icons::DOWN } else { &icons::RIGHT },
            15.0,
            p.t.text_secondary,
        ));
    let mut c = card(p, "card").padding(space::S1).child(head);
    if open {
        for (i, r) in rows.into_iter().enumerate() {
            c = c
                .child(
                    el().key(format!("sep{i}"))
                        .h(p.hair)
                        .mx(space::S3)
                        .fill(p.t.separator)
                        .a11y_hidden(),
                )
                .child(r);
        }
    }
    col().key(key).child(c)
}

pub(super) fn heading(p: Ink, title: &str, aside: &str) -> El {
    col()
        .key("heading")
        .gap(3.0)
        .child(
            text(title)
                .key("title")
                .font(TextStyle::new(22.0, 680.0))
                .color(p.t.text),
        )
        .children((!aside.is_empty()).then(|| {
            text(aside.to_string())
                .key("aside")
                .font(type_::BODY)
                .color(p.t.text_secondary)
                .wrap()
        }))
}

/// The box a one-line text field sits in. A click anywhere on it focuses
/// the field.
pub(super) fn field_box(
    p: Ink,
    edit: &TextEdit,
    placeholder: &str,
    secure: bool,
    field: fn(&mut Studio) -> &mut TextEdit,
    submit: fn(&mut Studio),
) -> El {
    let mut input = text_input(edit, type_::BODY)
        .key("input")
        .label(placeholder.to_string())
        .w_full()
        .placeholder(placeholder.to_string(), p.t.text_secondary.alpha(0.6))
        .single_line()
        .color(p.t.text)
        .on_edit(field)
        .on_submit(move |s: &mut Studio, _: &mut Tx| submit(s));
    if secure {
        input = input.secure();
    }
    row()
        .key("field")
        .label(placeholder.to_string())
        .grow(1.0)
        .min_w(0.0)
        .h(30.0)
        .px(10.0)
        .radius(radius::MD)
        .fill(p.t.bg)
        .border(
            p.hair,
            if edit.focused {
                p.accent
            } else {
                p.t.card_border
            },
        )
        .center_y()
        .on_press_tx(|_: &mut Studio, tx: &mut Tx| tx.focus("input", false))
        .child(input)
}

/// A labelled text field and a Save button: the label on the left like every
/// other row, the field taking the room between.
#[allow(clippy::too_many_arguments)]
pub(super) fn field_row(
    p: Ink,
    key: &str,
    label: &str,
    edit: &TextEdit,
    placeholder: &str,
    secure: bool,
    field: fn(&mut Studio) -> &mut TextEdit,
    save: fn(&mut Studio),
) -> El {
    let typed = !edit.text.trim().is_empty();
    row()
        .key(key)
        .min_h(48.0)
        .px(space::S3)
        .gap(space::S3)
        .center_y()
        .child(
            text(label.to_string())
                .key("label")
                .font(type_::BODY)
                .color(p.t.text)
                .w(FIELD_LABEL),
        )
        .child(field_box(p, edit, placeholder, secure, field, save))
        .children(if typed {
            Some(primary_button(p, "save", "Save", save))
        } else {
            // In a narrow window the field needs the room.
            (p.w >= 480.0).then(|| quiet_button(p, "save", "Save"))
        })
}

/// Points. The label column beside a text field.
pub(super) const FIELD_LABEL: f32 = 96.0;

/// A word in a rounded tint: where a permission stands.
pub(super) fn pill(key: &str, words: &str, tint: Color) -> El {
    row()
        .key(key)
        .h(22.0)
        .px(9.0)
        .center()
        .radius(11.0)
        .fill(tint.alpha(0.18))
        .child(
            text(words.to_string())
                .font(TextStyle::new(11.5, 600.0))
                .color(tint),
        )
}

/// One choice in a block of them. `muted`: it is chosen, but nothing uses
/// the choice right now.
pub(super) fn chip(p: Ink, key: &str, title: &'static str, on: bool, muted: bool) -> El {
    let fill = match (on, muted) {
        (true, false) => p.accent,
        (true, true) => p.t.text_secondary.alpha(0.35),
        _ => p.t.control_track,
    };
    row()
        .key(key)
        .role("radio")
        .label(title)
        .checked(on)
        .focusable(true)
        .h(26.0)
        .px(11.0)
        .center()
        .radius(13.0)
        .fill(fill)
        .hover(if on { Color::TRANSPARENT } else { p.t.hover })
        .child(text(title).font(type_::LABEL).color(if on && !muted {
            p.on_accent
        } else {
            p.t.text
        }))
}

/// A block of choices, all in sight, one of them on.
pub(super) fn chips(
    p: Ink,
    key: &str,
    options: &[(&'static str, &'static str)],
    current: &str,
    muted: bool,
    set: fn(&mut Studio, &'static str),
) -> El {
    let mut block = row()
        .key(format!("{key}-chips"))
        .role("radiogroup")
        .flex_wrap()
        .gaps(6.0, 6.0);
    for &(id, title) in options {
        let key = format!("{key}-{}", if id.is_empty() { "off" } else { id });
        block = block.child(
            chip(p, &key, title, current == id, muted).on_press(move |s: &mut Studio| set(s, id)),
        );
    }
    block
}

pub(super) fn card(p: Ink, key: &str) -> El {
    col()
        .key(key)
        .fill(p.t.card)
        .radius(radius::LG)
        .border(p.hair, p.t.card_border)
        .shadow(1.0, 2.0, p.t.shadow)
}

pub(super) fn section(p: Ink, key: &str, title: &str, rows: Vec<El>) -> El {
    section_tagged(p, key, title, None, rows)
}

/// A card of rows with no title over it.
pub(super) fn section_bare(p: Ink, key: &str, rows: Vec<El>) -> El {
    let mut c = card(p, "card").w_full().padding(space::S1);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            c = c.child(
                el().key(format!("sep{i}"))
                    .h(p.hair)
                    .mx(space::S3)
                    .fill(p.t.separator)
                    .a11y_hidden(),
            );
        }
        c = c.child(r);
    }
    col().key(key).w_full().child(c)
}

/// A section with a small tag beside its title, saying what state it is in.
pub(super) fn section_tagged(
    p: Ink,
    key: &str,
    title: &str,
    tag: Option<&str>,
    rows: Vec<El>,
) -> El {
    let mut c = card(p, "card").padding(space::S1);
    let n = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        c = c.child(r);
        if i + 1 < n {
            c = c.child(
                el().key(format!("sep{i}"))
                    .h(p.hair)
                    .mx(space::S3)
                    .fill(p.t.separator)
                    .a11y_hidden(),
            );
        }
    }
    let header = row()
        .key("header")
        .ml(space::S3)
        .gap(space::S2)
        .center_y()
        .child(
            text(title)
                .key("title")
                .font(type_::SECTION)
                .color(p.t.text_secondary),
        )
        .children(tag.map(|tag| {
            row()
                .key("tag")
                .h(18.0)
                .px(7.0)
                .center()
                .radius(9.0)
                .fill(p.t.control_track)
                .border(p.hair, p.t.card_border)
                .child(
                    text(tag.to_string())
                        .font(TextStyle::new(10.5, 600.0))
                        .color(p.t.text_secondary),
                )
        }));
    col().key(key).gap(space::S2).child(header).child(c)
}

/// One row: what it is, a line about it, and its control. With `flip`, the
/// whole row is the switch.
pub(super) fn setting(
    p: Ink,
    key: &str,
    label: &str,
    about: &str,
    control: El,
    flip: Option<fn(&mut Studio)>,
) -> El {
    // A long value in the control never squeezes the label away.
    let mut words = col().key("words").gap(1.0).grow(1.0).min_w(64.0).child(
        text(label)
            .key("label")
            .font(type_::BODY)
            .color(p.t.text)
            .truncate(),
    );
    if !about.is_empty() {
        words = words.child(
            text(about.to_string())
                .key("about")
                .font(TextStyle::new(11.5, 400.0))
                .color(p.t.text_secondary)
                .truncate(),
        );
    }
    // The switch drawn as `control`, if it is one: its state goes on the row,
    // which is what VoiceOver reads ("Keep my clipboard, switch, off").
    let on = TOGGLE_STATE.take();
    let mut r = row()
        .key(key)
        .min_h(if about.is_empty() { 44.0 } else { 52.0 })
        .px(space::S3)
        .gap(space::S3)
        .center_y()
        .radius(radius::MD)
        .label(label)
        .child(words)
        .child(control);
    if let Some(f) = flip {
        r = r
            .role("switch")
            .hover(p.t.hover)
            .press(p.t.press)
            .focusable(true)
            .on_press(f);
        if let Some(on) = on {
            r = r.checked(on);
        }
    }
    r
}

thread_local! {
    /// The state of the switch `toggle` drew last, for the `setting` row it
    /// is handed to (the row, not the drawing, is the accessible control).
    static TOGGLE_STATE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

pub(super) fn hint_row(p: Ink, key: &str, words: &str) -> El {
    row().key(key).px(space::S3).py(space::S2).child(
        text(words.to_string())
            .font(TextStyle::new(11.5, 400.0).lh(17.0))
            .color(p.t.text_secondary)
            .wrap(),
    )
}

pub(super) fn note(p: Ink, words: &str) -> El {
    text(words.to_string())
        .key("note")
        .font(type_::LABEL)
        .color(p.accent)
        .ml(space::S3)
        .wrap()
}

pub(super) fn banner(p: Ink, key: &str, words: &str, tint: Color) -> El {
    row()
        .key(key)
        .w_full()
        .px(space::S3)
        .py(10.0)
        .gap(space::S2)
        .radius(radius::LG)
        .fill(tint.alpha(if p.dark { 0.12 } else { 0.16 }))
        .border(p.hair, tint.alpha(0.4))
        .child(
            col().key("words").grow(1.0).min_w(0.0).child(
                text(words.to_string())
                    .font(TextStyle::new(12.5, 450.0).lh(18.0))
                    .color(p.t.text)
                    .wrap()
                    .selectable(true),
            ),
        )
}

/// What a speech engine is missing: the sentence, then what to do about it.
/// The command sits in a chip of its own, never broken across lines, and a
/// click copies it; the page that helps is a button. `tint` draws it as a
/// banner, without one it is a row in a card.
pub(super) fn engine_missing(
    p: Ink,
    key: &str,
    m: &engine::Missing,
    link: &str,
    tint: Option<Color>,
) -> El {
    let mut actions = row()
        .key("fix")
        .flex_wrap()
        .gaps(space::S2, space::S2)
        .center_y();
    if let Some(command) = &m.command {
        let copied = command.clone();
        actions = actions.child(
            row()
                .key("command")
                .role("button")
                .label(format!("Copy {command}"))
                .focusable(true)
                .h(28.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(radius::MD)
                .fill(p.t.bg)
                .border(p.hair, p.t.card_border)
                .hover(p.t.hover)
                .press(p.t.press)
                .on_press(move |s: &mut Studio| {
                    if wrat_core::clipboard::copy(&copied).is_ok() {
                        s.note = "Command copied".into();
                    }
                })
                .child(
                    text(command.clone())
                        .key("command-text")
                        .font(TextStyle::new(12.0, 500.0).mono())
                        .color(p.t.text),
                )
                .child(
                    text("Copy")
                        .font(TextStyle::new(11.0, 600.0))
                        .color(p.t.text_secondary)
                        .a11y_hidden(),
                ),
        );
    }
    if let Some(url) = &m.url {
        let url = url.clone();
        actions = actions.child(button_tx(
            p,
            "open-link",
            link,
            move |_: &mut Studio, tx: &mut Tx| {
                let _ = tx.open_url(&url);
            },
        ));
    }
    let has_actions = m.command.is_some() || m.url.is_some();
    let block = col()
        .key(key)
        .w_full()
        .gap(8.0)
        .child(
            text(m.message.clone())
                .key("message")
                .font(TextStyle::new(12.5, 450.0).lh(18.0))
                .color(p.t.text)
                .wrap()
                .selectable(true),
        )
        .children(has_actions.then_some(actions));
    match tint {
        Some(tint) => block
            .px(space::S3)
            .py(10.0)
            .radius(radius::LG)
            .fill(tint.alpha(if p.dark { 0.12 } else { 0.16 }))
            .border(p.hair, tint.alpha(0.4)),
        None => block.px(space::S3).py(10.0),
    }
}

pub(super) fn toggle(p: Ink, on: bool) -> El {
    TOGGLE_STATE.set(Some(on));
    let (w, h, k) = (38.0, 22.0, 18.0);
    let inset = (h - k) / 2.0;
    el().key("switch")
        .size(w, h)
        .radius(h / 2.0)
        .fill(if on { p.accent } else { p.t.control_off })
        .motion(motion::SNAPPY)
        .a11y_hidden()
        .child(
            el().key("knob")
                .size(k, k)
                .absolute(if on { w - k - inset } else { inset }, inset)
                .radius(k / 2.0)
                .fill(p.t.knob)
                .shadow(1.0, 3.0, p.t.knob_shadow),
        )
}

/// Pick one of a few. `set` gets the chosen id.
pub(super) fn segmented(
    p: Ink,
    key: &str,
    options: &[(&str, &str)],
    current: &str,
    set: fn(&mut Studio, &str),
) -> El {
    let (h, pad) = (28.0, 2.0);
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, title)| (title.chars().count() as f32 * 6.6 + 22.0).max(46.0))
        .collect();
    let idx = options
        .iter()
        .position(|(id, _)| *id == current)
        .unwrap_or(0);
    let mut segs = row().key("segments");
    for (i, (id, title)) in options.iter().copied().enumerate() {
        let selected = i == idx;
        let chosen = id.to_string();
        segs = segs.child(
            el().key(id)
                .role("segment")
                .label(title)
                .checked(selected)
                .focusable(true)
                .size(widths[i], h - 2.0 * pad)
                .center()
                .radius(radius::SM)
                .hover(if selected {
                    Color::TRANSPARENT
                } else {
                    p.t.hover
                })
                .on_press(move |s: &mut Studio| set(s, &chosen))
                .child(
                    text(title.to_string())
                        .font(type_::LABEL)
                        .color(if selected {
                            p.t.text
                        } else {
                            p.t.text_secondary
                        })
                        .a11y_hidden(),
                ),
        );
    }
    el().key(format!("{key}-control"))
        .role("segmented")
        .size(widths.iter().sum::<f32>() + 2.0 * pad, h)
        .padding(pad)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .motion(motion::SNAPPY)
        .child(
            el().key("indicator")
                .size(widths[idx], h - 2.0 * pad)
                .absolute(pad + widths[..idx].iter().sum::<f32>(), pad)
                .radius(radius::SM)
                .fill(p.t.indicator)
                .shadow(1.0, 3.0, p.t.shadow)
                .a11y_hidden(),
        )
        .child(segs)
}

/// A button that opens a menu of choices. `key` is also the menu's anchor.
pub(super) fn picker(p: Ink, key: &'static str, shown: &str, open: fn(&mut Studio, &mut Tx)) -> El {
    row()
        .key(key)
        .role("combobox")
        .label(shown.to_string())
        .focusable(true)
        .h(28.0)
        .max_w(300.0)
        .min_w(0.0)
        .shrink()
        .px(space::S3)
        .gap(space::S2)
        .center_y()
        .radius(radius::MD)
        .fill(p.t.control_track)
        .border(p.hair, p.t.card_border)
        .hover(p.t.hover)
        .on_press_tx(open)
        .child(
            text(shown.to_string())
                .font(type_::BODY)
                .color(p.t.text)
                .truncate(),
        )
        .child(glyph(&icons::DOWN, 13.0, p.t.text_secondary))
}

/// A picker that can't be opened right now; the row says why.
pub(super) fn picker_off(p: Ink, key: &'static str, shown: &str) -> El {
    row()
        .key(key)
        .role("combobox")
        .label(shown.to_string())
        .disabled(true)
        .h(28.0)
        .max_w(300.0)
        .px(space::S3)
        .gap(space::S2)
        .center_y()
        .radius(radius::MD)
        .fill(p.t.control_track)
        .border(p.hair, p.t.card_border)
        .opacity(0.5)
        .child(
            text(shown.to_string())
                .font(type_::BODY)
                .color(p.t.text_secondary)
                .truncate(),
        )
        .child(glyph(&icons::DOWN, 13.0, p.t.text_secondary))
}

pub(super) fn button(p: Ink, key: &str, label: &str, f: fn(&mut Studio)) -> El {
    button_tx(p, key, label, move |s: &mut Studio, _: &mut Tx| f(s))
}

pub(super) fn button_tx(
    p: Ink,
    key: &str,
    label: &str,
    f: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.0)
        .px(space::S3)
        .center()
        .radius(radius::MD)
        .fill(p.t.control_track)
        .border(p.hair, p.t.card_border)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press_tx(f)
        .child(text(label).font(type_::LABEL).color(p.t.text))
}

/// A button for a row inside something pressable, like a history entry.
pub(super) fn small_button(
    p: Ink,
    key: &str,
    label: &str,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(22.0)
        .px(8.0)
        .center()
        .radius(radius::SM)
        .fill(p.t.control_track)
        .border(p.hair, p.t.card_border)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press(f)
        .child(
            text(label)
                .font(TextStyle::new(11.5, 500.0))
                .color(p.t.text),
        )
}

/// The one button in a group that does something now.
pub(super) fn primary_button(p: Ink, key: &str, label: &str, f: fn(&mut Studio)) -> El {
    primary_button_tx(p, key, label, move |s: &mut Studio, _: &mut Tx| f(s))
}

pub(super) fn primary_button_tx(
    p: Ink,
    key: &str,
    label: &str,
    f: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.0)
        .px(space::S3)
        .center()
        .radius(radius::MD)
        .fill(p.accent)
        .hover(Color::WHITE.alpha(0.12))
        .press(Color::BLACK.alpha(0.12))
        .on_press_tx(f)
        .child(text(label).font(type_::LABEL).color(p.on_accent))
}

/// A button that can't be pressed yet (nothing typed to save).
pub(super) fn quiet_button(p: Ink, key: &str, label: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .disabled(true)
        .h(28.0)
        .px(space::S3)
        .center()
        .radius(radius::MD)
        .fill(p.t.control_track)
        .opacity(0.45)
        .child(text(label).font(type_::LABEL).color(p.t.text_secondary))
}

/// Where something stands, in the place its button would be: a tick and
/// "Saved".
pub(super) fn state_label(p: Ink, key: &str, label: &str) -> El {
    row()
        .key(key)
        .label(label)
        .h(28.0)
        .px(4.0)
        .gap(5.0)
        .center_y()
        .child(glyph(&icons::CHECK, 13.0, p.t.text_secondary))
        .child(text(label).font(type_::LABEL).color(p.t.text_secondary))
}

/// A button whose action can't be taken back.
pub(super) fn danger_button(p: Ink, key: &str, label: &str, f: fn(&mut Studio)) -> El {
    let red = rune::oklch(if p.dark { 0.7 } else { 0.58 }, 0.19, 25.0);
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.0)
        .px(space::S3)
        .center()
        .radius(radius::MD)
        .fill(red.alpha(0.12))
        .border(p.hair, red.alpha(0.5))
        .hover(red.alpha(0.2))
        .press(red.alpha(0.28))
        .on_press(f)
        .child(text(label).font(TextStyle::new(12.0, 600.0)).color(red))
}
