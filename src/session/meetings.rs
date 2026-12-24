//! The session's meetings: the one being recorded, those being written up,
//! and the audio of any that never were. A meeting records apart from takes,
//! with inputs of its own, so a take in the middle of one works as always.

use super::{Session, take};
use crate::viz::Canvas;
use rune::{LiveText, Pixels};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use wrat_core::config::Config;
use wrat_core::live::LiveLine;
use wrat_core::meeting::{self, Meeting, MeetingDone};
use wrat_core::palette::Palette;
use wrat_core::segments::Speaker;

/// What can be asked of meetings, see `Cmd::Meeting`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Start,
    Pause,
    Resume,
    /// Stop recording and write it up.
    Finish,
    /// Stop recording and delete the audio.
    Discard,
    /// Keep the overlay out of the way (`true`) until the next meeting, or
    /// bring it back.
    Hide(bool),
    /// The Meetings page is in front (`true`): what is being said and how
    /// loud are kept up for it.
    Watch(bool),
    /// Write up, or delete, the unfinished meeting that began then.
    FinishUnfinished(u64),
    DiscardUnfinished(u64),
}

/// Everything a window needs to draw meetings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meetings {
    pub recording: Option<Recording>,
    /// Meetings being written up, the oldest first.
    pub writing: Vec<WriteUp>,
    /// How the last one ended: the file, or why there is none.
    pub last: Option<Result<MeetingDone, String>>,
    /// Audio that was never written up, newest first.
    pub unfinished: Vec<Waiting>,
    /// The overlay is to stay away.
    pub hidden: bool,
    /// `last` is a few seconds old: the overlay says it.
    pub news: bool,
    /// What is being said, while the page is watched.
    pub lines: Lines,
    pub meters: Meters,
}

/// What has been said in a meeting so far, in order. Two are the same when
/// nothing was said in between.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    revision: u64,
    pub said: Arc<Vec<LiveLine>>,
}

impl PartialEq for Lines {
    fn eq(&self, other: &Lines) -> bool {
        self.revision == other.revision && self.said.len() == other.said.len()
    }
}

impl Meetings {
    /// The overlay has a meeting to show when no take is on it.
    pub fn shows(&self) -> bool {
        self.news || (!self.hidden && (self.recording.is_some() || !self.writing.is_empty()))
    }

    /// Points. How big the overlay is for it: just the clock and the bars, or
    /// with room for a sentence. None when there is nothing to show.
    pub fn size(&self) -> Option<(f32, f32)> {
        if !self.shows() {
            return None;
        }
        Some(match &self.recording {
            Some(r) if !self.news && r.problem.is_none() => (142.0, 34.0),
            None if !self.news => (176.0, 34.0),
            _ => (340.0, 50.0),
        })
    }
}

/// The meeting being recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub paused: bool,
    /// Recorded so far, pauses left out.
    pub seconds: u64,
    /// What is wrong with the recording right now, if anything.
    pub problem: Option<String>,
    /// `Meetings::lines` has something to come.
    pub listening: bool,
}

/// A meeting being written up.
#[derive(Clone, Debug, PartialEq)]
pub struct WriteUp {
    /// 0 to 100, of the transcript.
    pub percent: u8,
    /// The transcript is there and the summary is being made.
    pub summarising: bool,
}

/// A meeting whose audio is here and whose file is not.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    /// Seconds since 1970. Names it in `Ask`.
    pub started: u64,
    pub seconds: f64,
}

/// The parts that move many times a second, drawn by the session: put them
/// in a view once and they keep themselves up to date.
#[derive(Clone)]
pub struct Meters {
    /// "4:07", or "1:04:07".
    pub clock: LiveText,
    /// How loud you are, and everyone else: a bar `METER` points in size.
    pub levels: [Pixels; 2],
    /// The same over the last seconds, `SIDE` points in size, while the page
    /// is watched.
    pub sides: [Pixels; 2],
}

impl Default for Meters {
    fn default() -> Meters {
        Meters {
            clock: LiveText::new("0:00"),
            levels: [Pixels::new(), Pixels::new()],
            sides: [Pixels::new(), Pixels::new()],
        }
    }
}

/// Handles to the same pictures, whatever they show: never a difference
/// between two states.
impl PartialEq for Meters {
    fn eq(&self, _: &Meters) -> bool {
        true
    }
}

impl std::fmt::Debug for Meters {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Meters")
    }
}

/// Points. The size of a level bar.
pub const METER: (f32, f32) = (46.0, 4.0);
/// Points. The size of one side's levels over the last seconds, and how many
/// bars it has.
pub const SIDE: (f32, f32) = (560.0, 34.0);
const BARS: usize = 80;
/// How often another bar comes in.
const BAR: Duration = Duration::from_millis(125);
/// How often the level bars move, and how often a meeting nobody sees is
/// looked at.
const METER_FRAME: Duration = Duration::from_millis(66);
const UNSEEN: Duration = Duration::from_millis(500);
/// How the error of a meeting that could not be written up ends.
pub const KEPT: &str = "The audio is kept.";
/// How long the overlay says how a meeting ended.
const NEWS: Duration = Duration::from_secs(6);

/// Starts a meeting: the real inputs, or a stand-in under test.
pub(super) type OpenMeeting = fn(&Config) -> Result<Meeting, String>;

/// The session's own side of it.
#[derive(Default)]
pub(super) struct Board {
    pub meeting: Option<Meeting>,
    jobs: Vec<Job>,
    news_until: Option<Instant>,
    /// The bars as they are drawn: they fall slower than the sound.
    levels: [f32; 2],
    drawn: Option<Instant>,
    canvas: Canvas,
    pub watched: bool,
    /// The loudest of each side in each of the last moments, the newest at
    /// the back, and when that one began.
    loud: [VecDeque<f32>; 2],
    barred: Option<Instant>,
}

struct Job {
    percent: Arc<AtomicU8>,
    stage: Arc<AtomicU8>,
    rx: Receiver<Result<MeetingDone, String>>,
}

impl Board {
    /// How long the session may sleep with this going on.
    pub fn wait(&self, seen: bool) -> Option<Duration> {
        if self.meeting.is_some() {
            Some(if seen { METER_FRAME } else { UNSEEN })
        } else if !self.jobs.is_empty() || self.news_until.is_some() {
            Some(Duration::from_millis(200))
        } else {
            None
        }
    }
}

/// "4:07", or "1:04:07".
fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

impl Session {
    pub(super) fn meeting(&mut self, ask: Ask) {
        match ask {
            Ask::Start => {
                if self.board.meeting.is_some() {
                    return;
                }
                self.cfg.refresh();
                match (self.open_meeting)(&self.cfg) {
                    Ok(m) => {
                        self.board.meeting = Some(m);
                        self.board.news_until = None;
                        self.board.levels = [0.0; 2];
                        self.board.loud = Default::default();
                        let shown = &mut self.status.meetings;
                        shown.recording = Some(Recording {
                            paused: false,
                            seconds: 0,
                            problem: None,
                            listening: false,
                        });
                        shown.lines = Lines::default();
                        (shown.hidden, shown.news) = (false, false);
                        shown.meters.clock.set("0:00");
                        self.draw_levels((0.0, 0.0));
                    }
                    Err(e) => self.meeting_over(Err(e)),
                }
            }
            Ask::Pause | Ask::Resume => {
                let pause = ask == Ask::Pause;
                if let Some(m) = &mut self.board.meeting {
                    if pause { m.pause() } else { m.resume() }
                }
                if let Some(r) = &mut self.status.meetings.recording {
                    r.paused = pause;
                }
            }
            Ask::Finish => {
                let Some(m) = self.board.meeting.take() else {
                    return;
                };
                self.status.meetings.recording = None;
                let percent = m.percent.clone();
                self.write_up(percent, move |stage| m.finish(stage));
            }
            Ask::Discard => {
                if let Some(m) = self.board.meeting.take() {
                    m.discard();
                }
                self.status.meetings.recording = None;
            }
            Ask::Hide(on) => self.status.meetings.hidden = on,
            Ask::Watch(on) => {
                if self.board.watched == on {
                    return;
                }
                self.board.watched = on;
                if on && self.board.meeting.is_some() {
                    self.draw_sides();
                }
            }
            Ask::FinishUnfinished(started) => {
                let found = meeting::unfinished()
                    .into_iter()
                    .find(|u| u.started == started);
                if let Some(u) = found {
                    self.cfg.refresh();
                    let (percent, cfg) = (u.percent.clone(), self.cfg.clone());
                    self.write_up(percent, move |stage| u.finish(&cfg, stage));
                }
                self.look_for_unfinished();
            }
            Ask::DiscardUnfinished(started) => {
                for u in meeting::unfinished() {
                    if u.started == started {
                        u.discard();
                    }
                }
                self.look_for_unfinished();
            }
        }
        self.publish();
    }

    /// The hotkey: one press starts a meeting, the next finishes it.
    pub(super) fn toggle_meeting(&mut self) {
        self.meeting(if self.board.meeting.is_some() {
            Ask::Finish
        } else {
            Ask::Start
        });
    }

    /// Minutes of work for a long meeting: on a thread of its own.
    fn write_up(
        &mut self,
        percent: Arc<AtomicU8>,
        run: impl FnOnce(&AtomicU8) -> Result<MeetingDone, String> + Send + 'static,
    ) {
        let stage = Arc::new(AtomicU8::new(take::STAGE_TRANSCRIBING));
        let (tx, rx) = mpsc::channel();
        let at = stage.clone();
        std::thread::Builder::new()
            .name("wrat-meeting".into())
            .spawn(move || drop(tx.send(run(&at))))
            .expect("could not start writing up a meeting");
        self.board.jobs.push(Job { percent, stage, rx });
        self.status.meetings.writing.push(WriteUp {
            percent: 0,
            summarising: false,
        });
    }

    pub(super) fn look_for_unfinished(&mut self) {
        self.status.meetings.unfinished = meeting::unfinished()
            .iter()
            .map(|u| Waiting {
                started: u.started,
                seconds: u.seconds,
            })
            .collect();
    }

    fn meeting_over(&mut self, how: Result<MeetingDone, String>) {
        if how.is_err() {
            self.look_for_unfinished();
        }
        self.status.meetings.last = Some(how);
        self.status.meetings.news = true;
        self.board.news_until = Some(Instant::now() + NEWS);
    }

    pub(super) fn tick_meetings(&mut self) {
        let before = self.status.meetings.clone();
        if let (Some(m), Some(shown)) = (&self.board.meeting, &mut self.status.meetings.recording) {
            shown.seconds = m.elapsed().as_secs();
            shown.problem = m.problem();
            shown.listening = m.has_lines();
            let lines = &mut self.status.meetings.lines;
            if self.board.watched && m.lines_revision() != lines.revision {
                *lines = Lines {
                    revision: m.lines_revision(),
                    said: Arc::new(m.lines()),
                };
            }
            if before.recording.as_ref().map(|r| r.seconds) != Some(shown.seconds) {
                self.status.meetings.meters.clock.set(clock(shown.seconds));
            }
            let levels = m.levels();
            if self
                .board
                .drawn
                .is_none_or(|at| at.elapsed() >= METER_FRAME)
            {
                self.draw_levels(levels);
            }
        }
        let mut over = Vec::new();
        for (i, job) in self.board.jobs.iter().enumerate() {
            self.status.meetings.writing[i] = WriteUp {
                percent: job.percent.load(Ordering::Relaxed).min(100),
                summarising: job.stage.load(Ordering::Relaxed) == take::STAGE_POLISHING,
            };
            match job.rx.try_recv() {
                Ok(how) => over.push((i, how)),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    over.push((i, Err("writing it up stopped unexpectedly".into())))
                }
            }
        }
        for (i, how) in over.into_iter().rev() {
            self.board.jobs.remove(i);
            self.status.meetings.writing.remove(i);
            // Whatever went wrong, it can be written up again.
            self.meeting_over(how.map_err(|e| format!("{}. {KEPT}", e.trim_end_matches('.'))));
        }
        if self
            .board
            .news_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.board.news_until = None;
            self.status.meetings.news = false;
        }
        if self.status.meetings != before {
            self.publish();
        }
    }

    fn draw_levels(&mut self, now: (f32, f32)) {
        self.board.drawn = Some(Instant::now());
        for (level, now) in self.board.levels.iter_mut().zip([now.0, now.1]) {
            // Speech is quiet most of the time: the root lifts it.
            *level = now.clamp(0.0, 1.0).sqrt().max(*level * 0.82);
        }
        let pal = wrat_core::palette::of(&self.cfg);
        let bars = &self.status.meetings.meters.levels;
        draw_bars(&mut self.board.canvas, bars, self.board.levels, &pal);
        // A bar is as tall as its moment was loud.
        let next = self.board.barred.is_none_or(|at| at.elapsed() >= BAR);
        if next {
            self.board.barred = Some(Instant::now());
        }
        for (loud, now) in self.board.loud.iter_mut().zip([now.0, now.1]) {
            let now = now.clamp(0.0, 1.0).sqrt();
            match loud.back_mut() {
                Some(last) if !next => *last = last.max(now),
                _ => loud.push_back(now),
            }
            if loud.len() > BARS {
                loud.pop_front();
            }
        }
        if next && self.board.watched {
            self.draw_sides();
        }
    }

    fn draw_sides(&mut self) {
        let accent = wrat_core::palette::of(&self.cfg).accent(true);
        let sides = &self.status.meetings.meters.sides;
        let loud = self.board.loud.each_ref().map(|l| {
            let mut all = vec![0.0; BARS - l.len().min(BARS)];
            all.extend(l);
            all
        });
        draw_sides(&mut self.board.canvas, sides, &loud, accent);
    }
}

/// Each side's last seconds, the newest at the right: you in the palette's
/// colour, the others in white. The older the fainter.
fn draw_sides(c: &mut Canvas, sides: &[Pixels; 2], loud: &[Vec<f32>; 2], accent: [u8; 3]) {
    let (w, h) = (SIDE.0 * 2.0, SIDE.1 * 2.0);
    let step = w / BARS as f32;
    let inks = [accent.map(|v| v as f32 / 255.0), [0.92; 3]];
    for ((side, loud), ink) in sides.iter().zip(loud).zip(inks) {
        c.reset(w as usize, h as usize);
        for (i, level) in loud.iter().enumerate() {
            let tall = 6.0 + (h - 6.0) * level.clamp(0.0, 1.0);
            let x = i as f32 * step + (step - 6.0) / 2.0;
            let shown = 0.3 + 0.7 * i as f32 / BARS as f32;
            let (top, bottom) = ((h - tall) / 2.0, (h + tall) / 2.0);
            c.bar(x, top, x + 6.0, bottom, 3.0, shown, |_| ink);
        }
        side.set(w as u32, h as u32, c.to_rgba());
    }
}

/// The two bars: yours in the palette's first colour, the others' in one
/// farther along it.
fn draw_bars(c: &mut Canvas, bars: &[Pixels; 2], levels: [f32; 2], pal: &Palette) {
    let (w, h) = (METER.0 * 2.0, METER.1 * 2.0);
    for (i, (bar, level)) in bars.iter().zip(levels).enumerate() {
        let ink = pal.rgb([0.85, 0.35][i]).map(|v| v as f32 / 255.0);
        c.reset(w as usize, h as usize);
        c.bar(0.0, 0.0, w, h, h / 2.0, 0.16, |_| [1.0; 3]);
        if level > 0.02 {
            c.bar(0.0, 0.0, (w * level).max(h), h, h / 2.0, 1.0, |_| ink);
        }
        bar.set(w as u32, h as u32, c.to_rgba());
    }
}

/// How loud a made-up voice was over the last seconds, 0 to 1.
fn demo_loudness(i: usize, voice: f32) -> f32 {
    let t = i as f32 * 0.31 + voice * 7.0;
    let phrase = ((t * 0.42 + voice * 2.2).sin() * 1.6).clamp(0.0, 1.0);
    let syllable = 0.55 + 0.45 * (t * 2.7).sin() * (t * 1.3 + 1.0).cos();
    (phrase * syllable).clamp(0.0, 1.0)
}

fn demo_lines() -> Vec<LiveLine> {
    use Speaker::{Others, You};
    let said = [
        (You, 1391.0, "Good. Then the printer is the last thing."),
        (
            Others,
            1397.0,
            "They can do matte paper, and it is ready in nine days.",
        ),
        (
            Others,
            1412.0,
            "So we ship the small one first and see who asks for the rest.",
        ),
        (You, 1431.0, "Yes. I will write that up today."),
        (Others, 1442.0, "And the trial ends on"),
    ];
    let last = said.len() - 1;
    said.iter()
        .enumerate()
        .map(|(i, (speaker, at, text))| LiveLine {
            speaker: *speaker,
            text: text.to_string(),
            at: *at,
            settled: i != last,
        })
        .collect()
}

/// A made-up meeting for previews, by flag: `meeting`, `paused`, `problem`,
/// `writing`, `summary`, `saved` or `lost`.
pub fn demo_meeting(m: &mut Meetings, flags: &[&str]) {
    let has = |flag: &str| flags.contains(&flag);
    if has("meeting") || has("paused") || has("problem") {
        m.recording = Some(Recording {
            paused: has("paused"),
            seconds: 1447,
            problem: has("problem").then(|| "The microphone went quiet.".into()),
            listening: true,
        });
        m.meters.clock.set(clock(1447));
        let pal = wrat_core::palette::resolve("magma", &[]);
        let levels = if has("paused") {
            [0.0; 2]
        } else {
            [0.72, 0.38]
        };
        draw_bars(&mut Canvas::default(), &m.meters.levels, levels, &pal);
        let loud = [0.2, 1.4].map(|voice| (0..BARS).map(|i| demo_loudness(i, voice)).collect());
        draw_sides(
            &mut Canvas::default(),
            &m.meters.sides,
            &loud,
            pal.accent(true),
        );
        m.lines = Lines {
            revision: 1,
            said: Arc::new(demo_lines()),
        };
    }
    if has("writing") || has("summary") {
        m.writing.push(WriteUp {
            percent: 45,
            summarising: has("summary"),
        });
    }
    m.news = has("saved") || has("lost");
    if m.news {
        m.last = Some(if has("saved") {
            Ok(MeetingDone {
                path: "/tmp/2026-12-03 10.30 Release planning.md".into(),
                words: 2140,
                title: "Release planning".into(),
                warning: None,
            })
        } else {
            Err("Groq request failed: dns error. The audio is kept.".into())
        });
    }
}
