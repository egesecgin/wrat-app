//! Notes: takes that go to a Markdown file. Which file, the shortcut, and
//! what was noted today.

use super::controls::*;
use super::meetings_page::open_path;
use super::*;
use std::path::PathBuf;
use wrat_core::notes;

/// What a dated file is called.
const DATED: &str = "%Y-%m-%d.md";

/// The Take a note shortcut's place in `SLOTS`.
pub(super) const NOTE: usize = 6;

/// "24 December 2026", the heading a day has in the file.
fn heading_of(at: &search::Local) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let month = MONTHS[(at.month as usize + 11) % 12];
    format!("## {} {month} {}", at.day, at.year)
}

/// The notes under `heading` (all of them without one), newest first: the
/// time and the words.
fn notes_in(text: &str, heading: Option<&str>) -> Vec<(String, String)> {
    let mut on = heading.is_none();
    let mut found: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(day) = heading
            && line.starts_with("## ")
        {
            on = line.trim_end() == day;
            continue;
        }
        if !on {
            continue;
        }
        let item = line.strip_prefix("- ").and_then(|l| {
            let (at, words) = l.split_once(' ')?;
            let clock = at.len() == 5 && at.as_bytes()[2] == b':';
            clock.then(|| (at.to_string(), words.to_string()))
        });
        match (item, found.last_mut()) {
            (Some(note), _) => found.push(note),
            // The rest of a note is indented; anything else is the person's
            // own.
            (None, Some((_, words))) if line.starts_with("  ") => {
                words.push('\n');
                words.push_str(line.trim());
            }
            _ => {}
        }
    }
    found.reverse();
    found
}

impl Studio {
    /// Every note of a day goes to a file of its own.
    fn dated(&self) -> bool {
        self.cfg.notes.path.contains("%d")
    }

    /// Read what was noted today.
    pub(super) fn load_notes(&mut self) {
        let path = notes::path(&self.cfg);
        let heading = heading_of(&search::local(search::now()));
        let heading = (!self.dated()).then_some(heading.as_str());
        let text = std::fs::read_to_string(path).unwrap_or_default();
        self.today = notes_in(&text, heading);
    }

    fn set_notes(&mut self, path: String) {
        self.cfg.notes.path = path;
        self.changed();
        self.load_notes();
    }

    /// One file, or one for each day beside it.
    fn flip_dated(&mut self) {
        let now = self.cfg.notes.path.clone();
        let dir = PathBuf::from(&now)
            .parent()
            .map(|d| d.display().to_string())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| "~/Documents".into());
        let path = if self.dated() {
            self.one_file
                .take()
                .unwrap_or_else(|| format!("{dir}/Wrat notes.md"))
        } else {
            self.one_file = Some(now);
            format!("{dir}/{DATED}")
        };
        self.set_notes(path);
    }
}

const OLD: &str = "old";
const FRESH: &str = "new";

/// Which file: one that is there, or a new one. For dated files, the folder.
fn change(s: &mut Studio, tx: &mut Tx) {
    let titled = |title: &str| rune::FileDialogOptions {
        title: title.into(),
        ..Default::default()
    };
    if s.dated() {
        return tx.open_folder(
            titled("Folder for notes"),
            |s: &mut Studio, picked, _| match picked {
                Ok(Some(dir)) => {
                    s.one_file = None;
                    s.set_notes(format!("{}/{DATED}", tilde(&dir)));
                }
                Ok(None) => {}
                Err(e) => s.note = e.to_string(),
            },
        );
    }
    let options = [(OLD, "A file you have…"), (FRESH, "A new file…")];
    tx.popup_menu(
        PopupMenu::picker(options, ""),
        "note-change",
        move |_: &mut Studio, picked, tx| {
            let take = |s: &mut Studio, picked: rune::FileDialogResult, _: &mut Tx| match picked {
                Ok(Some(file)) => s.set_notes(tilde(&file)),
                Ok(None) => {}
                Err(e) => s.note = e.to_string(),
            };
            match picked {
                Some(OLD) => tx.open_file(
                    titled("Notes file").filter("Markdown or text", &["md", "markdown", "txt"]),
                    take,
                ),
                Some(FRESH) => {
                    let options = rune::FileDialogOptions {
                        file_name: Some("Notes.md".into()),
                        ..titled("New notes file")
                    };
                    tx.save_file(options.filter("Markdown", &["md"]), take);
                }
                _ => {}
            }
        },
    );
}

pub(super) fn notes_page(s: &Studio, p: Ink) -> El {
    let path = notes::path(&s.cfg);
    let there = path.exists();
    let shown = if s.dated() {
        tilde(&path)
    } else {
        s.cfg.notes.path.clone()
    };
    let rows = vec![
        super::shortcuts::slot_row(s, p, NOTE, "Added to the file, and not pasted"),
        setting(
            p,
            "note-file",
            if s.dated() {
                "Today's file"
            } else {
                "Notes file"
            },
            &shown,
            row()
                .key("note-actions")
                .gap(space::S2)
                .children(there.then(|| {
                    button(p, "note-open", "Open", |s: &mut Studio| {
                        open_path(&notes::path(&s.cfg))
                    })
                }))
                .child(button_tx(p, "note-change", "Change", change)),
            None,
        ),
        setting(
            p,
            "note-dated",
            "A new file each day",
            "Named by the date, for a daily notes folder",
            toggle(p, s.dated()),
            Some(Studio::flip_dated),
        ),
    ];
    let mut page = col()
        .key("notes-page")
        .gap(20.0)
        .child(
            row()
                .key("notes-top")
                .center_y()
                .child(
                    el().key("heading-box")
                        .grow(1.0)
                        .child(heading(p, "Notes", "")),
                )
                .child(take_button(s, p)),
        )
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section_bare(p, "notes", rows));
    page = page.child(if s.today.is_empty() {
        col().key("today").h(120.0).center().gap(10.0).child(
            text("No notes today")
                .key("empty")
                .font(type_::BODY)
                .color(p.t.text_secondary),
        )
    } else {
        let rows = s
            .today
            .iter()
            .enumerate()
            .map(|(i, (at, words))| one(p, i, at, words))
            .collect();
        section(p, "today", "Today", rows)
    });
    page
}

/// Take a note from the page itself: start, and finish.
fn take_button(s: &Studio, p: Ink) -> El {
    let press = |s: &mut Studio| {
        s.send(Cmd::Fired(hotkeys::Fired::Press(Some(hotkeys::NOTE))));
    };
    match &s.status.phase {
        Phase::Recording if s.status.note => danger_button(p, "take-note", "Stop", press),
        Phase::Recording | Phase::Transcribing { .. } => {
            quiet_button(p, "take-note-busy", "Take a note")
        }
        _ => primary_button(p, "take-note", "Take a note", press),
    }
}

fn one(p: Ink, i: usize, at: &str, words: &str) -> El {
    row()
        .key(format!("note{i}"))
        .px(space::S3)
        .py(9.0)
        .gap(14.0)
        .child(
            text(at.to_string())
                .key("at")
                .font(TextStyle::new(12.0, 500.0).lh(19.0).features("'tnum' 1"))
                .color(p.t.text_secondary)
                .w(40.0),
        )
        .child(
            text(words.to_string())
                .key("words")
                .font(TextStyle::new(13.5, 400.0).lh(19.0))
                .color(p.t.text)
                .grow(1.0)
                .min_w(0.0)
                .wrap_anywhere()
                .selectable(true),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todays_notes_are_read_back() {
        let file = "# My own heading\n\n## 3 December 2026\n\n- 23:50 Yesterday's.\n\n## 4 December 2026\n\n- 09:05 Buy lamp oil.\n- [ ] not one of ours\n- 14:32 Ask about the lease.\n  Before Friday.\n";
        let found = notes_in(file, Some("## 4 December 2026"));
        let words: Vec<&str> = found.iter().map(|(_, w)| w.as_str()).collect();
        assert_eq!(
            words,
            ["Ask about the lease.\nBefore Friday.", "Buy lamp oil."]
        );
        assert_eq!(found[1].0, "09:05");
        // A file for each day has no headings.
        assert_eq!(notes_in("- 08:00 One.\n", None).len(), 1);
        assert!(notes_in(file, Some("## 5 December 2026")).is_empty());
    }
}
