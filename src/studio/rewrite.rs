//! A take written again: in a style, or changed as you say, and back. The
//! same menu on the last take and on every one in the history.

use super::controls::*;
use super::meetings_page::sentence;
use super::*;
use wrat_core::history::Entry;

/// Which take: when, and its words.
pub(super) type Which = (u64, String);

pub(super) fn which(e: &Entry) -> Which {
    (e.timestamp, e.text.clone())
}

/// A take being written again, or why it was not.
pub struct Again {
    pub(super) of: Which,
    /// None while the backend writes.
    pub(super) failed: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wanted {
    /// A style's id.
    Style(&'static str),
    /// "Make it shorter".
    Say(String),
}

const SAY: &str = "wrat:say";
const UNDO: &str = "wrat:undo";
const SETUP: &str = "wrat:setup";

/// The entry as it was before: the last rewrite undone, or the words as they
/// were said.
fn earlier(e: &Entry) -> Option<Entry> {
    e.undone().or_else(|| e.as_said())
}

/// The menu on a take. `anchor`: the button it opens from.
pub(super) fn open_menu(s: &mut Studio, tx: &mut Tx, entry: Entry, anchor: String) {
    let undo = earlier(&entry).map(|_| {
        let title = match entry.before {
            Some(_) => "Undo the rewrite",
            None => "Back to what was said",
        };
        PopupItem::new(UNDO, title)
    });
    let menu = if s.cfg.polish.backend.is_empty() {
        PopupMenu::new().item(PopupItem::new(SETUP, "Set up the rewrite first…"))
    } else {
        PopupMenu::new()
            .items(
                polish::STYLE_LABELS
                    .iter()
                    .map(|l| PopupItem::new(l.id, l.name)),
            )
            .separator()
            .item(PopupItem::new(SAY, "Say what to change…"))
    };
    let menu = match undo {
        Some(undo) => menu.separator().item(undo),
        None => menu,
    };
    tx.popup_menu(
        menu,
        anchor,
        move |s: &mut Studio, picked, tx| match picked {
            Some(SETUP) => s.go(Tab::Cleanup),
            Some(UNDO) => s.undo_rewrite(&entry),
            Some(SAY) => {
                s.asking = Some(which(&entry));
                s.wish = TextEdit::new("");
                tx.focus_when_shown("wish", false);
            }
            Some(id) => {
                if let Some(l) = polish::style_label(id) {
                    s.rewrite(entry, Wanted::Style(l.id));
                }
            }
            None => {}
        },
    );
}

impl Studio {
    /// Being written again right now.
    pub(super) fn rewriting(&self, e: &Entry) -> bool {
        self.again
            .as_ref()
            .is_some_and(|a| a.failed.is_none() && a.of == which(e))
    }

    /// Write a take again. The new words take its place in the history.
    pub(super) fn rewrite(&mut self, entry: Entry, how: Wanted) {
        if self.again.as_ref().is_some_and(|a| a.failed.is_none()) {
            return;
        }
        self.asking = None;
        self.again = Some(Again {
            of: which(&entry),
            failed: None,
        });
        let Some(me) = self.me.clone() else { return };
        let cfg = self.cfg.clone();
        std::thread::spawn(move || {
            let how = match &how {
                Wanted::Style(id) => polish::How::Style(id),
                Wanted::Say(what) => polish::How::Instruction(what),
            };
            let done = polish::again(&entry, how, &cfg);
            me.update(move |s: &mut Studio, _| s.rewrote(&entry, done));
        });
    }

    /// What the backend made of it.
    pub(super) fn rewrote(&mut self, old: &Entry, done: Result<String, String>) {
        let failed = match done {
            Ok(text) if text.trim().is_empty() => Some("Nothing came back".to_string()),
            Ok(text) => self
                .put_in_place(old, &old.rewritten(text.trim().to_string()))
                .err(),
            Err(why) => Some(sentence(&why)),
        };
        self.again = failed.map(|why| Again {
            of: which(old),
            failed: Some(why),
        });
    }

    pub(super) fn undo_rewrite(&mut self, entry: &Entry) {
        let Some(old) = earlier(entry) else { return };
        self.again = self.put_in_place(entry, &old).err().map(|why| Again {
            of: which(entry),
            failed: Some(why),
        });
    }

    fn put_in_place(&mut self, old: &Entry, new: &Entry) -> Result<(), String> {
        if !history::replace(old, new) {
            return Err("It is no longer in the history".into());
        }
        self.show_raw = false;
        self.copied = None;
        // The list stays where it was.
        let (selected, show, picking) = (self.selected, self.show, self.picking);
        self.refresh_history();
        (self.selected, self.show, self.picking) = (selected, show, picking);
        Ok(())
    }

    fn wish_said(&mut self) {
        let what = self.wish.text.trim().to_string();
        let Some(of) = self.asking.clone().filter(|_| !what.is_empty()) else {
            return;
        };
        let entry = self.index.newest().find(|e| which(e) == of).cloned();
        match entry {
            Some(entry) => self.rewrite(entry, Wanted::Say(what)),
            None => self.asking = None,
        }
    }
}

/// Under a take's words: the field for what to change, that it is being
/// written, or why it was not.
pub(super) fn under(s: &Studio, p: Ink, e: &Entry) -> Option<El> {
    let of = which(e);
    if s.asking.as_ref() == Some(&of) {
        return Some(
            row()
                .key("ask")
                .w_full()
                .gap(space::S2)
                .center_y()
                // The row under it copies when pressed: not from in here.
                .on_press(|_: &mut Studio| {})
                .child(wish_box(s, p))
                .child(primary_button(p, "wish-go", "Rewrite", Studio::wish_said))
                .child(button(p, "wish-no", "Cancel", |s: &mut Studio| {
                    s.asking = None
                })),
        );
    }
    let again = s.again.as_ref().filter(|a| a.of == of)?;
    let (words, tint) = match &again.failed {
        None => ("Rewriting…".to_string(), p.t.text_secondary),
        Some(why) => (why.clone(), amber(p)),
    };
    Some(
        text(words)
            .key("rewrite-says")
            .font(TextStyle::new(12.0, 500.0).lh(17.0))
            .color(tint)
            .wrap(),
    )
}

fn wish_box(s: &Studio, p: Ink) -> El {
    let t = p.t;
    row()
        .key("wish-box")
        .grow(1.0)
        .min_w(0.0)
        .h(30.0)
        .px(10.0)
        .center_y()
        .radius(radius::MD)
        .fill(t.control_track)
        .border(
            p.hair,
            if s.wish.focused {
                p.accent
            } else {
                t.card_border
            },
        )
        .child(
            text_input(&s.wish, type_::BODY)
                .key("wish")
                .label("What to change")
                .grow(1.0)
                .min_w(0.0)
                .placeholder("Make it shorter", t.text_secondary.alpha(0.6))
                .single_line()
                .color(t.text)
                .caret(t.text, p.accent.alpha(0.3))
                .on_edit(|s: &mut Studio| &mut s.wish)
                .on_input_key(|s: &mut Studio, ev: &KeyEvent, _: &mut Tx| {
                    let esc = ev.key == Key::Escape;
                    if esc {
                        s.asking = None;
                    }
                    esc
                })
                .on_submit(|s: &mut Studio, _: &mut Tx| s.wish_said()),
        )
}
