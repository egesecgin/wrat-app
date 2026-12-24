//! Made-up state for previews and pictures: the pages are the real ones.

use super::*;
use crate::session::demo_meeting;

/// The state a preview asked for, by the spec's tab: `meetings`, `meeting`
/// (one being recorded), `notes`, or `empty` and a page's name for the page
/// with nothing on it yet.
pub fn dress(s: &mut Studio, tab: &str) {
    s.tab = match tab {
        "meetings" | "meeting" => Tab::Meetings,
        "notes" => Tab::Notes,
        _ => return,
    };
    s.cfg.hotkey_note = Some("ctrl+alt+n".into());
    s.cfg.hotkey_meeting = Some("ctrl+alt+m".into());
    let past = |title: &str, when: &str, says: &str, summary| meetings_page::Past {
        path: format!("/tmp/{title}.md").into(),
        title: title.into(),
        when: when.into(),
        says: says.into(),
        summary,
    };
    s.held.known = true;
    s.held.past = vec![
        past(
            "Weekly planning",
            "Today 09:30, 32 min",
            "Move the launch by a week. The trial ends on the 14th.",
            true,
        ),
        past(
            "Design review",
            "Yesterday 15:00, 51 min",
            "The second layout wins. Icons need one more round.",
            true,
        ),
        past(
            "Meeting",
            "Tue 1 Dec 11:15, 12 min",
            "Hello, is this the printer? I am calling about the 500 copies.",
            false,
        ),
        past(
            "Interview notes",
            "Mon 30 Nov 14:00, 44 min",
            "Wants to search old recordings by topic.",
            true,
        ),
    ];
    s.today = [
        ("14:32", "Ask about the storage lease before Friday."),
        ("11:05", "The bridge in the second verse should be shorter."),
        ("09:48", "Buy lamp oil."),
    ]
    .map(|(at, words)| (at.to_string(), words.to_string()))
    .to_vec();
}

/// The last touches on a made-up window: a setup step in the state asked
/// for (`denied`, `allowed`, `heard`, `pressed`, `said`), the display in
/// place of the capsule (`stage`), a meeting in the state asked for (see
/// `demo_meeting`), a transcribed file (`file`), a take cut short by quitting
/// (`unfinished`) or not pasted (`away`), or nothing at all
/// (`empty`). And the pictures a real window draws when it needs them.
pub fn finish(s: &mut Studio, tab: &str, state: &str) {
    if s.setup.is_some() {
        s.access = match state {
            "" | "ask" => (State::NotAsked, false),
            "denied" => (State::Denied, false),
            _ => (State::Allowed, true),
        };
        s.heard = state == "heard";
        s.practised = state == "pressed";
        s.pressed = s.practised.then(std::time::Instant::now);
        if state != "said" {
            s.status.last = None;
            s.status.raw = None;
        }
    } else {
        s.access = (State::Allowed, state != "denied");
        if state == "stage" {
            s.cfg.desk.mode = "stage".into();
        }
    }
    let flags: Vec<&str> = match (tab, state) {
        ("meeting", "") => vec!["meeting"],
        ("meetings" | "meeting", _) => state.split('+').collect(),
        _ => Vec::new(),
    };
    demo_meeting(&mut s.status.meetings, &flags);
    if state == "unfinished" {
        s.status.takes = vec![crate::session::Unfinished {
            path: "/tmp/wrat-unfinished-1.wav".into(),
            started: search::day_start(search::now(), 0) + 32_520,
            seconds: Some(72.0),
        }];
    }
    if state == "away" {
        s.status.warning = Some(crate::session::AWAY.into());
    }
    if state == "empty" {
        s.held.past.clear();
        s.today.clear();
        s.index = Index::new();
        s.research();
        (s.status.last, s.status.raw) = (None, None);
    }
    s.draw_thumbs();
    s.still_sample();
}
