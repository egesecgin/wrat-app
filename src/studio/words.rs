//! Your words on the Post-processing page: the dictionary, a list with a
//! row to add to it, and plain-text import and export.

use super::controls::*;
use super::*;

/// A one-line field with its own key, so a click on its box focuses this
/// field and not another one on the page.
pub(super) fn keyed_field(
    p: Ink,
    key: &'static str,
    edit: &TextEdit,
    placeholder: &str,
    field: fn(&mut Studio) -> &mut TextEdit,
    submit: fn(&mut Studio),
) -> El {
    let input = text_input(edit, type_::BODY)
        .key(key)
        .label(placeholder.to_string())
        .w_full()
        .placeholder(placeholder.to_string(), p.t.text_secondary.alpha(0.6))
        .single_line()
        .color(p.t.text)
        .on_edit(field)
        .on_submit(move |s: &mut Studio, tx: &mut Tx| {
            submit(s);
            // Ready for the next one.
            tx.focus(key, false);
        });
    row()
        .key(format!("{key}-box"))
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
        .on_press_tx(move |_: &mut Studio, tx: &mut Tx| tx.focus(key, false))
        .child(input)
}

/// The small ✕ that takes one entry out of a list.
pub(super) fn remove_button(
    p: Ink,
    key: &str,
    what: &str,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    row()
        .key(key.to_string())
        .role("button")
        .label(format!("Remove {what}"))
        .focusable(true)
        .size(18.0, 18.0)
        .center()
        .radius(9.0)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press(f)
        .child(
            text("✕")
                .font(TextStyle::new(10.0, 600.0))
                .color(p.t.text_secondary)
                .a11y_hidden(),
        )
}

/// The block's title, a line under it, and its buttons on the right.
pub(super) fn block_head(p: Ink, title: &str, about: &str, actions: Vec<El>) -> El {
    row()
        .key("head")
        .gap(space::S2)
        .center_y()
        .child(
            col()
                .key("words")
                .gap(1.0)
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(title.to_string())
                        .key("label")
                        .font(type_::BODY)
                        .color(p.t.text),
                )
                .child(
                    text(about.to_string())
                        .key("about")
                        .font(TextStyle::new(11.5, 400.0))
                        .color(p.t.text_secondary)
                        .truncate(),
                ),
        )
        .children(actions)
}

pub(super) fn dictionary_block(s: &Studio, p: Ink) -> El {
    let words = &s.cfg.polish.dictionary;
    let mut list = row().key("list").role("list").flex_wrap().gaps(6.0, 6.0);
    for (i, word) in words.iter().enumerate() {
        list = list.child(
            row()
                .key(format!("word{i}"))
                .role("listitem")
                .label(word.clone())
                .h(26.0)
                .pl(10.0)
                .pr(4.0)
                .gap(4.0)
                .center_y()
                .radius(13.0)
                .fill(p.t.control_track)
                .border(p.hair, p.t.card_border)
                .child(text(word.clone()).font(type_::LABEL).color(p.t.text))
                .child(remove_button(p, "remove", word, move |s: &mut Studio| {
                    s.remove_word(i)
                })),
        );
    }
    let typed = !s.word.text.trim().is_empty();
    let add = row()
        .key("add")
        .gap(space::S2)
        .center_y()
        .child(keyed_field(
            p,
            "word-input",
            &s.word,
            "Add a word or name",
            |s: &mut Studio| &mut s.word,
            Studio::add_word,
        ))
        .child(if typed {
            primary_button(p, "add-word", "Add", Studio::add_word)
        } else {
            quiet_button(p, "add-word", "Add")
        });
    let actions = vec![
        button_tx(
            p,
            "import-words",
            "Import",
            |_: &mut Studio, tx: &mut Tx| {
                let options = rune::FileDialogOptions {
                    title: "Import words".into(),
                    ..Default::default()
                }
                .filter("Plain text", &["txt", "text", "md", "csv"]);
                tx.open_file(options, |s: &mut Studio, picked, _| match picked {
                    Ok(Some(path)) => s.import_words_from(&path),
                    Ok(None) => {}
                    Err(e) => s.note = e.to_string(),
                });
            },
        ),
        button_tx(
            p,
            "export-words",
            "Export",
            |_: &mut Studio, tx: &mut Tx| {
                let options = rune::FileDialogOptions {
                    title: "Export words".into(),
                    file_name: Some("wrat dictionary.txt".into()),
                    ..Default::default()
                }
                .filter("Plain text", &["txt"]);
                tx.save_file(options, |s: &mut Studio, picked, _| match picked {
                    Ok(Some(path)) => s.export_words_to(&path),
                    Ok(None) => {}
                    Err(e) => s.note = e.to_string(),
                });
            },
        ),
    ];
    col()
        .key("dictionary")
        .px(space::S3)
        .py(10.0)
        .gap(10.0)
        .child(block_head(
            p,
            "Dictionary",
            "names and terms, spelled exactly",
            actions,
        ))
        .children((!words.is_empty()).then_some(list))
        .child(add)
}

impl Studio {
    /// The word typed in the dictionary's field goes in.
    pub(super) fn add_word(&mut self) {
        let word = self.word.text.trim().to_string();
        if word.is_empty() {
            return;
        }
        if polish::add_word(&mut self.cfg.polish.dictionary, &word) {
            self.note.clear();
            self.changed();
        } else {
            self.note = format!("{word} is already in the dictionary");
        }
        self.word = TextEdit::new("");
        self.word.focused = true;
    }

    pub(super) fn remove_word(&mut self, i: usize) {
        if i < self.cfg.polish.dictionary.len() {
            self.cfg.polish.dictionary.remove(i);
            self.note.clear();
            self.changed();
        }
    }

    pub(super) fn import_words_from(&mut self, path: &std::path::Path) {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let added = polish::import_words(&mut self.cfg.polish.dictionary, &text);
                self.note = match added {
                    1 => "1 word added".to_string(),
                    n => format!("{n} words added"),
                };
                if added > 0 {
                    self.changed();
                }
            }
            Err(e) => {
                self.note = format!("Could not read {}: {e}", wrat_core::media::file_name(path))
            }
        }
    }

    pub(super) fn export_words_to(&mut self, path: &std::path::Path) {
        self.note = match std::fs::write(path, polish::export_words(&self.cfg.polish.dictionary)) {
            Ok(()) => format!("Dictionary saved to {}", wrat_core::media::file_name(path)),
            Err(e) => format!("Could not save {}: {e}", wrat_core::media::file_name(path)),
        };
    }
}

/// One replacement in the list: what you say, the start of what it becomes,
/// and its ✕. A click puts it back in the fields to change it.
fn replacement_row(p: Ink, i: usize, r: &wrat_core::config::Replacement) -> El {
    let lines = r.text.lines().count();
    let first = r.text.lines().next().unwrap_or("").to_string();
    let shown = match lines {
        0 | 1 => first,
        2 => format!("{first} … +1 line"),
        n => format!("{first} … +{} lines", n - 1),
    };
    row()
        .key(format!("rep{i}"))
        .role("listitem")
        .label(format!("{} becomes {}", r.say, r.text))
        .min_h(34.0)
        .px(space::S2)
        .gap(space::S2)
        .center_y()
        .radius(radius::MD)
        .hover(p.t.hover)
        .on_press(move |s: &mut Studio| s.edit_replacement(i))
        .child(
            text(r.say.clone())
                .key("say")
                .font(TextStyle::new(12.5, 600.0))
                .color(p.t.text)
                .max_w(170.0)
                .truncate(),
        )
        .child(
            text("→")
                .font(type_::LABEL)
                .color(p.t.text_secondary)
                .a11y_hidden(),
        )
        .child(
            text(shown)
                .key("text")
                .font(type_::LABEL)
                .color(p.t.text_secondary)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(remove_button(p, "remove", &r.say, move |s: &mut Studio| {
            s.remove_replacement(i)
        }))
}

/// Built-in starter voice snippets: (spoken trigger, replacement text).
pub(super) const STARTER_SNIPPETS: [(&str, &str); 4] = [
    ("shrug", r"¯\_(ツ)_/¯"),
    ("check", "✓"),
    ("arrow", "→"),
    ("todo", "- [ ] "),
];

pub(super) fn replacements(s: &Studio, p: Ink) -> El {
    let list = &s.cfg.polish.replacements;
    let mut rows = col().key("list").role("list").gap(2.0);
    for (i, r) in list.iter().enumerate() {
        rows = rows.child(replacement_row(p, i, r));
    }
    let ready = !s.say.text.trim().is_empty() && !s.says.text.trim().is_empty();
    let known = polish::find_replacement(&s.cfg.polish.replacements, &s.say.text).is_some();
    let label = if known { "Save" } else { "Add" };
    // Several lines are fine: a signature, an address.
    let body = text_input(&s.says, type_::BODY)
        .key("says-input")
        .label("Text")
        .w_full()
        .placeholder("Text", p.t.text_secondary.alpha(0.6))
        .color(p.t.text)
        .on_edit(|s: &mut Studio| &mut s.says);
    let body_box = col()
        .key("says-box")
        .label("Text")
        .grow(1.0)
        .min_w(0.0)
        .px(10.0)
        .py(6.0)
        .radius(radius::MD)
        .fill(p.t.bg)
        .border(
            p.hair,
            if s.says.focused {
                p.accent
            } else {
                p.t.card_border
            },
        )
        .on_press_tx(|_: &mut Studio, tx: &mut Tx| tx.focus("says-input", false))
        .child(rune::auto_grow(body, 1, 5));
    let add = row()
        .key("add")
        .gap(space::S2)
        .child(el().key("say-col").w(150.0).child(keyed_field(
            p,
            "say-input",
            &s.say,
            "When I say",
            |s: &mut Studio| &mut s.say,
            |_: &mut Studio| {},
        )))
        .child(body_box)
        .child(if ready {
            primary_button(p, "add-replacement", label, Studio::add_replacement)
        } else {
            quiet_button(p, "add-replacement", label)
        });
    let actions = vec![
        button_tx(
            p,
            "import-replacements",
            "Import",
            |_: &mut Studio, tx: &mut Tx| {
                let options = rune::FileDialogOptions {
                    title: "Import replacements".into(),
                    ..Default::default()
                }
                .filter("Plain text", &["txt", "text"]);
                tx.open_file(options, |s: &mut Studio, picked, _| match picked {
                    Ok(Some(path)) => s.import_replacements_from(&path),
                    Ok(None) => {}
                    Err(e) => s.note = e.to_string(),
                });
            },
        ),
        button_tx(
            p,
            "export-replacements",
            "Export",
            |_: &mut Studio, tx: &mut Tx| {
                let options = rune::FileDialogOptions {
                    title: "Export replacements".into(),
                    file_name: Some("wrat replacements.txt".into()),
                    ..Default::default()
                }
                .filter("Plain text", &["txt"]);
                tx.save_file(options, |s: &mut Studio, picked, _| match picked {
                    Ok(Some(path)) => s.export_replacements_to(&path),
                    Ok(None) => {}
                    Err(e) => s.note = e.to_string(),
                });
            },
        ),
    ];
    let starters = button(
        p,
        "add-starter-snippets",
        "Add starter snippets",
        |s: &mut Studio| {
            let added = s.add_starter_snippets();
            s.note = if added == 0 {
                "Starter snippets are already added".into()
            } else if added == 1 {
                "Added 1 starter snippet".into()
            } else {
                format!("Added {added} starter snippets")
            };
        },
    );
    let block = col()
        .key("replacements-block")
        .px(space::S3)
        .py(10.0)
        .gap(10.0)
        .child(block_head(
            p,
            "Say this, get that",
            "a spoken phrase becomes saved text, exactly",
            vec![],
        ))
        .child(
            row()
                .key("replacement-actions")
                .flex_wrap()
                .gaps(space::S2, space::S2)
                .center_y()
                .child(starters)
                .children(actions),
        )
        .children((!list.is_empty()).then_some(rows))
        .child(add);
    section(p, "replacements", "Replacements", vec![block])
}

impl Studio {
    /// Add built-in starter voice snippets without overwriting any existing
    /// custom replacements. Returns how many snippets were added.
    pub(super) fn add_starter_snippets(&mut self) -> usize {
        let mut added = 0;
        for &(say, text) in &STARTER_SNIPPETS {
            if polish::find_replacement(&self.cfg.polish.replacements, say).is_none() {
                polish::set_replacement(&mut self.cfg.polish.replacements, say, text);
                added += 1;
            }
        }
        if added > 0 {
            self.changed();
        }
        added
    }
    pub(super) fn add_replacement(&mut self) {
        let (say, text) = (
            self.say.text.trim().to_string(),
            self.says.text.trim_end().to_string(),
        );
        if say.is_empty() || text.trim().is_empty() {
            return;
        }
        let new = polish::set_replacement(&mut self.cfg.polish.replacements, &say, &text);
        self.note = if new {
            String::new()
        } else {
            format!("“{say}” changed")
        };
        self.say = TextEdit::new("");
        self.says = TextEdit::new("");
        self.changed();
    }

    /// Back into the fields, to be changed and saved again.
    pub(super) fn edit_replacement(&mut self, i: usize) {
        if let Some(r) = self.cfg.polish.replacements.get(i) {
            self.say = TextEdit::new(r.say.clone());
            self.says = TextEdit::new(r.text.clone());
        }
    }

    pub(super) fn remove_replacement(&mut self, i: usize) {
        if i < self.cfg.polish.replacements.len() {
            self.cfg.polish.replacements.remove(i);
            self.note.clear();
            self.changed();
        }
    }

    pub(super) fn import_replacements_from(&mut self, path: &std::path::Path) {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let before = self.cfg.polish.replacements.clone();
                let added = polish::import_replacements(&mut self.cfg.polish.replacements, &text);
                self.note = match added {
                    1 => "1 replacement added".to_string(),
                    n => format!("{n} replacements added"),
                };
                if self.cfg.polish.replacements != before {
                    self.changed();
                }
            }
            Err(e) => {
                self.note = format!("Could not read {}: {e}", wrat_core::media::file_name(path))
            }
        }
    }

    pub(super) fn export_replacements_to(&mut self, path: &std::path::Path) {
        self.note = match std::fs::write(
            path,
            polish::export_replacements(&self.cfg.polish.replacements),
        ) {
            Ok(()) => format!(
                "Replacements saved to {}",
                wrat_core::media::file_name(path)
            ),
            Err(e) => format!("Could not save {}: {e}", wrat_core::media::file_name(path)),
        };
    }
}
