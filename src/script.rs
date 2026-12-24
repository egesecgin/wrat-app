//! `WRAT_SCRIPT="2:dictate,9:dictate,12:note"`: a run that presses its own
//! shortcuts, see `session::script`. They arrive by the road the registered
//! keys take.
//!
//! Besides `dictate`, `system`, `note`, `paste-last`, `meeting` and the names
//! of the during-a-take keys, a step may be something the main window asks
//! for: `pause`, `resume`, `discard`, `finish-unfinished`,
//! `discard-unfinished`, `finish-take`, `drop-take`, `paste`, `retry`, `srt=/a/file` (or another format)
//! to transcribe a file with times, and `quit`.

use crate::session::{Ask, Cmd};
use crate::studio::{self, Studio};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use wrat_core::hotkeys::{self, Fired};
use wrat_core::meeting;
use wrat_core::segments::Format;

pub fn play(plan: String, tx: Sender<Cmd>, main: rune::AppHandle<Studio>) {
    std::thread::spawn(move || {
        let started = Instant::now();
        for step in plan.split(',') {
            let Some((at, what)) = step.split_once(':') else {
                continue;
            };
            let at = Duration::from_secs_f32(at.trim().parse().unwrap_or(0.0));
            std::thread::sleep(at.saturating_sub(started.elapsed()));
            eprintln!("script: {:.1} {what}", started.elapsed().as_secs_f32());
            if what == "quit" {
                return main.quit();
            }
            match (shortcut(what), asked(what)) {
                (Some(fired), _) => drop(studio::route(fired, &tx, Some(&main))),
                (None, Some(cmd)) => drop(tx.send(cmd)),
                (None, None) => eprintln!("script: no such step"),
            }
        }
    });
}

fn shortcut(what: &str) -> Option<Fired> {
    Some(match what {
        "dictate" => Fired::Press(None),
        "system" => Fired::Press(Some("desktop")),
        "note" => Fired::Press(Some(hotkeys::NOTE)),
        "paste-last" => Fired::Press(Some(hotkeys::PASTE_LAST)),
        "meeting" => Fired::Press(Some(hotkeys::MEETING)),
        _ => Fired::Take(hotkeys::TAKE_KEYS.iter().find(|(_, id, _)| *id == what)?.0),
    })
}

fn asked(what: &str) -> Option<Cmd> {
    let newest = || Some(meeting::unfinished().first()?.started);
    Some(match what {
        "pause" => Cmd::Meeting(Ask::Pause),
        "resume" => Cmd::Meeting(Ask::Resume),
        "discard" => Cmd::Meeting(Ask::Discard),
        "finish-unfinished" => Cmd::Meeting(Ask::FinishUnfinished(newest()?)),
        "discard-unfinished" => Cmd::Meeting(Ask::DiscardUnfinished(newest()?)),
        "paste" => Cmd::PasteLast,
        "retry" => Cmd::Retry,
        "finish-take" => Cmd::FinishTake(crate::session::unfinished_takes().first()?.path.clone()),
        "drop-take" => Cmd::DropTake(crate::session::unfinished_takes().first()?.path.clone()),
        _ => {
            let (ext, path) = what.split_once('=')?;
            Cmd::FilesTimed(vec![path.into()], Format::from_ext(ext)?)
        }
    })
}
