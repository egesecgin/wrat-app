//! Style per app, on the Post-processing page: a rule for each app you add
//! (picked from the apps running now), each with its own style, language
//! and instructions.

use super::controls::*;
use super::words::{block_head, remove_button};
use super::*;
use wrat_core::config::AppStyle;

/// The menus' id for "as for everything else" (Rune won't show an empty id).
pub(super) const DEFAULT: &str = "wrat:default";
/// The translate menu's id for "no translation in this app".
pub(super) const NONE: &str = "off";

/// The apps open right now, by name, with their bundle ids: the system's,
/// except under test.
pub(super) fn system_apps() -> Vec<(String, String)> {
    wrat_core::paste::running_apps()
}

fn style_name(id: &str) -> String {
    match polish::style_label(id) {
        Some(l) => l.name.to_string(),
        None => "Default style".to_string(),
    }
}

fn translate_name(lang: &str) -> String {
    match lang {
        "" => "Default language".to_string(),
        NONE => "No translation".to_string(),
        lang => format!("To {lang}"),
    }
}

/// A small menu button inside a rule's row.
fn mini_picker(
    p: Ink,
    key: &str,
    shown: &str,
    open: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key.to_string())
        .role("combobox")
        .label(shown.to_string())
        .focusable(true)
        .h(24.0)
        .px(8.0)
        .gap(5.0)
        .center_y()
        .radius(radius::SM)
        .fill(p.t.control_track)
        .border(p.hair, p.t.card_border)
        .hover(p.t.hover)
        .on_press_tx(open)
        .child(
            text(shown.to_string())
                .font(TextStyle::new(11.5, 500.0))
                .color(p.t.text)
                .truncate(),
        )
        .child(
            text("▾")
                .font(TextStyle::new(9.0, 600.0))
                .color(p.t.text_secondary)
                .a11y_hidden(),
        )
}

fn notes_of(i: usize) -> impl for<'a> Fn(&'a mut Studio) -> &'a mut TextEdit {
    move |s: &mut Studio| {
        if s.app_notes.len() != s.cfg.polish.apps.len() {
            s.reload_app_notes();
        }
        if s.app_notes.len() <= i {
            s.app_notes.resize_with(i + 1, || TextEdit::new(""));
        }
        &mut s.app_notes[i]
    }
}

fn rule_row(s: &Studio, p: Ink, i: usize, rule: &AppStyle) -> El {
    let name = if rule.name.is_empty() {
        rule.app.clone()
    } else {
        rule.name.clone()
    };
    let style = mini_picker(
        p,
        "style-pick",
        &style_name(&rule.style),
        move |s: &mut Studio, tx: &mut Tx| {
            let Some(rule) = s.cfg.polish.apps.get(i) else {
                return;
            };
            let mut options = vec![(DEFAULT.to_string(), "Default style".to_string())];
            options.extend(
                polish::STYLE_LABELS
                    .iter()
                    .map(|l| (l.id.to_string(), l.name.to_string())),
            );
            let current = if rule.style.is_empty() {
                DEFAULT.to_string()
            } else {
                rule.style.clone()
            };
            tx.popup_menu(
                PopupMenu::picker(options, &current),
                format!("app{i}/top/style-pick"),
                move |s: &mut Studio, picked, _| {
                    if let (Some(id), Some(rule)) = (picked, s.cfg.polish.apps.get_mut(i)) {
                        rule.style = if id == DEFAULT {
                            String::new()
                        } else {
                            id.to_string()
                        };
                        s.changed();
                    }
                },
            );
        },
    );
    let lang = mini_picker(
        p,
        "lang-pick",
        &translate_name(&rule.translate),
        move |s: &mut Studio, tx: &mut Tx| {
            let Some(rule) = s.cfg.polish.apps.get(i) else {
                return;
            };
            let mut options = vec![
                (DEFAULT.to_string(), "Default language".to_string()),
                (NONE.to_string(), "No translation".to_string()),
            ];
            options.extend(
                polish::TRANSLATE
                    .iter()
                    .map(|l| (l.to_string(), format!("Translate to {l}"))),
            );
            let current = if rule.translate.is_empty() {
                DEFAULT.to_string()
            } else {
                rule.translate.clone()
            };
            tx.popup_menu(
                PopupMenu::picker(options, &current),
                format!("app{i}/top/lang-pick"),
                move |s: &mut Studio, picked, _| {
                    if let (Some(id), Some(rule)) = (picked, s.cfg.polish.apps.get_mut(i)) {
                        rule.translate = if id == DEFAULT {
                            String::new()
                        } else {
                            id.to_string()
                        };
                        s.changed();
                    }
                },
            );
        },
    );
    let empty = TextEdit::new(rule.instructions.clone());
    let edit = s.app_notes.get(i).unwrap_or(&empty);
    let dirty = edit.text.trim() != rule.instructions.trim();
    let notes = text_input(edit, type_::LABEL)
        .key("notes")
        .label(format!("Instructions for {name}"))
        .w_full()
        .placeholder("Instructions for this app", p.t.text_secondary.alpha(0.6))
        .single_line()
        .color(p.t.text)
        .on_edit(notes_of(i))
        .on_submit(move |s: &mut Studio, _: &mut Tx| s.save_app_notes(i));
    let notes_box = row()
        .key("notes-box")
        .label(format!("Instructions for {name}"))
        .grow(1.0)
        .min_w(0.0)
        .h(26.0)
        .px(8.0)
        .radius(radius::SM)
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
        .on_press_tx(move |_: &mut Studio, tx: &mut Tx| {
            tx.focus(format!("app{i}/notes-box/notes"), false)
        })
        .child(notes);
    col()
        .key(format!("app{i}"))
        .role("listitem")
        .label(name.clone())
        .gap(6.0)
        .py(6.0)
        .child(
            row()
                .key("top")
                .gap(6.0)
                .center_y()
                .child(
                    text(name)
                        .key("name")
                        .font(TextStyle::new(12.5, 600.0))
                        .color(p.t.text)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(style)
                .child(lang)
                .child(remove_button(
                    p,
                    "remove",
                    &rule.app,
                    move |s: &mut Studio| s.remove_app(i),
                )),
        )
        .child(
            row()
                .key("bottom")
                .gap(6.0)
                .center_y()
                .child(notes_box)
                .children(dirty.then(|| primary_button_at(p, i))),
        )
}

/// "Save" for one app's instructions.
fn primary_button_at(p: Ink, i: usize) -> El {
    row()
        .key("save-notes")
        .role("button")
        .label("Save")
        .focusable(true)
        .h(26.0)
        .px(space::S3)
        .center()
        .radius(radius::SM)
        .fill(p.accent)
        .on_press(move |s: &mut Studio| s.save_app_notes(i))
        .child(text("Save").font(type_::LABEL).color(p.on_accent))
}

/// Built-in per-app cleanup presets: (bundle id, display name, style id).
pub(super) const SMART_APP_PRESETS: [(&str, &str, &str); 17] = [
    ("com.tinyspeck.slackmacgap", "Slack", "casual"),
    ("com.hnc.Discord", "Discord", "casual"),
    ("com.apple.MobileSMS", "Messages", "casual"),
    ("com.apple.mail", "Mail", "email"),
    ("com.readdle.SparkDesktop", "Spark", "email"),
    ("com.microsoft.Outlook", "Outlook", "email"),
    ("com.microsoft.VSCode", "VS Code", "code"),
    ("com.todesktop.230313mzl4w4u92", "Cursor", "code"),
    ("dev.zed.Zed", "Zed", "code"),
    ("com.apple.Terminal", "Terminal", "code"),
    ("com.mitchellh.ghostty", "Ghostty", "code"),
    ("com.googlecode.iterm2", "iTerm2", "code"),
    ("com.apple.Notes", "Notes", "notes"),
    ("notion.id", "Notion", "notes"),
    ("md.obsidian", "Obsidian", "notes"),
    ("com.openai.chat", "ChatGPT", "clean"),
    ("com.anthropic.claudefordesktop", "Claude", "clean"),
];

pub(super) fn apps_block(s: &Studio, p: Ink) -> El {
    let rules = &s.cfg.polish.apps;
    let presets = button(
        p,
        "add-smart-presets",
        "Add smart app presets",
        |s: &mut Studio| {
            let added = s.add_smart_app_presets();
            s.note = if added == 0 {
                "Smart app presets are already added".into()
            } else if added == 1 {
                "Added 1 smart app preset".into()
            } else {
                format!("Added {added} smart app presets")
            };
        },
    );
    let add = button_tx(
        p,
        "add-app",
        "Add current app…",
        |s: &mut Studio, tx: &mut Tx| {
            let have: Vec<String> = s
                .cfg
                .polish
                .apps
                .iter()
                .map(|r| r.app.to_lowercase())
                .collect();
            s.running = (s.list_apps)()
                .into_iter()
                .filter(|(_, id)| {
                    id != crate::session::BUNDLE_ID && !have.contains(&id.to_lowercase())
                })
                .collect();
            if s.running.is_empty() {
                s.note = "No other apps are open".into();
                return;
            }
            let options: Vec<(String, String)> = s
                .running
                .iter()
                .map(|(name, id)| (id.clone(), name.clone()))
                .collect();
            tx.popup_menu(
                PopupMenu::picker(options, ""),
                "add-app",
                |s: &mut Studio, picked, _| {
                    if let Some(id) = picked {
                        s.add_app(id);
                    }
                },
            );
        },
    );
    let mut list = col().key("list").role("list");
    for (i, rule) in rules.iter().enumerate() {
        if i > 0 {
            list = list.child(
                el().key(format!("sep{i}"))
                    .h(p.hair)
                    .fill(p.t.separator)
                    .a11y_hidden(),
            );
        }
        list = list.child(rule_row(s, p, i, rule));
    }
    col()
        .key("apps")
        .px(space::S3)
        .py(10.0)
        .gap(8.0)
        .child(block_head(
            p,
            "Style per app",
            "its own style, language and instructions",
            vec![],
        ))
        .child(
            row()
                .key("app-actions")
                .flex_wrap()
                .gaps(space::S2, space::S2)
                .center_y()
                .child(presets)
                .child(add),
        )
        .children((!rules.is_empty()).then_some(list))
}

impl Studio {
    /// Add smart default per-app cleanup rules without overwriting any
    /// existing custom rules. Returns how many rules were added.
    pub(super) fn add_smart_app_presets(&mut self) -> usize {
        let mut added = 0;
        for &(app, name, style) in &SMART_APP_PRESETS {
            let exists = self
                .cfg
                .polish
                .apps
                .iter()
                .any(|r| r.app.eq_ignore_ascii_case(app));
            if !exists {
                self.cfg.polish.apps.push(AppStyle {
                    app: app.to_string(),
                    name: name.to_string(),
                    style: style.to_string(),
                    translate: String::new(),
                    instructions: String::new(),
                });
                added += 1;
            }
        }
        if added > 0 {
            self.changed();
            self.reload_app_notes();
        }
        added
    }
    /// The instructions fields, one per rule, as the settings have them.
    pub(super) fn reload_app_notes(&mut self) {
        self.app_notes = self
            .cfg
            .polish
            .apps
            .iter()
            .map(|r| TextEdit::new(r.instructions.clone()))
            .collect();
    }

    pub(super) fn add_app(&mut self, id: &str) {
        let name = self
            .running
            .iter()
            .find(|(_, have)| have == id)
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| id.to_string());
        if polish::add_app_rule(&mut self.cfg.polish.apps, id, &name) {
            self.note.clear();
            self.changed();
            self.reload_app_notes();
        }
    }

    pub(super) fn remove_app(&mut self, i: usize) {
        if i < self.cfg.polish.apps.len() {
            self.cfg.polish.apps.remove(i);
            self.changed();
            self.reload_app_notes();
        }
    }

    pub(super) fn save_app_notes(&mut self, i: usize) {
        let Some(text) = self.app_notes.get(i).map(|e| e.text.trim().to_string()) else {
            return;
        };
        if let Some(rule) = self.cfg.polish.apps.get_mut(i) {
            rule.instructions = text;
            self.changed();
        }
    }
}
