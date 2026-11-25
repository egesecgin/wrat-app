//! About: the version, updates, and where wrat comes from.

use super::controls::*;
use super::*;
use crate::update::{self, Stage};
use wrat_core::update::Product;

pub(super) fn about(s: &Studio, p: Ink) -> El {
    let u = &s.update;
    let newer = u.release.as_ref();

    // The control beside the state: what can be done next.
    let action = match &u.stage {
        Stage::Checking | Stage::Downloading(..) | Stage::Installing => {
            quiet_button(p, "update-busy", "Check now")
        }
        Stage::Available | Stage::Ready if u.installable() => primary_button(
            p,
            "install-update",
            "Install and relaunch",
            update::install_now,
        ),
        Stage::Available | Stage::Ready => button(
            p,
            "download-page",
            "Open download page",
            |s: &mut Studio| update::open_page(s),
        ),
        Stage::Failed(_) if newer.is_some() => button(
            p,
            "download-page",
            "Open download page",
            |s: &mut Studio| update::open_page(s),
        ),
        _ => button(p, "check-now", "Check now", |s: &mut Studio| {
            update::check_now(s, true)
        }),
    };
    // The version once: in the title, and not again in a line that says
    // only "Version …" before the first check.
    let state = match u.stage {
        Stage::Unchecked => "Not checked yet".to_string(),
        Stage::UpToDate => "Up to date".to_string(),
        _ => u.line(),
    };
    let mut rows = vec![setting(
        p,
        "update-state",
        &format!("Wrat {}", update::VERSION),
        &state,
        action,
        None,
    )];
    if let Some(why) = u.failure() {
        rows.push(hint_row(p, "update-failure", why));
    }
    if let Some(r) = newer.filter(|r| !r.notes.is_empty() && !matches!(u.stage, Stage::Failed(_))) {
        let notes: Vec<&str> = r
            .notes
            .lines()
            // A changelog heading ("### New") reads as its words.
            .map(|l| l.trim_start_matches('#').trim_start())
            .filter(|l| !l.trim().is_empty())
            .take(6)
            .collect();
        rows.push(hint_row(p, "release-notes", &notes.join("\n")));
    }
    rows.push(setting(
        p,
        "auto-check",
        "Check for updates automatically",
        "at launch and once a day",
        toggle(p, s.cfg.updates.check),
        Some(|s: &mut Studio| {
            s.cfg.updates.check = !s.cfg.updates.check;
            s.changed();
        }),
    ));
    rows.push(setting(
        p,
        "auto-install",
        "Install updates automatically",
        "between takes, while this window is closed",
        toggle(p, s.cfg.updates.install && s.cfg.updates.check),
        Some(|s: &mut Studio| {
            s.cfg.updates.install = !s.cfg.updates.install;
            if s.cfg.updates.install {
                s.cfg.updates.check = true;
            }
            s.changed();
        }),
    ));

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
            "the libraries wrat is built on",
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

    col()
        .key("about")
        .gap(16.0)
        .child(
            row()
                .key("about-top")
                .gap(12.0)
                .center_y()
                .child(crate::capsule::mark(p.marks, 24.0))
                .child(heading(p, "About", "")),
        )
        .child(section(p, "updates", "Updates", rows))
        .child(section(p, "links", "Wrat", links))
}
