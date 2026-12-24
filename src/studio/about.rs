//! About: the version, updates, and where wrat comes from.

use super::controls::*;
use super::*;
use crate::update::{self, Stage};
use wrat_core::update::Product;

/// What is new in a release, one line each, its headings left out.
fn news(notes: &str) -> Vec<String> {
    notes
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.trim_start_matches(['-', '*', ' ']).to_string())
        .take(6)
        .collect()
}

/// The version that is out: what is new in it, and one button that gets it.
fn newer_card(s: &Studio, p: Ink, r: &wrat_core::update::Release) -> El {
    let t = p.t;
    let u = &s.update;
    let page = |label: &str| {
        button(p, "download-page", label, |s: &mut Studio| {
            update::open_page(s)
        })
    };
    let mut actions = row()
        .key("newer-actions")
        .flex_wrap()
        .gaps(space::S2, space::S2)
        .center_y();
    actions = match &u.stage {
        _ if u.reopen.is_some() => actions.child(quiet_button(p, "update-busy", "Waiting…")),
        _ if u.brewing.is_some() => actions.child(quiet_button(p, "update-busy", "Installing…")),
        Stage::Checking | Stage::Downloading(..) | Stage::Installing => {
            actions.child(quiet_button(p, "update-busy", "Working…"))
        }
        _ if u.brew => actions
            .child(primary_button(
                p,
                "brew-update",
                "Update with Homebrew",
                update::brew_now,
            ))
            .child(button(
                p,
                "copy-brew",
                "Copy the command",
                |s: &mut Studio| {
                    s.note = match (s.copy)(update::BREW) {
                        Ok(()) => "Copied".into(),
                        Err(why) => why,
                    };
                },
            )),
        _ if u.installable() => actions
            .child(primary_button(
                p,
                "install-update",
                if u.trouble.is_some() {
                    "Try again"
                } else {
                    "Install and relaunch"
                },
                update::install_now,
            ))
            .children(u.trouble.is_some().then(|| page("Open download page"))),
        _ => actions.child(primary_button(
            p,
            "download-page",
            "Open download page",
            |s: &mut Studio| update::open_page(s),
        )),
    };
    let done = match u.stage {
        Stage::Downloading(done, total) if total > 0 => Some(done as f32 / total as f32),
        _ => None,
    };
    let mut list = col().key("release-notes").gap(6.0);
    for (i, line) in news(&r.notes).into_iter().enumerate() {
        list = list.child(
            row()
                .key(format!("news{i}"))
                .gap(10.0)
                .child(
                    el().key("bullet")
                        .size(5.0, 5.0)
                        .mt(7.0)
                        .radius(2.5)
                        .fill(p.accent)
                        .a11y_hidden(),
                )
                .child(
                    text(line)
                        .font(TextStyle::new(13.0, 400.0).lh(19.0))
                        .color(t.text)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }
    let has_news = !r.notes.trim().is_empty();
    col()
        .key("newer")
        .w_full()
        .px(20.0)
        .py(18.0)
        .gap(14.0)
        .radius(16.0)
        .fill(p.accent.alpha(if p.dark { 0.12 } else { 0.08 }))
        .border(1.0, p.accent.alpha(0.5))
        .child(
            col()
                .key("newer-head")
                .gap(3.0)
                .child(
                    text(format!("Wrat {} is out", r.version))
                        .key("newer-title")
                        .font(TextStyle::new(19.0, 680.0))
                        .color(t.text),
                )
                .child(
                    text(match &r.needs_os {
                        Some(os) => format!("It needs macOS {os}. You have {}", update::VERSION),
                        None => format!("You have {}", update::VERSION),
                    })
                    .key("newer-have")
                    .font(type_::LABEL)
                    .color(t.text_secondary),
                ),
        )
        .children(has_news.then_some(list))
        .children(u.failure().map(|why| {
            text(why.to_string())
                .key("update-failure")
                .font(TextStyle::new(12.5, 480.0).lh(18.0))
                .color(amber(p))
                .wrap()
                .selectable(true)
        }))
        .children(done.map(|d| progress(p, "Downloading the update", d)))
        .child(actions)
}

pub(super) fn about(s: &Studio, p: Ink) -> El {
    let u = &s.update;
    let state = match (&u.stage, &u.missed) {
        _ if u.reopen.is_some() => u.line(),
        (Stage::Checking, _) => "Checking…".to_string(),
        (_, Some(why)) => format!("Could not check. {why}"),
        (Stage::Unchecked, _) => "Not checked yet".to_string(),
        (Stage::UpToDate, _) => "Up to date".to_string(),
        _ => u.line(),
    };
    let again = if u.missed.is_some() {
        "Try again"
    } else {
        "Check now"
    };
    let check = if u.busy() {
        quiet_button(p, "update-busy", again)
    } else {
        button(p, "check-now", again, |s: &mut Studio| {
            update::check_now(s, true)
        })
    };
    // Whether this copy can put an update in place by itself; if it can't,
    // the switch says what happens instead.
    let by_itself = u.blocker.is_none() && !u.brew;
    let install_says = match (u.brew, &u.blocker) {
        (true, _) => "This copy came from Homebrew, which updates it",
        (_, Some(_)) => "This copy can only tell you about one",
        _ => "Between takes, while this window is closed",
    };
    let mut rows = vec![setting(
        p,
        "auto-check",
        "Look for updates",
        "At launch and once a day",
        toggle(p, s.cfg.updates.check),
        Some(|s: &mut Studio| {
            s.cfg.updates.check = !s.cfg.updates.check;
            s.changed();
        }),
    )];
    rows.push(if by_itself {
        setting(
            p,
            "auto-install",
            "Install them too",
            install_says,
            toggle(p, s.cfg.updates.install && s.cfg.updates.check),
            Some(|s: &mut Studio| {
                s.cfg.updates.install = !s.cfg.updates.install;
                if s.cfg.updates.install {
                    s.cfg.updates.check = true;
                }
                s.changed();
            }),
        )
    } else {
        setting(
            p,
            "auto-install-off",
            "Install them too",
            install_says,
            pill("install-off", "Not here", p.t.text_secondary),
            None,
        )
    });

    let links = vec![
        setting(
            p,
            "source",
            "Source code",
            "github.com/egesecgin/wrat-app",
            button(p, "open-source", "Open", |_: &mut Studio| {
                wrat_core::update::open_page(&Product::App.repo_url());
            }),
            None,
        ),
        setting(
            p,
            "licence",
            "Licence",
            "MIT",
            button(p, "open-licence", "Open", |_: &mut Studio| {
                wrat_core::update::open_page(&format!(
                    "{}/blob/main/LICENSE",
                    Product::App.repo_url()
                ));
            }),
            None,
        ),
        setting(
            p,
            "third-party",
            "Open-source licences",
            "The libraries Wrat is built on",
            button(p, "open-third-party", "Show", |_: &mut Studio| {
                match update::third_party_file() {
                    Some(file) => wrat_core::paste::open_file(&file),
                    // A build without the list in it: the release has it.
                    None => wrat_core::update::open_page(&Product::App.releases_page()),
                }
            }),
            None,
        ),
    ];

    let files = vec![setting(
        p,
        "settings-file",
        "Settings file",
        &Config::path().map(|p| tilde(&p)).unwrap_or_default(),
        button(p, "open-settings", "Open", |s: &mut Studio| {
            open_settings(&mut s.cfg)
        }),
        None,
    )];

    col()
        .key("about")
        .gap(20.0)
        .child(
            row()
                .key("about-top")
                .gap(16.0)
                .center_y()
                .child(
                    el().key("about-icon")
                        .size(60.0, 60.0)
                        .radius(15.0)
                        .center()
                        .fill(rune::oklch(0.16, 0.012, 285.0))
                        .border(p.hair, Color::WHITE.alpha(0.14))
                        .child(crate::capsule::mark(
                            crate::capsule::marks(&wrat_core::palette::of(&s.cfg), true),
                            32.0,
                        )),
                )
                .child(
                    col()
                        .key("about-words")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            text(format!("Wrat {}", update::VERSION))
                                .key("title")
                                .font(TextStyle::new(22.0, 680.0))
                                .color(p.t.text),
                        )
                        .child(
                            text(state)
                                .key("update-state")
                                .font(type_::BODY)
                                .color(if u.missed.is_some() {
                                    amber(p)
                                } else {
                                    p.t.text_secondary
                                })
                                .truncate(),
                        ),
                )
                .child(check),
        )
        .children(u.release.as_ref().map(|r| newer_card(s, p, r)))
        .children((!s.note.is_empty()).then(|| note(p, &s.note)))
        .child(section(p, "updates", "Updates", rows))
        .child(section(p, "links", "Wrat", links))
        .child(section(p, "files", "Files", files))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_notes_read_as_lines() {
        assert_eq!(
            news("### New\n- One thing\n\n### Fixed\n* Another"),
            ["One thing", "Another"]
        );
    }
}
