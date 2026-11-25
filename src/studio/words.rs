//! Your words on the Post-processing page: the dictionary, a list with a
//! row to add to it, and plain-text import and export.

use super::*;
use super::controls::*;

/// A one-line field with its own key, so a click on its box focuses this
/// field and not another one on the page.
pub(super) fn keyed_field(p: Ink, key: &'static str, edit: &TextEdit, placeholder: &str, field: fn(&mut Studio) -> &mut TextEdit, submit: fn(&mut Studio)) -> El {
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
        .grow(1.0)
        .min_w(0.0)
        .h(30.0)
        .px(10.0)
        .radius(radius::MD)
        .fill(p.t.bg)
        .border(p.hair, if edit.focused { p.accent } else { p.t.card_border })
        .center_y()
        .on_press_tx(move |_: &mut Studio, tx: &mut Tx| tx.focus(key, false))
        .child(input)
}

/// The small ✕ that takes one entry out of a list.
pub(super) fn remove_button(p: Ink, key: &str, what: &str, f: impl Fn(&mut Studio) + 'static) -> El {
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
        .child(text("✕").font(TextStyle::new(10.0, 600.0)).color(p.t.text_secondary).a11y_hidden())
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
                .child(text(title.to_string()).key("label").font(type_::BODY).color(p.t.text))
                .child(text(about.to_string()).key("about").font(TextStyle::new(11.5, 400.0)).color(p.t.text_secondary).truncate()),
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
                .child(remove_button(p, "remove", word, move |s: &mut Studio| s.remove_word(i))),
        );
    }
    let typed = !s.word.text.trim().is_empty();
    let add = row()
        .key("add")
        .gap(space::S2)
        .center_y()
        .child(keyed_field(p, "word-input", &s.word, "Add a word or name", |s: &mut Studio| &mut s.word, Studio::add_word))
        .child(if typed { primary_button(p, "add-word", "Add", Studio::add_word) } else { quiet_button(p, "add-word", "Add") });
    let actions = vec![
        button_tx(p, "import-words", "Import", |_: &mut Studio, tx: &mut Tx| {
            let options = rune::FileDialogOptions { title: "Import words".into(), ..Default::default() }.filter("Plain text", &["txt", "text", "md", "csv"]);
            tx.open_file(options, |s: &mut Studio, picked, _| match picked {
                Ok(Some(path)) => s.import_words_from(&path),
                Ok(None) => {}
                Err(e) => s.note = e.to_string(),
            });
        }),
        button_tx(p, "export-words", "Export", |_: &mut Studio, tx: &mut Tx| {
            let options = rune::FileDialogOptions { title: "Export words".into(), file_name: Some("wrat dictionary.txt".into()), ..Default::default() }.filter("Plain text", &["txt"]);
            tx.save_file(options, |s: &mut Studio, picked, _| match picked {
                Ok(Some(path)) => s.export_words_to(&path),
                Ok(None) => {}
                Err(e) => s.note = e.to_string(),
            });
        }),
    ];
    col()
        .key("dictionary")
        .px(space::S3)
        .py(10.0)
        .gap(10.0)
        .child(block_head(p, "Dictionary", "names and terms, spelled exactly", actions))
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
            Err(e) => self.note = format!("Could not read {}: {e}", wrat_core::media::file_name(path)),
        }
    }

    pub(super) fn export_words_to(&mut self, path: &std::path::Path) {
        self.note = match std::fs::write(path, polish::export_words(&self.cfg.polish.dictionary)) {
            Ok(()) => format!("Dictionary saved to {}", wrat_core::media::file_name(path)),
            Err(e) => format!("Could not save {}: {e}", wrat_core::media::file_name(path)),
        };
    }
}

