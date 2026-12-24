//! The one thread that records. It owns the microphone, the visualizer state
//! and the take in flight, hears about hotkeys and clicks as messages, and
//! tells the windows what to show. Nothing else touches audio, so there is
//! nothing to lock and nothing a slow window can stall.
//!
//! # For the main window
//!
//! Send these; what comes of them is in `Status`, published on every change.
//!
//! | `Cmd` | |
//! |---|---|
//! | `Meeting(Ask::Start)`, `Pause`, `Resume` | `status.meetings.recording` |
//! | `Meeting(Ask::Finish)` | moves it from `recording` to `writing`, then `last` |
//! | `Meeting(Ask::Discard)` | stops and deletes the audio: ask first |
//! | `Meeting(Ask::Hide(on))` | `meetings.hidden`: the overlay stays away |
//! | `Meeting(Ask::Watch(on))` | the Meetings page is in front: `meetings.lines` and `meters.sides` are kept up |
//! | `Meeting(Ask::FinishUnfinished(started))`, `DiscardUnfinished` | one of `meetings.unfinished` |
//! | `FilesTimed(paths, format)` | as `Files`, and writes a file beside each: `status.saved` |
//! | `SaveFile(Save)` | a transcribed file's words as text or with their times: `status.saved` |
//! | `Retry` | `status.retry` names what failed last; it is transcribed again and not pasted |
//! | `FinishTake(path)`, `DropTake(path)` | one of `status.takes`: transcribed and not pasted, or deleted |
//! | `PasteLast` | the newest entry of the history, into the app in front |
//!
//! * `meetings.recording`: `paused`, `seconds`, `problem` (a sentence, or none).
//! * `meetings.meters`: `clock` (a `LiveText`) and `levels`, two `Pixels` of
//!   `METER` points, you and the others; `sides` are the same over the last
//!   seconds, `SIDE` points each. They move by themselves: no status comes
//!   for them.
//! * `meetings.lines`: what has been said so far, while the page is watched.
//! * `meetings.writing`: `percent` and `summarising` for each one being
//!   written up. Another meeting can be recorded meanwhile.
//! * `meetings.last`: `Ok(MeetingDone)` with the file, or `Err` with a
//!   sentence; the audio is then in `meetings.unfinished`.
//! * `status.file_percent`: how much of the file is transcribed, where that
//!   is known. An engine on this Mac gets a file in pieces and with its times
//!   (`status.timed` names it), so it can be saved as subtitles without
//!   another pass; an online one gets it whole.
//! * `status.scratched`: the take took itself back. Its words are in the
//!   history and nothing was pasted.
//! * `status.note`: the take goes to the notes; `status.noted` is the file's
//!   name once it is there.
//!
//! A press while the last take is being transcribed starts the next one. The
//! phase is then `Recording` again, and the last take's words wait: they are
//! pasted once this one stops, in the order the takes were spoken.
//!
//! A take during a meeting works: each has inputs of its own. What is
//! dictated is then also in the meeting, as "You".

mod hand;
mod kept;
mod lent;
mod meetings;

use crate::spoken;
use crate::viz::{self, Signal};
use rune::{LiveText, Pixels};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use wrat_core::audio::{self, Capture, SystemState};
use wrat_core::config::Config;
use wrat_core::hotkeys::{self, Fired, TakeKey};
use wrat_core::live::{Live, LiveText as Heard};
use wrat_core::meeting::Meeting;
use wrat_core::segments::{self, Format, Segment};
use wrat_core::take::{self, FileJob, TakeDone, TakeJob, Timed};
use wrat_core::{clipboard, history, notes, paste, polish};

pub use hand::AWAY;
pub use kept::{Unfinished, list as unfinished_takes};
use lent::{Board, Lent, Pending};
pub use meetings::{Ask, KEPT, METER, Meetings, Recording, SIDE, Waiting, WriteUp, demo_meeting};

/// Our own bundle id: dictating into wrat's own window isn't a thing.
pub const BUNDLE_ID: &str = "dev.wrat.desk";

#[derive(Debug)]
pub enum Cmd {
    /// A global hotkey did something.
    Fired(Fired),
    /// Start or finish from a click or the menu. `Some(src)` pins the source.
    Toggle(Option<&'static str>),
    /// Throw the take away.
    Cancel,
    /// Settings were changed in a window: read them again.
    ConfigChanged,
    /// The main window is showing and wants a living preview.
    Preview(bool),
    /// The main window's preview graph is this many points wide.
    PreviewWidth(f32),
    /// What a take shows is the display, with a graph this many points
    /// across; or it is the capsule.
    Display(Option<(f32, f32)>),
    /// The capsule was dragged to this size (points), or is a preset's.
    CapsuleSize(Option<(f32, f32)>),
    /// The capsule's graph has this part of it now.
    CapsuleGraph(Span),
    /// A shortcut is being recorded in the window: hotkeys mean nothing until
    /// it is done.
    Hold(bool),
    /// Step to the next view, or the next colours (the overlay's menu).
    NextView,
    NextColors,
    /// Transcribe these files (dropped, picked, opened with the app), one
    /// after the other. Never pasted: they land in the last take, the
    /// history and the clipboard.
    Files(Vec<PathBuf>),
    /// The same, with what was said and when written beside each file.
    FilesTimed(Vec<PathBuf>, Format),
    /// Write a transcribed file's words to a file of their own.
    SaveFile(Save),
    /// Stop the file being transcribed and forget the ones waiting.
    CancelFiles,
    /// Unlock (`true`) or lock (`false`) dragging and resizing on the floating overlay.
    SetAdjusting(bool),
    /// Something about meetings.
    Meeting(Ask),
    /// Paste the newest text of the history again.
    PasteLast,
    /// Transcribe one of `Status::takes`, or delete it.
    FinishTake(PathBuf),
    DropTake(PathBuf),
    /// Transcribe what failed last once more, see `Status::retry`.
    Retry,
    Quit,
}

/// What to save of a file that has been transcribed.
#[derive(Clone, Debug)]
pub struct Save {
    /// The audio or video.
    pub path: PathBuf,
    /// Its words as they show, for `Format::Text`.
    pub text: String,
    pub format: Format,
    /// Beside the file when not said.
    pub to: Option<PathBuf>,
}

/// How far the file being transcribed has got.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FileStage {
    Converting,
    Transcribing,
    Rewriting,
}

/// The file being transcribed: its name, how far it has got, and where it is
/// in the queue.
#[derive(Clone, Debug, PartialEq)]
pub struct FileStatus {
    pub name: String,
    pub stage: FileStage,
    pub index: usize,
    pub total: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Recording,
    Transcribing { polishing: bool },
    Done { pasted: bool },
    Failed(String),
}

/// Everything a window needs to draw the current state.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub phase: Phase,
    /// "mic", "system" or "mic+sys".
    pub source: &'static str,
    pub device: String,
    /// Something worth saying that isn't an error (waiting for a permission).
    pub notice: Option<String>,
    /// The latest transcript, and what was said before clean-up changed it.
    pub last: Option<String>,
    pub raw: Option<String>,
    /// A problem that didn't cost the transcript (could not paste, ...).
    pub warning: Option<String>,
    pub seconds: f32,
    /// The file being transcribed, if one is.
    pub file: Option<FileStatus>,
    /// Why the last file dropped or picked was not transcribed, in one line.
    pub file_problem: Option<String>,
    /// The last take is this file's transcript.
    pub last_file: Option<String>,
    /// What the take in flight will be written as (a style's name), while
    /// a rewrite is on.
    pub style: Option<String>,
    /// Where the take in flight goes, see `wrat_core::take::destination`.
    pub destination: String,
    /// The take was locked on hands-free: it goes on until the next press.
    pub locked: bool,
    /// The clean key was pressed during the take (clean mode "On a key"):
    /// it will be cleaned up.
    pub marked: bool,
    /// The app the words went back to, by name, once they are pasted.
    pub into: Option<String>,
    /// The take is a note: it goes to the notes file and is not pasted.
    pub note: bool,
    /// The name of the file the note was added to, once it is.
    pub noted: Option<String>,
    /// 0 to 100: how much of the file is transcribed, where that is known.
    pub file_percent: Option<u8>,
    /// The file whose times are known: saving it as subtitles takes no
    /// second pass.
    pub timed: Option<PathBuf>,
    /// The take took itself back ("scratch that"): kept, and not pasted.
    pub scratched: bool,
    /// The subtitles or transcript written for the last file.
    pub saved: Option<PathBuf>,
    /// What could be transcribed again after it failed: a file's name, or
    /// "the last take".
    pub retry: Option<String>,
    /// Takes that were cut short by the end of the app, newest first.
    pub takes: Vec<Unfinished>,
    pub meetings: Meetings,
}

impl Default for Status {
    fn default() -> Self {
        Status {
            phase: Phase::Idle,
            source: "mic",
            device: String::new(),
            notice: None,
            last: None,
            raw: None,
            warning: None,
            seconds: 0.0,
            file: None,
            file_problem: None,
            last_file: None,
            style: None,
            destination: String::new(),
            locked: false,
            marked: false,
            into: None,
            note: false,
            noted: None,
            file_percent: None,
            timed: None,
            scratched: false,
            saved: None,
            retry: None,
            takes: Vec::new(),
            meetings: Meetings::default(),
        }
    }
}

/// Where the session draws and whom it tells.
pub struct Outputs {
    pub publish: Box<dyn Fn(Status) + Send>,
    /// The words of the take being recorded, as they are made out. Apart
    /// from the status: they change several times a second, and only the
    /// overlay shows them.
    pub heard: Box<dyn Fn(Heard) + Send>,
    pub history_changed: Box<dyn Fn() + Send>,
    /// The session changed the look itself (surprise, the overlay's menu).
    pub look_changed: Box<dyn Fn(&Config) + Send>,
    /// Floating overlay drag/resize lock changed (from onboarding, Look, or context menu).
    pub adjusting_changed: Box<dyn Fn(bool) + Send>,
    /// The capsule's graph, the main window's preview, the display's graph.
    pub capsule: Pixels,
    pub preview: Pixels,
    pub display: Pixels,
    pub clock: LiveText,
}

/// Points. The capsule's outer size for each setting.
pub fn capsule_size(size: &str) -> (f32, f32) {
    match size {
        "small" => (196.0, 34.0),
        "large" => (348.0, 52.0),
        _ => (256.0, 42.0),
    }
}

/// Points. The part of a preset capsule the graph gets.
pub fn capsule_graph(size: &str) -> (f32, f32) {
    graph_of(capsule_size(size))
}

/// Points. The part of a capsule this big the graph gets: all of its width,
/// with a little air above and below.
pub fn graph_of((w, h): (f32, f32)) -> (f32, f32) {
    (w, h - 12.0)
}

/// Points. The part of the capsule its graph has, from the left edge, and
/// how far it takes to come out of nothing at both ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: f32,
    pub to: f32,
    pub fade: f32,
}

impl Span {
    /// `dt` seconds on from here on the way to `end`: most of it in a fifth
    /// of a second.
    pub fn toward(self, end: Span, dt: f32) -> Span {
        let part = 1.0 - (-dt.max(0.0) / 0.085).exp();
        let mix = |a: f32, b: f32| {
            if (a - b).abs() < 0.25 {
                b
            } else {
                a + (b - a) * part
            }
        };
        Span {
            from: mix(self.from, end.from),
            to: mix(self.to, end.to),
            fade: mix(self.fade, end.fade),
        }
    }

    /// A picture `w` by `h` pixels, `scale` of them a point, with the graph
    /// in its place on it. `draw` makes the graph for a width in pixels.
    pub fn place(
        self,
        (w, h): (usize, usize),
        scale: f32,
        draw: impl FnOnce(usize) -> Vec<u8>,
    ) -> Vec<u8> {
        let px = |points: f32| ((points * scale).round().max(0.0) as usize).min(w);
        let (from, to) = (px(self.from), px(self.to));
        let mut out = vec![0; w * h * 4];
        if to < from + 4 {
            return out;
        }
        let wide = to - from;
        let mut graph = draw(wide);
        let fade = (self.fade * scale).clamp(1.0, wide as f32 / 2.0);
        for y in 0..h {
            let line = &mut graph[y * wide * 4..(y + 1) * wide * 4];
            for (x, p) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let t = ((x.min(wide - 1 - x) as f32 + 0.5) / fade).min(1.0);
                p[3] = (p[3] as f32 * t * t * (3.0 - 2.0 * t)) as u8;
            }
            out[(y * w + from) * 4..(y * w + to) * 4].copy_from_slice(line);
        }
        out
    }
}

/// Points. The display's outer size: what was asked for, within reason. The
/// graph fills it to the edges.
pub fn display_size(asked: (f32, f32)) -> (f32, f32) {
    (asked.0.clamp(220.0, 640.0), asked.1.clamp(160.0, 480.0))
}

/// The display's graph as an image: its width and height in pixels, and how
/// many of them make a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub scale: f32,
}

/// Pixels. The most a display frame has: past that the GPU scales it up.
const DISPLAY_PIXELS: f32 = 640_000.0;

/// The image for a display this many points across.
pub fn display_frame((w, h): (f32, f32)) -> Frame {
    let (w, h) = (w.max(40.0), h.max(40.0));
    let scale = SCALE.min((DISPLAY_PIXELS / (w * h)).sqrt());
    Frame {
        w: (w * scale) as usize,
        h: (h * scale) as usize,
        scale,
    }
}

/// Points. The main window's preview graph at its widest; it narrows with
/// the window.
pub const PREVIEW: (f32, f32) = (520.0, 150.0);
/// The preview on its own (no take) is decoration: 20 frames a second. A
/// take draws at 60 on the capsule, and at 30 on the display, which has
/// twenty times the pixels.
const PREVIEW_FRAME: Duration = Duration::from_millis(50);
const CAPSULE_FRAME: Duration = Duration::from_millis(16);
const DISPLAY_FRAME: Duration = Duration::from_micros(33_400);
/// Seconds. After the stand-in voice falls silent, the longest the preview
/// keeps drawing for a view to come to rest before it stops.
const PREVIEW_SETTLE: f32 = 3.0;
/// How long the display may be on screen after a change to it (the peek).
const DISPLAY_PEEK: Duration = Duration::from_millis(2000);
/// Images are drawn at twice their point size, crisp on any display.
const SCALE: f32 = 2.0;

/// Start the session thread. The channel is made by the caller, because the
/// windows that send on it have to exist before the session can talk to them.
pub fn spawn(rx: Receiver<Cmd>, out: Outputs) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("wrat-session".into())
        .spawn(move || Session::new(out).run(rx))
        .expect("could not start the session thread")
}

/// Opens the recording: the real devices, or a stand-in under test.
type Open = fn(&Config, &std::path::Path, &str) -> Result<Capture, String>;

fn open_devices(cfg: &Config, path: &std::path::Path, source: &str) -> Result<Capture, String> {
    Capture::start_with(
        cfg.device.as_deref(),
        path,
        audio::Source::from_name(source),
        cfg.desktop_device.as_deref(),
    )
}

/// Copies the selection in the app in front: the selection and the
/// clipboard's text as it was. None leaves it to the take (no in-process
/// copy here). A stand-in under test.
type Grab = fn() -> Result<Option<(String, Option<String>)>, String>;

fn grab_selection() -> Result<Option<(String, Option<String>)>, String> {
    #[cfg(target_os = "macos")]
    {
        paste::grab_selection().map(Some)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(None)
    }
}

/// What Edit selection says when nothing can rewrite.
pub const EDIT_NEEDS_REWRITE: &str =
    "Edit selection needs an AI rewrite: choose one under Post-processing";

/// Comes before the path of a recording in the reason a take failed.
const SAFE: &str = "Your recording is safe: ";

/// What it says while the last take is still on its way.
pub const EDIT_WAITS: &str =
    "The last take is still being transcribed. Edit the selection once it is pasted";

/// The longest between the two halves of a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// How long the edited text stays on the clipboard for the paste to land
/// before what was there comes back.
const GIVE_BACK_AFTER: Duration = Duration::from_millis(700);

/// Transcribes one file: the engine, or a stand-in under test.
type RunFile = fn(FileJob, &AtomicU8, &AtomicBool) -> Result<TakeDone, String>;

fn run_file(job: FileJob, stage: &AtomicU8, cancel: &AtomicBool) -> Result<TakeDone, String> {
    job.run(stage, cancel)
}

/// Follows the words of the take being recorded: called once a frame, it says
/// what has been made out so far when that has changed.
type Ear = Box<dyn FnMut() -> Option<Heard>>;

/// Starts listening along to a take. None: no words until the take is over.
/// A stand-in under test.
type Listen = fn(&Config, &Capture) -> Option<Ear>;

fn listen(cfg: &Config, capture: &Capture) -> Option<Ear> {
    let live = Live::start(cfg, capture)?;
    let mut seen = 0;
    Some(Box::new(move || {
        let now = live.revision();
        (std::mem::replace(&mut seen, now) != now).then(|| live.text())
    }))
}

/// Runs a take's job: the engine, or a stand-in under test.
type RunTake = fn(TakeJob, &AtomicU8) -> Result<TakeDone, String>;

fn run_take(job: TakeJob, stage: &AtomicU8) -> Result<TakeDone, String> {
    job.run(stage)
}

/// `WRAT_STAND_IN="what was said"`: a scripted run of the whole app with no
/// device, engine or clipboard of the system's. A take records a made-up
/// voice, its words are these, and what would go on the clipboard is added
/// to `$HOME/stand-in-clipboard.txt`. The rewrite is whatever the settings
/// say (point it at a stand-in server).
pub fn stand_in_words() -> Option<String> {
    std::env::var("WRAT_STAND_IN").ok()
}

/// `WRAT_SCRIPT="2:dictate,9:dictate,12:note"`: a run that presses its own
/// shortcuts, at these seconds after the launch, and never a key in another
/// app: what would be pasted or pressed is said on stderr instead. With the
/// inputs from `WRAT_MIC_CMD` and `WRAT_SYSTEM_CMD` and the clipboard in
/// `WRAT_CLIPBOARD_FILE`, the rest of the app is the real one.
pub fn script() -> Option<String> {
    std::env::var("WRAT_SCRIPT").ok()
}

/// A scripted run of either kind: it says what it does on stderr.
pub fn scripted() -> bool {
    stand_in_words().is_some() || script().is_some()
}

/// Two seconds of something like speech: a tone in syllables.
fn stand_in_voice() -> Vec<f32> {
    (0..32_000)
        .map(|i| {
            let t = i as f32 / 16_000.0;
            let syllable = ((t * 4.3 * std::f32::consts::TAU).sin() * 0.5 + 0.5).powi(2);
            (t * 180.0 * std::f32::consts::TAU).sin() * 0.35 * syllable
        })
        .collect()
}

/// A file waiting to be transcribed, and what is to come of it.
#[derive(Clone)]
struct FileAsk {
    path: PathBuf,
    /// Written beside it, or to `to`.
    format: Option<Format>,
    to: Option<PathBuf>,
    /// Its words are here already: only the times are wanted.
    again: bool,
}

/// The file in flight.
struct FileWork {
    ask: FileAsk,
    /// Where its times go for the time being.
    times: Option<PathBuf>,
    percent: Arc<AtomicU8>,
    name: String,
    rx: Receiver<Result<TakeDone, String>>,
    stage: Arc<AtomicU8>,
    cancel: Arc<AtomicBool>,
}

/// A place for a file's times until they are read back.
fn times_file() -> PathBuf {
    std::env::temp_dir().join(format!("wrat-times-{}-{}.srt", std::process::id(), seed()))
}

/// The rewrite a plain transcription gets and one with times does not.
fn write_up(done: &mut TakeDone, setup: &polish::Setup, stage: &AtomicU8, cancel: &AtomicBool) {
    if setup.backend.is_empty() || done.text.trim().is_empty() || cancel.load(Ordering::Relaxed) {
        return;
    }
    stage.store(take::STAGE_POLISHING, Ordering::Relaxed);
    let (text, warning) = polish::run(&done.text, setup);
    if text != done.text {
        done.raw = Some(std::mem::replace(&mut done.text, text));
    }
    done.warning = warning;
}

/// What SubRip says was said when.
fn segments_of(srt: &str) -> Vec<Segment> {
    let seconds = |stamp: &str| {
        stamp
            .trim()
            .replace(',', ".")
            .split(':')
            .try_fold(0.0, |all, part| {
                Some(all * 60.0 + part.parse::<f64>().ok()?)
            })
    };
    srt.split("\n\n")
        .filter_map(|cue| {
            let mut lines = cue.trim().lines().skip(1);
            let (start, end) = lines.next()?.split_once(" --> ")?;
            Some(Segment {
                start: seconds(start)?,
                end: seconds(end)?,
                text: lines.collect::<Vec<_>>().join(" "),
                speaker: None,
            })
        })
        .collect()
}

/// A take that has been recorded, on its way to its words and then to its turn
/// to be pasted. What a take needs is kept with it: another may be recorded
/// meanwhile.
struct Sent {
    /// Until it begins. One at a time, so two do not share the engine.
    job: Option<TakeJob>,
    rx: Option<Receiver<Result<TakeDone, String>>>,
    /// How far the job has got (transcribing or polishing), set by the job.
    progress: Arc<AtomicU8>,
    words: Option<Result<TakeDone, String>>,
    wav: PathBuf,
    kept: Option<PathBuf>,
    front: Option<String>,
    front_name: Option<Receiver<String>>,
    command: bool,
    note: bool,
    give_back: Option<Lent>,
    /// The status while it was recorded: where it goes, its style and so on.
    status: Status,
}

impl Sent {
    fn phase(&self) -> Phase {
        Phase::Transcribing {
            polishing: self.progress.load(Ordering::Relaxed) == take::STAGE_POLISHING,
        }
    }
}

struct Session {
    out: Outputs,
    cfg: Config,
    status: Status,
    capture: Option<Capture>,
    open: Open,
    /// Where the take in flight is being recorded.
    wav: Option<std::path::PathBuf>,
    signals: [Signal; 2],
    /// Mic and system audio added up, for the one graph of both.
    mix: std::collections::VecDeque<f32>,
    live: usize,
    /// The app the take should go back to, noted when it starts.
    front: Option<String>,
    command: bool,
    /// The take is added to the notes instead of being pasted.
    note: bool,
    kept: Option<std::path::PathBuf>,
    /// Takes that are recorded and not pasted yet, in the order they were
    /// spoken.
    sent: VecDeque<Sent>,
    /// When the last one was pasted, and when the last one stopped.
    pasted_at: Option<Instant>,
    stopped_at: Option<Instant>,
    /// When the capsule should stop showing "copied" or an error.
    settle_at: Option<Instant>,
    take_started: Instant,
    last_checkpoint: Instant,
    last_clock: u32,
    /// The preview's stand-in voice, and how long it has been talking.
    preview: bool,
    /// The stand-in voice talks until `demo_t` reaches this, then the
    /// preview settles and stops drawing (`preview_still`) until something
    /// changes: the window comes back, the look changes, a take ends.
    demo_quiet_t: f32,
    preview_still: bool,
    /// The last preview frame, in brief, to see when nothing moves any more,
    /// and how many have been sent.
    preview_print: u64,
    preview_frames: u64,
    /// A take was being recorded on the last tick.
    was_recording: bool,
    /// The display was just changed and may be peeking: it is drawn while
    /// the preview runs only until then, the rest of the time nobody sees it.
    display_peek: Option<Instant>,
    /// Canvases kept between frames, one per picture.
    canvas: [viz::Canvas; 3],
    /// Points. How wide the main window's preview is drawn.
    preview_w: f32,
    demo: VecDeque<f32>,
    demo_t: f32,
    /// The display's graph, in image pixels, while the display is the shape.
    display_px: Option<Frame>,
    /// The effect playing over the display since a take landed.
    done_fx: Option<(String, u32, Instant)>,
    /// Keep drawing the display until then: lets a view settle after a take
    /// instead of freezing mid-motion, then costs nothing.
    settle_display: Option<Instant>,
    silence: VecDeque<f32>,
    /// Hotkeys are being ignored (see `Cmd::Hold`).
    held: bool,
    /// Hold to talk, let go and tap again: the take stays on (see
    /// `hotkeys::Latch`).
    latch: wrat_core::hotkeys::Latch,
    /// Files waiting their turn, the one being transcribed, and how many of
    /// this batch are done. Apart from the take: a file dropped while you
    /// talk waits for nothing and gets in the way of nothing.
    files: VecDeque<FileAsk>,
    /// The last file's words with their times.
    times: Vec<Segment>,
    file: Option<FileWork>,
    files_done: usize,
    run_file: RunFile,
    /// Puts text on the clipboard: the system's, except under test.
    copy: fn(&str) -> Result<(), String>,
    /// The same, for text that is there only to be pasted (see
    /// `clipboard::copy_transient`), and the clipboard's text as it is.
    copy_transient: fn(&str) -> Result<(), String>,
    read_clipboard: fn() -> Option<String>,
    count_copies: fn() -> Option<i64>,
    /// Is the system's "Reduce motion" on: the preview is then a still
    /// picture and no done effect plays. A stand-in under test.
    reduced: fn() -> bool,
    /// Pastes the clipboard into an app, and copies the selection for Edit
    /// selection: the system's, except under test.
    paste: fn(&str) -> Result<(), String>,
    grab: Grab,
    /// Edit selection: the selected text, and the clipboard's text from
    /// before it was copied, to put back once the edit is pasted.
    selection: Option<String>,
    give_back: Option<Lent>,
    /// The same for a paste that has just been made: put back in a moment.
    pending: Pending,
    /// The capsule's size when it was dragged to one, not a preset's.
    capsule_fit: Option<(f32, f32)>,
    /// The part of the capsule its graph is to have, and the part it had
    /// when it was last drawn.
    span: Option<Span>,
    spanned: Option<(Span, Instant)>,
    run_take: RunTake,
    listen: Listen,
    /// What is listening along to the take in flight, and what it last said.
    ear: Option<Ear>,
    heard: Heard,
    /// The name of the app in `front`, once it has been looked up.
    front_name: Option<Receiver<String>>,
    /// Presses Return in the app that was pasted into: the system's, except
    /// under test.
    press_return: fn(&str) -> Result<(), String>,
    /// What failed last and could be transcribed again.
    failed: Option<FileAsk>,
    open_meeting: meetings::OpenMeeting,
    board: meetings::Board,
}

/// How long a view gets to come to rest once a take ends: the ridge's last
/// line takes that long to reach the back.
const SETTLE: Duration = Duration::from_millis(3400);

/// How long a done effect plays.
pub const DONE_SECS: f32 = 0.9;

/// A different number every call, well mixed.
fn seed() -> u32 {
    use std::sync::atomic::AtomicU32;
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let n = CALLS.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0);
    let mut h = (t as u32) ^ ((t >> 32) as u32) ^ n.wrapping_mul(0x9E37_79B9);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

/// Any entry of `names` but `current`.
fn another<'a>(names: &[&'a str], current: &str, seed: u32) -> &'a str {
    let others: Vec<&str> = names.iter().copied().filter(|n| *n != current).collect();
    if others.is_empty() {
        names[0]
    } else {
        others[seed as usize % others.len()]
    }
}

impl Session {
    fn new(out: Outputs) -> Session {
        Session {
            out,
            cfg: Config::load(),
            status: Status::default(),
            capture: None,
            open: open_devices,
            wav: None,
            signals: [Signal::new(16_000), Signal::new(16_000)],
            mix: std::collections::VecDeque::new(),
            live: 0,
            front: None,
            command: false,
            note: false,
            kept: None,
            sent: VecDeque::new(),
            pasted_at: None,
            stopped_at: None,
            settle_at: None,
            take_started: Instant::now(),
            last_checkpoint: Instant::now(),
            last_clock: u32::MAX,
            preview: false,
            demo_quiet_t: 0.0,
            preview_still: false,
            preview_print: 0,
            preview_frames: 0,
            was_recording: false,
            display_peek: None,
            canvas: Default::default(),
            preview_w: PREVIEW.0,
            demo: VecDeque::new(),
            demo_t: 0.0,
            display_px: None,
            done_fx: None,
            settle_display: None,
            silence: std::iter::repeat_n(0.0, 4096).collect(),
            held: false,
            latch: wrat_core::hotkeys::Latch::default(),
            files: VecDeque::new(),
            times: Vec::new(),
            file: None,
            files_done: 0,
            run_file,
            copy: clipboard::copy,
            copy_transient: clipboard::copy_transient,
            read_clipboard: clipboard::read,
            count_copies: lent::count,
            reduced: wrat_core::access::reduce_motion,
            paste: hand::paste,
            grab: grab_selection,
            selection: None,
            give_back: None,
            pending: Pending::default(),
            capsule_fit: None,
            span: None,
            spanned: None,
            run_take,
            listen,
            ear: None,
            heard: Heard::default(),
            front_name: None,
            press_return: hand::press_return,
            failed: None,
            open_meeting: Meeting::start,
            board: Default::default(),
        }
        .with_stand_in()
    }

    /// Everything from outside swapped for stand-ins, when asked for
    /// (`stand_in_words`).
    fn with_stand_in(mut self) -> Session {
        if script().is_some() {
            self.paste = |app| {
                eprintln!("keys: paste into {app}");
                Ok(())
            };
            self.press_return = |_| {
                eprintln!("keys: return");
                Ok(())
            };
            self.grab = || Ok(None);
        }
        if stand_in_words().is_none() {
            return self;
        }
        self.open = |_, path, _| Capture::stand_in(path, stand_in_voice());
        self.run_take = |job, stage| {
            let words = stand_in_words().unwrap_or_default();
            job.run_with(stage, move |_, _| Ok(words.clone()))
        };
        self.listen = |_, _| {
            let words = stand_in_words().unwrap_or_default();
            let started = Instant::now();
            Some(Box::new(move || {
                Some(spoken::demo(&words, started.elapsed().as_secs_f32()))
            }))
        };
        self.copy = |text| {
            use std::io::Write;
            let home = std::env::var_os("HOME").ok_or_else(|| "no HOME".to_string())?;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(PathBuf::from(home).join("stand-in-clipboard.txt"))
                .map_err(|e| e.to_string())?;
            writeln!(f, "{text}").map_err(|e| e.to_string())
        };
        self.paste = |_| Ok(());
        self.press_return = |_| Ok(());
        self.grab = || Ok(None);
        self
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        let mut last = Instant::now();
        self.look_for_unfinished();
        kept::sweep();
        self.look_for_takes();
        if !self.status.meetings.unfinished.is_empty() || !self.status.takes.is_empty() {
            self.publish();
        }
        loop {
            // Asleep unless something moves: an idle wrat costs nothing.
            let moving = self.done_fx.is_some() || self.settle_display.is_some();
            let wait = if self.capture.is_some() || moving {
                Some(if self.display_px.is_some() {
                    DISPLAY_FRAME
                } else {
                    CAPSULE_FRAME
                })
            } else if self.preview && !self.preview_still {
                Some(PREVIEW_FRAME)
            } else if !self.sent.is_empty() || self.file.is_some() || self.settle_at.is_some() {
                Some(Duration::from_millis(50))
            } else {
                None
            };
            let seen = self.preview || self.board.watched || !self.status.meetings.hidden;
            let wait = [wait, self.board.wait(seen)].into_iter().flatten().min();
            let first = match wait {
                Some(d) => match rx.recv_timeout(d.saturating_sub(last.elapsed())) {
                    Ok(cmd) => Some(cmd),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
                None => match rx.recv() {
                    Ok(cmd) => {
                        last = Instant::now();
                        Some(cmd)
                    }
                    Err(_) => return,
                },
            };
            for cmd in first.into_iter().chain(rx.try_iter()) {
                if !self.handle(cmd) {
                    return;
                }
            }
            let dt = last.elapsed().as_secs_f32().min(0.1);
            last = Instant::now();
            self.tick(dt);
        }
    }

    fn handle(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Hold(on) => self.held = on,
            // The keys being pressed right now are a shortcut being chosen.
            Cmd::Fired(_) if self.held => {}
            Cmd::Fired(Fired::Press(Some(hotkeys::PASTE_LAST))) | Cmd::PasteLast => {
                self.paste_last()
            }
            Cmd::Fired(Fired::Press(Some(hotkeys::MEETING))) => self.toggle_meeting(),
            // Brings up the history or the shortcut sheet (the window sees
            // to it), never a take.
            Cmd::Fired(Fired::Press(source)) if !hotkeys::records(source) => {}
            Cmd::Meeting(ask) => self.meeting(ask),
            Cmd::Fired(Fired::Press(source)) => self.pressed(source, true),
            Cmd::Fired(Fired::Take(key)) => self.take_key(key),
            Cmd::CapsuleSize(size) => self.capsule_fit = size,
            Cmd::CapsuleGraph(span) => self.span = Some(span),
            // A click or the menu: never the second tap of a hands-free lock.
            Cmd::Toggle(source) => self.pressed(source, false),
            // Push-to-talk let go: only ever ends a take, never starts one;
            // with the lock on, a tap may yet follow and keep it going.
            Cmd::Fired(Fired::Release) => {
                if self.status.phase == Phase::Recording
                    && self.latch.release(self.cfg.double_tap_lock, Instant::now())
                {
                    self.stop();
                }
            }
            Cmd::Cancel => self.cancel(),
            Cmd::ConfigChanged => {
                self.cfg = Config::load();
                // The look may have changed: show it talking.
                self.wake_preview();
            }
            Cmd::Preview(on) => {
                if on && !self.preview && self.capture.is_none() {
                    self.signals[0].reset(16_000);
                }
                self.preview = on;
                if on {
                    self.wake_preview();
                }
            }
            Cmd::PreviewWidth(w) => {
                self.preview_w = w.clamp(80.0, PREVIEW.0);
                self.wake_preview();
            }
            Cmd::Display(size) => {
                self.display_px = size.map(display_frame);
                self.settle_display = Some(Instant::now() + Duration::from_millis(600));
                self.display_peek = Some(Instant::now() + DISPLAY_PEEK);
            }
            Cmd::NextView | Cmd::NextColors => self.next_look(matches!(cmd, Cmd::NextView)),
            Cmd::Files(paths) => self.queue_files(paths, None),
            Cmd::FilesTimed(paths, format) => self.queue_files(paths, Some(format)),
            Cmd::SaveFile(save) => self.save_file(save),
            Cmd::Retry => {
                // Offered until it is on its way: the file may be on a disk
                // that is not there right now.
                if let Some(ask) = self.failed.clone()
                    && self.queue(vec![ask])
                {
                    self.failed = None;
                    self.status.retry = None;
                    self.publish();
                }
            }
            Cmd::FinishTake(path) => {
                self.queue_files(vec![path], None);
                self.look_for_takes();
                self.publish();
            }
            Cmd::DropTake(path) => {
                if kept::is_one(&path) {
                    let _ = std::fs::remove_file(path);
                }
                self.look_for_takes();
                self.publish();
            }
            Cmd::CancelFiles => {
                self.files.clear();
                if let Some(work) = self.file.take() {
                    work.cancel.store(true, Ordering::Relaxed);
                }
                self.look_for_takes();
                self.files_done = 0;
                self.status.file = None;
                self.status.file_problem = Some(take::CANCELLED.into());
                self.publish();
            }
            Cmd::SetAdjusting(on) => (self.out.adjusting_changed)(on),
            Cmd::Quit => {
                self.keep_takes();
                self.give_back_clipboard();
                let board = self.clipboard();
                if let Some(before) = self.pending.recall(&board) {
                    let _ = (self.copy)(&before);
                }
                // Closed, not deleted: it is among the unfinished next time.
                self.board.meeting = None;
                if let Some(work) = self.file.take() {
                    work.cancel.store(true, Ordering::Relaxed);
                }
                return false;
            }
        }
        true
    }

    /// The app is going: what was said and is not text yet is offered at the
    /// next launch. An edit goes, as its selection does.
    fn keep_takes(&mut self) {
        let wav = self.wav.take();
        if let Some(capture) = self.capture.take() {
            // However it closed, what is in the file is what there is.
            let _ = capture.finish();
            match wav {
                Some(wav) if self.command => drop(std::fs::remove_file(wav)),
                Some(wav) => drop(kept::keep(&wav)),
                None => {}
            }
        }
        for sent in std::mem::take(&mut self.sent) {
            let words = sent
                .words
                .or_else(|| sent.rx.as_ref().and_then(|rx| rx.try_recv().ok()));
            self.kept = sent.kept;
            match words {
                Some(Ok(done)) if done.text.trim().is_empty() => {
                    if let Some(said) = done.raw {
                        self.keep(&said, None);
                    }
                }
                Some(Ok(done)) => self.keep(&done.text, done.raw),
                Some(Err(e)) => {
                    if let Some((_, wav)) = e.rsplit_once(SAFE) {
                        kept::keep(std::path::Path::new(wav));
                    }
                }
                None if sent.command => drop(std::fs::remove_file(&sent.wav)),
                // Its engine has the recording open, or is still to get it.
                None if sent.wav.is_file() => {
                    if kept::keep(&sent.wav).is_some()
                        && let Some(copy) = TakeJob::kept(self.kept.as_ref())
                    {
                        let _ = std::fs::remove_file(copy);
                    }
                }
                None => {
                    if let Some(copy) = TakeJob::kept(self.kept.as_ref()) {
                        kept::keep(&copy);
                    }
                }
            }
        }
    }

    /// The takes of earlier runs that are still to be transcribed, but not
    /// one that is on its way or has a "Try again" of its own.
    fn look_for_takes(&mut self) {
        let busy = self
            .files
            .iter()
            .chain(self.file.as_ref().map(|work| &work.ask))
            .chain(&self.failed)
            .map(|ask| ask.path.clone())
            .collect::<Vec<_>>();
        self.status.takes = kept::list();
        self.status.takes.retain(|t| !busy.contains(&t.path));
    }

    /// Throw the take being recorded away.
    fn cancel(&mut self) {
        if self.status.phase == Phase::Recording {
            // An unfinished capture deletes its own recording when
            // dropped; the path goes too, in case there was none.
            self.capture = None;
            self.ear = None;
            if let Some(wav) = self.wav.take() {
                let _ = std::fs::remove_file(wav);
            }
            self.selection = None;
            self.give_back_clipboard();
            self.rest();
        }
    }

    /// The next view, or the next colours.
    fn next_look(&mut self, view: bool) {
        self.cfg.refresh();
        if view {
            let ids: Vec<&str> = viz::VIEWS.iter().map(|(id, _)| *id).collect();
            let at = ids
                .iter()
                .position(|id| *id == self.cfg.desk.viz)
                .unwrap_or(0);
            self.cfg.desk.viz = ids[(at + 1) % ids.len()].to_string();
        } else {
            let names: Vec<&str> = wrat_core::palette::PALETTES
                .iter()
                .map(|p| p.name)
                .collect();
            let at = names.iter().position(|n| *n == self.cfg.theme).unwrap_or(0);
            self.cfg.theme = names[(at + 1) % names.len()].to_string();
        }
        // Chosen by hand: it stays until you choose again.
        self.cfg.randomize = false;
        self.cfg.save();
        (self.out.look_changed)(&self.cfg);
        self.settle_display = Some(Instant::now() + Duration::from_millis(900));
    }

    /// A during-a-take shortcut. They are registered only while a take
    /// records, but one may land just after it stopped: then nothing.
    fn take_key(&mut self, key: TakeKey) {
        if self.status.phase != Phase::Recording {
            return;
        }
        match key {
            TakeKey::Stop => self.stop(),
            TakeKey::Cancel => self.cancel(),
            TakeKey::Clean => {
                if polish::clean_on_key(&self.cfg) && !self.command {
                    self.status.marked = !self.status.marked;
                    self.status.style = self.style_shown();
                    self.status.destination = self.destination();
                    self.publish();
                }
            }
            TakeKey::View => self.next_look(true),
            TakeKey::Colors => self.next_look(false),
            // The window's to bring up, not the session's.
            TakeKey::Open | TakeKey::History => {}
        }
    }

    /// What the take in flight will be written as, while it will be
    /// rewritten: the style's name, or Edit.
    fn style_shown(&self) -> Option<String> {
        if self.command {
            return Some("Edit".into());
        }
        if !polish::cleans(&self.cfg, self.status.marked) {
            return None;
        }
        polish::style_shown(&self.cfg, self.front.as_deref()).map(str::to_string)
    }

    /// Where the take in flight goes: its text only where something will
    /// rewrite it.
    fn destination(&self) -> String {
        if self.command || polish::cleans(&self.cfg, self.status.marked) {
            return take::destination(&self.cfg);
        }
        let mut cfg = self.cfg.clone();
        cfg.polish.backend.clear();
        take::destination(&cfg)
    }

    /// A shortcut was pressed (`key`), or the capsule or menu clicked.
    fn pressed(&mut self, source: Option<&'static str>, key: bool) {
        match self.status.phase {
            Phase::Recording => {
                if key && self.latch.press(Instant::now()) {
                    self.status.locked = true;
                    self.publish();
                } else {
                    self.stop();
                }
            }
            // The second half of a double click on Stop.
            Phase::Transcribing { .. }
                if !key
                    && self
                        .stopped_at
                        .is_some_and(|at| at.elapsed() < DOUBLE_CLICK) => {}
            // The last take may still be on its way: it waits its turn.
            _ => self.start(source),
        }
    }

    fn queue_files(&mut self, paths: Vec<PathBuf>, format: Option<Format>) {
        let ask = |path| FileAsk {
            path,
            format,
            to: None,
            again: false,
        };
        self.queue(paths.into_iter().map(ask).collect());
    }

    /// Queue the files wrat can read; say in one line why the others are not.
    /// True when none was refused.
    fn queue(&mut self, asks: Vec<FileAsk>) -> bool {
        let mut refused = Vec::new();
        for ask in asks {
            match wrat_core::media::check_file(&ask.path) {
                Ok(()) => self.files.push_back(ask),
                Err(why) => refused.push(why),
            }
        }
        let all = refused.is_empty();
        self.status.file_problem = match refused.len() {
            0 => None,
            1 => refused.pop(),
            n => Some(format!(
                "{} and {} more were not transcribed",
                refused[0],
                n - 1
            )),
        };
        if self.file.is_none() {
            self.next_file();
        }
        self.publish();
        all
    }

    /// Start the next file waiting, if any.
    fn next_file(&mut self) {
        self.status.file_percent = None;
        let Some(ask) = self.files.pop_front() else {
            self.files_done = 0;
            self.status.file = None;
            return;
        };
        // The engine chosen on the Speech page, as it is now.
        self.cfg.refresh();
        let mut job = FileJob::from_cfg(&self.cfg, ask.path.clone());
        // An engine on this Mac hears a file in pieces anyway: with their
        // times, which are then there for subtitles.
        let times =
            (ask.format.is_none() && !wrat_core::engine::is_cloud(&job.engine)).then(times_file);
        job.timed = match (&times, ask.format) {
            (Some(to), _) => Some(Timed {
                format: Format::Srt,
                to: Some(to.clone()),
            }),
            (None, Some(format)) => Some(Timed {
                format,
                to: ask.to.clone(),
            }),
            (None, None) => None,
        };
        self.status.file_percent = job.timed.as_ref().map(|_| 0);
        let rewrite = times.is_some().then(|| job.setup.clone());
        let percent = job.percent.clone();
        let (stage, cancel) = (
            Arc::new(AtomicU8::new(take::STAGE_CONVERTING)),
            Arc::new(AtomicBool::new(false)),
        );
        let (tx, rx) = mpsc::channel();
        let (run, st, ca) = (self.run_file, stage.clone(), cancel.clone());
        std::thread::Builder::new()
            .name("wrat-file".into())
            .spawn(move || {
                let mut done = run(job, &st, &ca);
                if let (Ok(done), Some(setup)) = (&mut done, rewrite) {
                    write_up(done, &setup, &st, &ca);
                }
                drop(tx.send(done))
            })
            .expect("could not start a file transcription");
        let name = if kept::is_one(&ask.path) {
            "the unfinished take".into()
        } else {
            wrat_core::media::file_name(&ask.path)
        };
        self.status.file = Some(FileStatus {
            name: name.clone(),
            stage: FileStage::Converting,
            index: self.files_done + 1,
            total: self.files_done + 1 + self.files.len(),
        });
        self.file = Some(FileWork {
            ask,
            times,
            percent,
            name,
            rx,
            stage,
            cancel,
        });
    }

    /// Follow the file in flight: its stage, and its words once they come.
    fn tick_file(&mut self) {
        let Some(work) = &self.file else { return };
        let stage = match work.stage.load(Ordering::Relaxed) {
            take::STAGE_CONVERTING => FileStage::Converting,
            take::STAGE_POLISHING => FileStage::Rewriting,
            _ => FileStage::Transcribing,
        };
        let total = self.files_done + 1 + self.files.len();
        if let Some(f) = self
            .status
            .file
            .as_mut()
            .filter(|f| f.stage != stage || f.total != total)
        {
            f.stage = stage;
            f.total = total;
            self.publish();
        }
        let percent = self
            .status
            .file_percent
            .map(|_| work.percent.load(Ordering::Relaxed));
        if percent != self.status.file_percent {
            self.status.file_percent = percent;
            self.publish();
        }
        let result = match work.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("the transcription stopped unexpectedly".into())
            }
        };
        let Some(work) = self.file.take() else { return };
        self.files_done += 1;
        self.file_finished(&work, result);
        self.next_file();
        self.look_for_takes();
        self.publish();
    }

    /// A file's words: the last take, the history (with the file's name),
    /// the clipboard. Never pasted into whatever happens to be in front.
    fn file_finished(&mut self, work: &FileWork, result: Result<TakeDone, String>) {
        let times = work.times.as_ref().map(|path| {
            let said = std::fs::read_to_string(path).unwrap_or_default();
            let _ = std::fs::remove_file(path);
            segments_of(&said)
        });
        let done = match result {
            Ok(done) if done.text.trim().is_empty() => {
                self.status.file_problem = Some(format!("No speech found in {}", work.name));
                return;
            }
            // Its words were here before; now the subtitles are too.
            Ok(done) if work.ask.again => {
                self.status.saved = done.saved;
                return;
            }
            Ok(done) => done,
            Err(e) if e == take::CANCELLED => return,
            Err(e) => {
                self.status.file_problem = Some(e);
                self.failed = Some(work.ask.clone());
                self.status.retry = Some(work.name.clone());
                return;
            }
        };
        // A take of an earlier run: from here on it is like any other.
        let audio = if kept::is_one(&work.ask.path) {
            kept::done(&work.ask.path, self.cfg.keep_recordings)
        } else {
            Some(work.ask.path.clone())
        };
        let engine = wrat_core::engine::resolve(&self.cfg);
        let entry = history::Entry {
            before: None,
            text: done.text.clone(),
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            model: self.cfg.model_for(&engine),
            engine,
            // The file itself: "Show in Finder" finds it, and the history
            // says which file it was.
            audio: audio
                .as_ref()
                .map(|path| path.to_string_lossy().to_string()),
            raw: done.raw.clone(),
        };
        history::append(&entry);
        self.status.warning = done.warning;
        if let Err(e) = (self.copy)(&done.text) {
            self.status.warning = Some(e);
        }
        self.status.last = Some(done.text);
        self.status.raw = done.raw;
        // None for a take that failed and was tried again.
        self.status.last_file = entry.source_file();
        self.status.scratched = false;
        self.status.saved = done.saved.filter(|_| times.is_none());
        self.times = times.unwrap_or_default();
        self.status.timed = audio.filter(|_| !self.times.is_empty());
        (self.out.history_changed)();
    }

    /// A transcribed file's words, saved. Without their times, subtitles
    /// need the file transcribed once more.
    fn save_file(&mut self, save: Save) {
        self.status.saved = None;
        let beside = || save.path.with_extension(save.format.ext());
        let known = self.status.timed.as_ref() == Some(&save.path);
        if save.format == Format::Text || known {
            let to = save.to.clone().unwrap_or_else(beside);
            let title = save.path.file_stem().unwrap_or_default().to_string_lossy();
            // Text as it shows, so a rewrite is in it.
            let plain = [Segment {
                start: 0.0,
                end: 0.0,
                text: save.text,
                speaker: None,
            }];
            let what: &[Segment] = match save.format {
                Format::Text => &plain,
                _ => &self.times,
            };
            match segments::save(what, save.format, &title, &to) {
                Ok(path) => {
                    self.status.saved = Some(path);
                    self.status.file_problem = None;
                }
                Err(e) => self.status.file_problem = Some(e),
            }
            return self.publish();
        }
        self.queue(vec![FileAsk {
            path: save.path,
            format: Some(save.format),
            to: save.to,
            again: true,
        }]);
    }

    fn publish(&self) {
        (self.out.publish)(self.status.clone());
    }

    /// Nothing is being recorded or said: idle, or back to the take that is
    /// still being transcribed.
    fn rest(&mut self) {
        let Some(sent) = self.sent.front() else {
            return self.set_phase(Phase::Idle);
        };
        let phase = sent.phase();
        self.status_of(&sent.status.clone());
        self.set_phase(phase);
    }

    /// The status speaks of the take that had this one while it was recorded.
    fn status_of(&mut self, take: &Status) {
        self.status = Status {
            source: take.source,
            device: take.device.clone(),
            seconds: take.seconds,
            style: take.style.clone(),
            destination: take.destination.clone(),
            marked: take.marked,
            note: take.note,
            warning: take.warning.clone(),
            into: None,
            noted: None,
            scratched: false,
            ..std::mem::take(&mut self.status)
        };
    }

    fn set_phase(&mut self, phase: Phase) {
        self.settle_at = match &phase {
            Phase::Done { .. } => Some(Instant::now() + Duration::from_millis(1700)),
            Phase::Failed(_) => Some(Instant::now() + Duration::from_millis(4200)),
            _ => None,
        };
        if phase == Phase::Idle {
            self.status.notice = None;
        }
        self.status.phase = phase;
        self.publish();
    }

    fn start(&mut self, pinned: Option<&'static str>) {
        // Another window, or the terminal app, may have changed the settings.
        self.cfg.refresh();
        // Surprise: a view and colours you did not have last time.
        if self.cfg.randomize {
            let ids: Vec<&str> = viz::VIEWS.iter().map(|(id, _)| *id).collect();
            let names: Vec<&str> = wrat_core::palette::PALETTES
                .iter()
                .map(|p| p.name)
                .collect();
            self.cfg.desk.viz = another(&ids, &self.cfg.desk.viz, seed()).to_string();
            self.cfg.theme = another(&names, &self.cfg.theme, seed()).to_string();
            self.cfg.save();
            (self.out.look_changed)(&self.cfg);
        }
        self.done_fx = None;
        self.latch.reset();
        if pinned == Some("command") && !self.sent.is_empty() {
            // The words on their way would be pasted over the selection.
            self.cue("Basso");
            return self.set_phase(Phase::Failed(EDIT_WAITS.into()));
        }
        self.command = pinned == Some("command");
        self.note = pinned == Some(hotkeys::NOTE);
        let source = match pinned {
            Some("desktop") => "desktop",
            Some("both") => "both",
            _ => self.cfg.source(),
        };
        // Where you are right now is where the words go back to. Noted before
        // anything else happens, and never our own window.
        self.front = front_app().filter(|id| id != BUNDLE_ID);
        self.front_name = self.front.clone().map(name_of);
        // Edit selection: the selected text is copied now, while the app it
        // is in is still in front, and the clipboard is put back afterwards.
        self.selection = None;
        self.give_back = None;
        if self.command {
            if self.cfg.polish.backend.is_empty() {
                return self.set_phase(Phase::Failed(EDIT_NEEDS_REWRITE.into()));
            }
            // The words of a paste a moment ago may still be there: what comes
            // back then is what was there before them.
            let board = self.clipboard();
            let held = self.pending.recall(&board);
            match (self.grab)() {
                Ok(Some((selection, before))) => {
                    self.give_back = held
                        .or(before)
                        .map(|text| Lent::new(&board, text, &selection));
                    self.selection = Some(selection);
                }
                Ok(None) => {
                    self.give_back = held.map(|text| {
                        let ours = (self.read_clipboard)().unwrap_or_default();
                        Lent::new(&board, text, &ours)
                    });
                }
                Err(e) => {
                    if let Some(text) = held {
                        let _ = (self.copy)(&text);
                    }
                    return self.set_phase(Phase::Failed(e));
                }
            }
        }

        let path = take::new_recording_path();
        match (self.open)(&self.cfg, &path, source) {
            Ok(cap) => {
                self.wav = Some(path);
                // The cue would end up in a recording of the system's sound.
                if cap.labels.len() == 1 && source == "mic" {
                    self.cue("Tink");
                }
                self.live = cap.labels.len().clamp(1, 2);
                for (signal, rate) in self.signals.iter_mut().zip(cap.rates) {
                    signal.reset(rate);
                }
                // The last take stays to be seen; files and meetings carry on
                // through this one.
                self.status = Status {
                    phase: Phase::Recording,
                    source: match source {
                        "desktop" => "system",
                        "both" if self.live == 2 => "mic+sys",
                        _ => "mic",
                    },
                    device: cap.device_name.clone(),
                    notice: cap.warning.clone(),
                    warning: None,
                    seconds: 0.0,
                    style: None,
                    destination: String::new(),
                    locked: false,
                    marked: false,
                    into: None,
                    note: self.note,
                    noted: None,
                    scratched: false,
                    ..std::mem::take(&mut self.status)
                };
                self.status.style = self.style_shown();
                self.status.destination = self.destination();
                self.ear = (self.listen)(&self.cfg, &cap);
                self.hear(Heard::default());
                self.capture = Some(cap);
                self.take_started = Instant::now();
                self.last_checkpoint = Instant::now();
                self.last_clock = u32::MAX;
                self.settle_at = None;
                self.out.clock.set("0:00");
                self.publish();
            }
            Err(e) => {
                self.give_back_clipboard();
                self.set_phase(Phase::Failed(e))
            }
        }
    }

    /// The words so far are `heard`: pass them on if that is news.
    fn hear(&mut self, heard: Heard) {
        if heard != self.heard {
            self.heard = heard.clone();
            (self.out.heard)(heard);
        }
    }

    fn clipboard(&self) -> Board {
        Board {
            read: self.read_clipboard,
            copy: self.copy,
            count: self.count_copies,
        }
    }

    /// Put back the clipboard Edit selection borrowed.
    fn give_back_clipboard(&mut self) {
        if let Some(lent) = self.give_back.take() {
            lent.give_back(&self.clipboard());
        }
    }

    /// A short system sound, if sounds are on.
    fn cue(&self, name: &str) {
        // Nor in the middle of a meeting: it would be on the recording.
        if !self.cfg.desk.sounds || self.board.meeting.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            // Reaped in the background, so it never lingers as a zombie.
            let _ = wrat_core::child::spawn_detached(
                std::process::Command::new("/usr/bin/afplay")
                    .args(["-v", "0.5", &format!("/System/Library/Sounds/{name}.aiff")])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null()),
            );
        }
        #[cfg(not(target_os = "macos"))]
        let _ = name;
    }

    fn stop(&mut self) {
        self.latch.reset();
        let Some(capture) = self.capture.take() else {
            // Nothing is recording after all: don't stay saying it is.
            if self.status.phase == Phase::Recording {
                self.wav = None;
                self.rest();
            }
            return;
        };
        self.cue("Pop");
        if let Some(heard) = self.ear.take().and_then(|mut ear| ear()) {
            self.hear(heard);
        }
        let finished = capture.finish();
        self.stopped(finished);
    }

    /// The recording is closed: hand it to the transcriber, or let it go.
    fn stopped(&mut self, finished: Result<(std::path::PathBuf, f32), String>) {
        let path = self.wav.take();
        let (wav, seconds) = match finished {
            Ok(pair) => pair,
            Err(e) => {
                self.give_back_clipboard();
                // Most of it is in the file, as a full disk leaves it.
                let said = path.filter(|_| !self.command);
                let Some(path) = said.and_then(|path| kept::keep(&path)) else {
                    return self.set_phase(Phase::Failed(e));
                };
                let e = format!("{e}. {SAFE}{}", path.display());
                self.can_retry(path);
                return self.set_phase(Phase::Failed(e));
            }
        };
        if seconds < take::MIN_RECORDING_SECS {
            let _ = std::fs::remove_file(&wav);
            self.give_back_clipboard();
            // A slipped finger, not a failed dictation: just go away.
            return self.rest();
        }
        self.status.seconds = seconds;
        self.settle_display = Some(Instant::now() + SETTLE);
        let mut job = TakeJob::from_cfg(&self.cfg, wav, self.front.clone(), self.command);
        job.selection = self.selection.take();
        // Clean mode "On a key": cleaned when the key was pressed during it.
        job.clean = polish::cleans(&self.cfg, self.status.marked);
        self.stopped_at = Some(Instant::now());
        self.sent.push_back(Sent {
            wav: job.wav.clone(),
            kept: job.archive.clone(),
            job: Some(job),
            rx: None,
            progress: Arc::new(AtomicU8::new(take::STAGE_TRANSCRIBING)),
            words: None,
            front: self.front.take(),
            front_name: self.front_name.take(),
            command: std::mem::take(&mut self.command),
            note: self.note,
            give_back: self.give_back.take(),
            status: self.status.clone(),
        });
        self.begin_next();
        self.rest();
    }

    /// Transcribe the next take, unless one is being transcribed.
    fn begin_next(&mut self) {
        if self.sent.iter().any(|s| s.rx.is_some()) {
            return;
        }
        let Some(sent) = self.sent.iter_mut().find(|s| s.job.is_some()) else {
            return;
        };
        let Some(job) = sent.job.take() else { return };
        let (tx, rx) = mpsc::channel();
        let (run, progress) = (self.run_take, sent.progress.clone());
        std::thread::spawn(move || {
            let _ = tx.send(run(job, &progress));
        });
        sent.rx = Some(rx);
    }

    /// Follow the takes on their way: the words as they come, and the oldest
    /// into its app.
    fn tick_sent(&mut self) {
        for sent in &mut self.sent {
            let Some(rx) = &sent.rx else { continue };
            sent.words = match rx.try_recv() {
                Ok(words) => Some(words),
                Err(mpsc::TryRecvError::Empty) => continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("the transcription stopped unexpectedly".into()))
                }
            };
            sent.rx = None;
        }
        self.begin_next();
        let Some(first) = self.sent.front() else {
            return;
        };
        if first.words.is_none() {
            let phase = first.phase();
            if matches!(self.status.phase, Phase::Transcribing { .. }) && self.status.phase != phase
            {
                self.status.phase = phase;
                self.publish();
            }
            return;
        }
        // Not in the middle of the next take: the shortcut may be held down,
        // you may have moved on to another app, and it would come forward.
        if self.status.phase == Phase::Recording {
            return;
        }
        // Nor on the heels of the last paste, which may not have been taken in.
        if self
            .pasted_at
            .is_some_and(|at| at.elapsed() < GIVE_BACK_AFTER)
        {
            return;
        }
        let Some(sent) = self.sent.pop_front() else {
            return;
        };
        self.status_of(&sent.status);
        self.front = sent.front;
        self.front_name = sent.front_name;
        self.command = sent.command;
        self.note = sent.note;
        self.give_back = sent.give_back;
        self.kept = sent.kept;
        if let Some(words) = sent.words {
            self.finished(words);
        }
    }

    fn tick(&mut self, dt: f32) {
        // Let go of a held take, and no tap came to lock it: it ends now.
        if self.status.phase == Phase::Recording && self.latch.due(Instant::now()) {
            self.stop();
        }
        // A take just ended: the preview's stand-in voice picks up again.
        let recording = self.capture.is_some();
        if self.was_recording && !recording {
            self.wake_preview();
        }
        self.was_recording = recording;
        // The stand-in voice waits until the take is off the screen: the
        // overlay draws from the same signal, and is coming to rest.
        let resting = self.preview && self.status.phase == Phase::Idle;
        if let Some(cap) = &self.capture {
            if self.live == 2 && !self.cfg.desk.split {
                // Mic and system audio as one graph: what is heard, together.
                let (a, b) = (&cap.shared.tracks[0], &cap.shared.tracks[1]);
                if let (Ok(x), Ok(y)) = (a.viz.lock(), b.viz.lock()) {
                    let (n, m) = (x.len(), y.len());
                    self.mix.clear();
                    if n == 0 {
                        self.mix.extend(y.iter().copied());
                    } else {
                        // The two may run at different rates: line them up by
                        // their place in the window, which is all a graph needs.
                        self.mix.extend(x.iter().enumerate().map(|(i, v)| {
                            let other = if m == 0 {
                                0.0
                            } else {
                                y[(i * m / n).min(m - 1)]
                            };
                            (v + other).clamp(-1.0, 1.0)
                        }));
                    }
                    self.signals[0].feed(&self.mix, a.level().max(b.level()), dt);
                }
            } else {
                for (i, signal) in self.signals.iter_mut().enumerate().take(self.live) {
                    let track = &cap.shared.tracks[i];
                    if let Ok(samples) = track.viz.lock() {
                        signal.feed(&samples, track.level(), dt);
                    }
                }
            }
            let seconds = cap.seconds();
            self.status.seconds = seconds;
            let whole = seconds as u32;
            if whole != self.last_clock {
                self.last_clock = whole;
                self.out
                    .clock
                    .set(format!("{}:{:02}", whole / 60, whole % 60));
            }
            if self.last_checkpoint.elapsed() > Duration::from_secs(5) {
                self.last_checkpoint = Instant::now();
                cap.checkpoint();
            }
            // The system side fails without errors; say what is going on.
            let waited = self.take_started.elapsed();
            let notice = match cap.system_state() {
                SystemState::Waiting if waited > Duration::from_millis(1500) => Some(
                    "Waiting for system audio. If macOS is asking, allow Wrat Audio.".to_string(),
                ),
                SystemState::Silent if waited > Duration::from_secs(4) => {
                    Some("System audio is silent: nothing playing, or not allowed yet.".to_string())
                }
                SystemState::Waiting | SystemState::Silent => self.status.notice.clone(),
                _ => cap.warning.clone(),
            };
            let died = cap.error();
            if notice != self.status.notice {
                self.status.notice = notice;
                self.publish();
            }
            self.draw();
            if let Some(heard) = self.ear.as_mut().and_then(|ear| ear()) {
                self.hear(heard);
            }
            if let Some(e) = died {
                // The device went away mid-sentence. What was said so far is
                // still worth transcribing.
                self.status.warning = Some(e);
                self.stop();
            }
        } else if resting && !self.preview_still && (self.reduced)() {
            self.still_preview();
        } else if resting && !self.preview_still {
            // The stand-in voice is one track.
            self.live = 1;
            self.demo_t += dt;
            if self.demo_t < self.demo_quiet_t {
                let peak = viz::demo_voice(&mut self.demo, self.demo_t, dt, 16_000);
                self.signals[0].feed(&self.demo, peak, dt);
            } else {
                self.signals[0].feed(&self.silence, 0.0, dt);
            }
            let quiet = self.demo_t >= self.demo_quiet_t;
            let moved = self.draw_preview(quiet);
            if self.display_seen() {
                self.draw_display();
            }
            // Silent, and nothing moves any more (or it has had its time to
            // come to rest): the picture stays as it is and nothing is drawn.
            if quiet && (!moved || self.demo_t >= self.demo_quiet_t + PREVIEW_SETTLE) {
                self.preview_still = true;
            }
        } else if self.done_fx.is_some() || self.settle_display.is_some() {
            // Nobody is talking: let the view come to rest, then stop drawing.
            for signal in self.signals.iter_mut().take(self.live) {
                signal.feed(&self.silence, 0.0, dt);
            }
            self.draw_overlay();
        }
        if self
            .done_fx
            .as_ref()
            .is_some_and(|(_, _, at)| at.elapsed().as_secs_f32() >= DONE_SECS)
        {
            self.done_fx = None;
            self.settle_display = Some(Instant::now() + Duration::from_millis(400));
        }
        if self.settle_display.is_some_and(|at| Instant::now() >= at) {
            self.settle_display = None;
        }

        self.tick_sent();
        self.tick_file();
        self.tick_meetings();

        if self.settle_at.is_some_and(|at| Instant::now() >= at) {
            self.rest();
        }
    }

    fn finished(&mut self, result: Result<TakeDone, String>) {
        let done = match result {
            Ok(TakeDone {
                text,
                raw: Some(raw),
                ..
            }) if text.trim().is_empty() => return self.scratched(raw),
            Ok(done) if done.text.trim().is_empty() => {
                let why = if self.status.source != "mic" && cfg!(target_os = "macos") {
                    "Nothing was captured. Allow Wrat Audio under Privacy & Security > System Audio Recording."
                } else {
                    "No speech detected."
                };
                self.give_back_clipboard();
                return self.set_phase(Phase::Failed(why.into()));
            }
            Ok(done) => done,
            Err(e) => {
                self.give_back_clipboard();
                if let Some((_, wav)) = e.rsplit_once(SAFE) {
                    self.can_retry(wav.into());
                }
                return self.set_phase(Phase::Failed(e));
            }
        };
        let earlier = done.warning.clone().or(self.status.warning.take());
        let delivered = if self.note {
            self.note_down(&done.text)
        } else {
            self.deliver(&done.text, self.cfg.auto_paste || self.command)
        };
        let (pasted, problem) = match delivered {
            Ok(how) => how,
            Err(e) => {
                self.status.last = Some(done.text);
                self.give_back_clipboard();
                return self.set_phase(Phase::Failed(e));
            }
        };
        let mut warning = earlier.or(problem);
        // "Press enter", said at the end: only into what was pasted.
        if pasted
            && done.press_enter
            && let Err(e) = (self.press_return)(self.front.as_deref().unwrap_or_default())
        {
            warning = warning.or(Some(e));
        }
        self.keep(&done.text, done.raw.clone());
        self.status.last = Some(done.text);
        self.status.raw = done.raw;
        self.status.last_file = None;
        self.status.warning = warning;
        self.went_into(pasted);
        self.command = false;
        // Reduce motion: the capsule's "Pasted" says it without an effect.
        if self.cfg.desk.done != "off" && !(self.reduced)() {
            let ids: Vec<&str> = viz::DONE_FX.iter().map(|(id, _)| *id).collect();
            let roll = seed();
            let fx = if ids.contains(&self.cfg.desk.done.as_str()) {
                self.cfg.desk.done.clone()
            } else {
                ids[roll as usize % ids.len()].to_string()
            };
            self.done_fx = Some((fx, roll, Instant::now()));
        }
        (self.out.history_changed)();
        self.set_phase(Phase::Done { pasted });
    }

    /// The last take's recording is here and can be transcribed again.
    fn can_retry(&mut self, path: PathBuf) {
        self.failed = Some(FileAsk {
            path,
            format: None,
            to: None,
            again: false,
        });
        self.status.retry = Some("the last take".into());
        self.look_for_takes();
    }

    /// A take's words, and its recording if that is kept, in the history.
    fn keep(&self, text: &str, raw: Option<String>) {
        // The engine the take used: an unset one means the one picked for you.
        let engine = wrat_core::engine::resolve(&self.cfg);
        history::append(&history::Entry {
            before: None,
            text: text.to_string(),
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            model: self.cfg.model_for(&engine),
            engine,
            audio: TakeJob::kept(self.kept.as_ref()).map(|p| p.to_string_lossy().to_string()),
            raw,
        });
    }

    /// "Scratch that", and nothing after it: what was said is kept, and goes
    /// nowhere else.
    fn scratched(&mut self, said: String) {
        self.give_back_clipboard();
        self.keep(&said, None);
        self.status.last = Some(said);
        self.status.raw = None;
        self.status.last_file = None;
        self.status.scratched = true;
        self.command = false;
        (self.out.history_changed)();
        self.set_phase(Phase::Done { pasted: false });
    }

    /// Put `text` on the clipboard and, when asked to, into the app the take
    /// came from. Says whether it was pasted, and why not if it should have
    /// been; an error means it is not even on the clipboard.
    fn deliver(&mut self, text: &str, paste: bool) -> Result<(bool, Option<String>), String> {
        let will_paste = paste && self.front.is_some();
        let board = self.clipboard();
        // Keep my clipboard: what was there comes back after the paste, as it
        // does after Edit selection. The words of the last take do not count
        // while they are only there for its paste.
        let held = self.pending.recall(&board);
        let before = match self.give_back.take() {
            Some(lent) => lent.before(&board).or_else(self.read_clipboard),
            None if self.command => held,
            None if self.cfg.keep_clipboard => held.or_else(self.read_clipboard),
            None => None,
        }
        .filter(|_| will_paste);
        // On the clipboard only to be pasted: clipboard managers skip it.
        let passing = before.is_some();
        if passing {
            (self.copy_transient)(text)?;
        } else {
            (self.copy)(text)?;
        }
        let lent = before.map(|before| Lent::new(&board, before, text));
        let mut problem = None;
        let mut pasted = false;
        if will_paste {
            match (self.paste)(self.front.as_deref().unwrap_or_default()) {
                Ok(()) => pasted = true,
                Err(e) => problem = Some(e),
            }
        }
        // The edit is in place: what was on the clipboard comes back. Not
        // pasted, it stays there for you to paste yourself, as an ordinary copy.
        if pasted {
            self.pasted_at = Some(Instant::now());
        }
        if let Some(lent) = lent {
            if pasted {
                self.pending.give_back(lent, board, GIVE_BACK_AFTER);
            } else {
                let _ = (self.copy)(text);
            }
        }
        Ok((pasted, problem))
    }

    /// Add `text` to the notes file. If that fails the clipboard has it.
    fn note_down(&mut self, text: &str) -> Result<(bool, Option<String>), String> {
        match notes::append(&self.cfg, text) {
            Ok(path) => {
                self.status.noted = Some(wrat_core::media::file_name(&path));
                Ok((false, None))
            }
            Err(e) => {
                (self.copy)(text)?;
                Ok((false, Some(e)))
            }
        }
    }

    /// The name of the app it was pasted into, if it is known by now.
    fn went_into(&mut self, pasted: bool) {
        self.status.into = self
            .front_name
            .take()
            .filter(|_| pasted)
            .and_then(|name| name.recv_timeout(Duration::from_millis(300)).ok());
    }

    /// The newest text of the history, once more, into the app in front. Not
    /// in the middle of a take, which has the overlay and the clipboard.
    fn paste_last(&mut self) {
        if matches!(
            self.status.phase,
            Phase::Recording | Phase::Transcribing { .. }
        ) {
            return;
        }
        self.cfg.refresh();
        let Some(entry) = history::last() else {
            return self.set_phase(Phase::Failed(
                "Nothing to paste yet. The history is empty.".into(),
            ));
        };
        self.front = front_app().filter(|id| id != BUNDLE_ID);
        self.front_name = self.front.clone().map(name_of);
        (self.command, self.note) = (false, false);
        (self.status.note, self.status.noted) = (false, None);
        self.status.scratched = false;
        match self.deliver(&entry.text, true) {
            Ok((pasted, problem)) => {
                self.status.last = Some(entry.text);
                self.status.raw = entry.raw;
                self.status.last_file = None;
                self.status.warning = problem;
                self.went_into(pasted);
                self.set_phase(Phase::Done { pasted });
            }
            Err(e) => self.set_phase(Phase::Failed(e)),
        }
    }

    /// Mic and system audio are recorded and asked to be shown apart.
    fn split(&self) -> bool {
        self.live == 2 && self.cfg.desk.split
    }

    /// The graph as `w`×`h` image pixels, the same for the capsule, the
    /// preview and the display: one graph, or mic and system side by side.
    fn compose(&mut self, which: usize, w: usize, h: usize, scale: f32) -> Vec<u8> {
        let mut c = std::mem::take(&mut self.canvas[which]);
        let rgba = self.compose_on(&mut c, w, h, scale);
        self.canvas[which] = c;
        rgba
    }

    fn compose_on(&self, c: &mut viz::Canvas, w: usize, h: usize, scale: f32) -> Vec<u8> {
        let pal = &wrat_core::palette::of(&self.cfg);
        let view = self.cfg.desk.viz.as_str();
        if self.split() {
            viz::render_pair(c, view, &self.signals, pal, w, h, scale)
        } else {
            viz::render_on(c, view, &self.signals[0], pal, w, h, scale)
        }
    }

    fn draw(&mut self) {
        if self.preview {
            self.draw_preview(false);
        }
        self.draw_overlay();
    }

    /// The graph of whichever shape is on screen: the display's or the
    /// capsule's.
    fn draw_overlay(&mut self) {
        if self.display_px.is_some() {
            return self.draw_display();
        }
        let (w, h) = self
            .capsule_fit
            .map(graph_of)
            .unwrap_or_else(|| capsule_graph(&self.cfg.desk.size));
        let end = self.span.unwrap_or(Span {
            from: 0.0,
            to: w,
            fade: 0.0,
        });
        // It moves over to make room for the words, and back. Not from where
        // an earlier take left it.
        let span = match self.spanned {
            Some((now, at)) if at.elapsed() < Duration::from_millis(400) && now != end => {
                if (self.reduced)() {
                    end
                } else {
                    now.toward(end, at.elapsed().as_secs_f32())
                }
            }
            _ => end,
        };
        self.spanned = Some((span, Instant::now()));
        let (w, h) = ((w * SCALE) as usize, (h * SCALE) as usize);
        let rgba = span.place((w, h), SCALE, |wide| self.compose(CAPSULE, wide, h, SCALE));
        self.out.capsule.set(w as u32, h as u32, rgba);
    }

    /// The display's graph, at whatever size the display is.
    fn draw_display(&mut self) {
        let Some(Frame { w, h, scale }) = self.display_px else {
            return;
        };
        let pal = &wrat_core::palette::of(&self.cfg);
        let mut rgba = self.compose(DISPLAY, w, h, scale);
        if let Some((fx, roll, at)) = &self.done_fx {
            let over = viz::render_done(
                fx,
                (at.elapsed().as_secs_f32() / DONE_SECS).min(1.0),
                *roll,
                pal,
                w,
                h,
                scale,
            );
            composite(&mut rgba, &over);
        }
        self.out.display.set(w as u32, h as u32, rgba);
    }

    /// The main window's preview, as wide as the window lets it be.
    /// `settling`: the voice is quiet and the picture may have stopped
    /// moving; then an unchanged frame is not sent (the window has nothing
    /// to draw either), and this says whether it changed.
    fn draw_preview(&mut self, settling: bool) -> bool {
        let (w, h) = (
            (self.preview_w * SCALE) as usize,
            (PREVIEW.1 * SCALE) as usize,
        );
        let rgba = self.compose(PREVIEW_CANVAS, w, h, SCALE);
        if settling {
            let print = fingerprint(&rgba) ^ ((w as u64) << 32 | h as u64);
            if print == self.preview_print {
                return false;
            }
            self.preview_print = print;
        }
        self.out.preview.set(w as u32, h as u32, rgba);
        self.preview_frames += 1;
        true
    }

    /// Reduce motion: the preview is one still picture of the voice in the
    /// middle of a phrase, drawn once, and nothing moves.
    fn still_preview(&mut self) {
        self.live = 1;
        self.signals[0].reset(16_000);
        let dt = 1.0 / 60.0;
        let mut t = 0.0;
        while t < 1.2 {
            let peak = viz::demo_voice(&mut self.demo, t, dt, 16_000);
            self.signals[0].feed(&self.demo, peak, dt);
            t += dt;
        }
        self.draw_preview(false);
        if self.display_seen() {
            self.draw_display();
        }
        self.preview_still = true;
    }

    /// The stand-in voice speaks again (two phrases' worth) and the preview
    /// draws until it has settled once more.
    fn wake_preview(&mut self) {
        // Its phrases run 3.6 s in every 5: stop at the end of the next one
        // but one, never mid-word.
        self.demo_quiet_t = ((self.demo_t / 5.0).floor() + 2.0) * 5.0 - 1.4;
        self.preview_still = false;
        self.preview_print = 0;
    }

    /// The display can be on screen without a take: a done effect playing
    /// out, or a peek after it was changed.
    fn display_seen(&self) -> bool {
        self.done_fx.is_some()
            || self.settle_display.is_some()
            || self
                .display_peek
                .is_some_and(|until| Instant::now() < until)
    }
}

/// Which kept canvas each picture is drawn on.
const CAPSULE: usize = 0;
const PREVIEW_CANVAS: usize = 1;
const DISPLAY: usize = 2;

/// A frame in brief: two frames with the same print are, for any purpose
/// here, the same picture.
fn fingerprint(rgba: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in rgba.as_chunks::<8>().0 {
        let word = u64::from_le_bytes(*chunk);
        h = (h ^ word)
            .wrapping_mul(0x0000_0100_0000_01b3)
            .rotate_left(5);
    }
    h ^ rgba.len() as u64
}

/// `top` over `bottom`, both straight-alpha RGBA of the same size.
pub fn composite(bottom: &mut [u8], top: &[u8]) {
    for (b, t) in bottom
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(top.as_chunks::<4>().0)
    {
        let ta = t[3] as u32;
        if ta == 0 {
            continue;
        }
        let ba = b[3] as u32 * (255 - ta) / 255;
        let out = ta + ba;
        for c in 0..3 {
            b[c] = ((t[c] as u32 * ta + b[c] as u32 * ba) / out.max(1)) as u8;
        }
        b[3] = out.min(255) as u8;
    }
}

/// The app in front right now.
fn front_app() -> Option<String> {
    if script().is_some() {
        return Some("com.apple.finder".into());
    }
    #[cfg(target_os = "macos")]
    {
        paste::frontmost()
    }
    #[cfg(not(target_os = "macos"))]
    {
        paste::remember_front_app();
        paste::front_app()
    }
}

/// The name of the app with this bundle id, looked up on the side: asking
/// the system takes longer than a take should wait to start.
fn name_of(id: String) -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let name = paste::running_apps()
            .into_iter()
            .find(|(_, app)| *app == id)
            .map(|(name, _)| name);
        if let Some(name) = name {
            let _ = tx.send(name);
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A session that draws nowhere, opens no device (starting fails, which
    /// is how a test sees that it tried), and notes every phase it shows.
    fn session() -> (Session, Arc<Mutex<Vec<Phase>>>) {
        crate::test_home();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let shown = seen.clone();
        let out = Outputs {
            publish: Box::new(move |status: Status| shown.lock().unwrap().push(status.phase)),
            heard: Box::new(|_| {}),
            history_changed: Box::new(|| {}),
            look_changed: Box::new(|_| {}),
            adjusting_changed: Box::new(|_| {}),
            capsule: Pixels::new(),
            preview: Pixels::new(),
            display: Pixels::new(),
            clock: LiveText::new("0:00"),
        };
        let mut s = Session::new(out);
        s.open = |_, _, _| Err("no devices under test".into());
        s.copy = |text| {
            COPIED.lock().unwrap().push(text.to_string());
            Ok(())
        };
        s.copy_transient = |text| {
            COPIED.lock().unwrap().push(format!("passing: {text}"));
            Ok(())
        };
        s.read_clipboard = || Some("what was on the clipboard".into());
        s.count_copies = || Some(0);
        s.reduced = || false;
        (s, seen)
    }

    /// The preview on its own talks for a while, comes to rest and stops
    /// drawing; a change brings it back. A take draws whatever happens.
    #[test]
    fn the_preview_talks_then_rests_until_something_changes() {
        let (mut s, _) = session();
        s.handle(Cmd::Preview(true));
        let sets = |s: &Session| s.preview_frames;
        let mut ticks = 0;
        while !s.preview_still {
            s.tick(0.05);
            ticks += 1;
            assert!(ticks < 2000, "the preview never came to rest");
        }
        assert!(
            s.demo_t >= s.demo_quiet_t && s.demo_t > 5.0,
            "it talked first ({} s)",
            s.demo_t
        );
        let rested = sets(&s);
        for _ in 0..20 {
            s.tick(0.05);
        }
        assert_eq!(sets(&s), rested, "at rest, nothing is drawn");
        // The look changed: it talks again.
        s.handle(Cmd::ConfigChanged);
        s.tick(0.05);
        assert!(!s.preview_still && sets(&s) > rested);
    }

    /// What the session put on the clipboard, under test.
    static COPIED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// A stand-in engine: the file's words are its name.
    fn words_of(job: FileJob, stage: &AtomicU8, _: &AtomicBool) -> Result<TakeDone, String> {
        stage.store(take::STAGE_TRANSCRIBING, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(30));
        let name = wrat_core::media::file_name(&job.path);
        Ok(TakeDone {
            text: format!("words of {name}"),
            ..TakeDone::default()
        })
    }

    fn media(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wrat-test-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, b"stand-in").unwrap();
        path
    }

    /// Tick until no file is left, as the session's own loop does.
    fn settle_files(s: &mut Session) {
        for _ in 0..200 {
            s.tick(0.0);
            if s.file.is_none() && s.files.is_empty() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the files never finished");
    }

    #[test]
    fn dropped_files_queue_and_land_in_the_last_take_history_and_clipboard() {
        let (mut s, _) = session();
        s.run_file = words_of;
        let (a, b, pdf) = (media("talk.m4a"), media("meeting.mp4"), media("notes.pdf"));
        s.handle(Cmd::Files(vec![a.clone(), pdf, b.clone()]));
        assert_eq!(
            s.status.file_problem.as_deref(),
            Some("notes.pdf is not an audio or video file")
        );
        let shown = s.status.file.clone().expect("a file is in flight");
        assert_eq!(
            (shown.name.as_str(), shown.index, shown.total),
            ("talk.m4a", 1, 2)
        );
        settle_files(&mut s);
        assert_eq!(s.status.last.as_deref(), Some("words of meeting.mp4"));
        assert_eq!(s.status.last_file.as_deref(), Some("meeting.mp4"));
        assert_eq!(
            s.status.phase,
            Phase::Idle,
            "a file is not a take: nothing is pasted"
        );
        let copied = COPIED.lock().unwrap().clone();
        assert!(
            copied.ends_with(&[
                "words of talk.m4a".to_string(),
                "words of meeting.mp4".to_string()
            ]),
            "{copied:?}"
        );
        let history = history::load();
        assert_eq!(history[0].text, "words of meeting.mp4");
        assert_eq!(history[0].source_file().as_deref(), Some("meeting.mp4"));
        assert_eq!(history[1].source_file().as_deref(), Some("talk.m4a"));
        assert!(
            a.exists() && b.exists(),
            "the files themselves are left alone"
        );
    }

    /// The microphone the settings name is the one a take asks for: after a
    /// change in the window, and in a session started afresh (a restart).
    #[test]
    fn the_chosen_microphone_is_the_one_a_take_opens() {
        static ASKED: Mutex<Vec<Option<String>>> = Mutex::new(Vec::new());
        let ask: Open = |cfg, _, _| {
            ASKED.lock().unwrap().push(cfg.device.clone());
            Err("no devices under test".into())
        };
        let (mut s, _) = session();
        s.open = ask;
        let mut cfg = Config::load();
        cfg.device = Some("USB Mic".into());
        cfg.save();
        s.handle(Cmd::ConfigChanged);
        s.handle(Cmd::Toggle(None));
        let (mut again, _) = session();
        again.open = ask;
        again.handle(Cmd::Fired(Fired::Press(None)));
        cfg.device = None;
        cfg.save();
        s.handle(Cmd::ConfigChanged);
        s.handle(Cmd::Toggle(None));
        let asked = ASKED.lock().unwrap().clone();
        assert_eq!(
            asked,
            vec![
                Some("USB Mic".to_string()),
                Some("USB Mic".to_string()),
                None
            ]
        );
    }

    #[test]
    fn a_file_dropped_while_recording_leaves_the_take_alone() {
        let (mut s, _) = session();
        s.run_file = words_of;
        s.status.phase = Phase::Recording;
        s.handle(Cmd::Files(vec![media("while.wav")]));
        settle_files(&mut s);
        assert_eq!(s.status.phase, Phase::Recording);
        assert_eq!(s.status.last.as_deref(), Some("words of while.wav"));
        // Cancelling stops the file and forgets those waiting.
        s.handle(Cmd::Files(vec![media("one.wav"), media("two.wav")]));
        s.handle(Cmd::CancelFiles);
        assert!(s.status.file.is_none() && s.files.is_empty());
        assert_eq!(s.status.phase, Phase::Recording);
    }

    /// A file standing in for a take's recording.
    fn wav(name: &str) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("wrat-test-{}-{name}.wav", std::process::id()));
        std::fs::write(&path, b"RIFF").unwrap();
        path
    }

    #[test]
    fn a_press_starts_a_take_when_idle() {
        let (mut s, seen) = session();
        s.handle(Cmd::Fired(Fired::Press(None)));
        assert_eq!(
            s.status.phase,
            Phase::Failed("no devices under test".into()),
            "it tried to open the devices"
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    /// The takes the slow stand-in engine may finish, and what was pasted.
    static MAY_FINISH: Mutex<u32> = Mutex::new(0);
    static INTO: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Record a take of the stand-in voice, up to its last press.
    fn speak(s: &mut Session) {
        s.handle(Cmd::Fired(Fired::Press(None)));
        assert_eq!(s.status.phase, Phase::Recording, "it starts at once");
        while s
            .capture
            .as_ref()
            .is_some_and(|c| c.seconds() < take::MIN_RECORDING_SECS + 0.1)
        {
            s.tick(0.0);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Tick until `done`, as the session's own loop does.
    fn until(s: &mut Session, done: impl Fn(&Session) -> bool) {
        for _ in 0..600 {
            s.tick(0.0);
            if done(s) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("still {:?}", s.status.phase);
    }

    /// A press while a take is transcribed starts the next one at once. The
    /// first waits until that one stops, then both are pasted, each into the
    /// app it was spoken for, in order and not on each other's heels.
    #[test]
    fn a_press_while_transcribing_starts_the_next_take() {
        let (mut s, _) = session();
        s.open = |_, path, _| Capture::stand_in(path, vec![0.2; 1600]);
        s.paste = |app| {
            let words = COPIED.lock().unwrap().last().cloned().unwrap_or_default();
            INTO.lock().unwrap().push(format!("{words} into {app}"));
            Ok(())
        };
        s.run_take = |job, _| {
            while *MAY_FINISH.lock().unwrap() == 0 {
                std::thread::sleep(Duration::from_millis(5));
            }
            *MAY_FINISH.lock().unwrap() -= 1;
            let _ = std::fs::remove_file(&job.wav);
            Ok(TakeDone {
                text: format!("Words for {}", job.front.unwrap_or_default()),
                ..TakeDone::default()
            })
        };
        s.cfg.auto_paste = true;
        s.cfg.save();
        let transcribing = |s: &Session| matches!(s.status.phase, Phase::Transcribing { .. });
        speak(&mut s);
        s.front = Some("one".into());
        s.handle(Cmd::Fired(Fired::Press(None)));
        assert!(transcribing(&s));
        // A double click on Stop is one click.
        s.handle(Cmd::Toggle(None));
        assert!(transcribing(&s));
        // An edit would lose its selection to the words on their way.
        s.cfg.polish.backend = "ollama".into();
        s.grab = || panic!("copied");
        s.handle(Cmd::Fired(Fired::Press(Some("command"))));
        assert_eq!(s.status.phase, Phase::Failed(EDIT_WAITS.into()));
        s.settle_at = Some(Instant::now());
        s.tick(0.0);
        assert!(transcribing(&s), "back to the take on its way");

        speak(&mut s);
        *MAY_FINISH.lock().unwrap() = 1;
        until(&mut s, |s| s.sent[0].words.is_some());
        s.tick(0.0);
        assert_eq!(s.status.phase, Phase::Recording);
        assert!(INTO.lock().unwrap().is_empty(), "not in the middle of one");
        // A third that is thrown away changes nothing for the others.
        s.front = Some("two".into());
        s.handle(Cmd::Fired(Fired::Press(None)));
        s.tick(0.0);
        assert_eq!(*INTO.lock().unwrap(), ["Words for one into one"]);
        assert_eq!(s.status.phase, Phase::Done { pasted: true });
        speak(&mut s);
        s.handle(Cmd::Cancel);
        assert!(transcribing(&s));
        *MAY_FINISH.lock().unwrap() = 1;
        until(&mut s, |s| s.sent.is_empty());
        assert_eq!(
            *INTO.lock().unwrap(),
            ["Words for one into one", "Words for two into two"]
        );
        s.settle_at = Some(Instant::now());
        s.tick(0.0);
        assert_eq!(s.status.phase, Phase::Idle);
        if let Some(path) = history::file_path() {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn a_release_only_ever_stops() {
        let (mut s, seen) = session();
        s.handle(Cmd::Fired(Fired::Release));
        assert_eq!(s.status.phase, Phase::Idle);
        assert!(
            seen.lock().unwrap().is_empty(),
            "a release never starts a take"
        );
        s.status.phase = Phase::Recording;
        s.handle(Cmd::Fired(Fired::Release));
        assert_ne!(s.status.phase, Phase::Recording);
    }

    /// Hold, let go, tap again at once: the take stays on until the next
    /// press. Off, or with no tap, letting go ends it as it always did.
    #[test]
    fn a_tap_right_after_letting_go_keeps_the_take_going() {
        let (mut s, _) = session();
        s.status.phase = Phase::Recording;
        s.cfg.double_tap_lock = false;
        s.handle(Cmd::Fired(Fired::Release));
        assert_eq!(s.status.phase, Phase::Idle, "off: letting go stops");
        // On: let go, then tap.
        s.cfg.double_tap_lock = true;
        s.status.phase = Phase::Recording;
        s.handle(Cmd::Fired(Fired::Release));
        s.tick(0.0);
        assert_eq!(s.status.phase, Phase::Recording, "waiting for a tap");
        s.handle(Cmd::Fired(Fired::Press(None)));
        assert_eq!(s.status.phase, Phase::Recording);
        assert!(s.status.locked, "locked on");
        // Locked: letting go again means nothing, however long it waits.
        s.handle(Cmd::Fired(Fired::Release));
        std::thread::sleep(wrat_core::hotkeys::LOCK_WINDOW + Duration::from_millis(30));
        s.tick(0.0);
        assert_eq!(s.status.phase, Phase::Recording);
        // The next press ends it.
        s.handle(Cmd::Fired(Fired::Press(None)));
        assert_eq!(s.status.phase, Phase::Idle);
        // Let go with no tap: it ends once the moment has passed.
        s.status.phase = Phase::Recording;
        s.handle(Cmd::Fired(Fired::Release));
        std::thread::sleep(wrat_core::hotkeys::LOCK_WINDOW + Duration::from_millis(30));
        s.tick(0.0);
        assert_eq!(s.status.phase, Phase::Idle);
        // A click on the capsule is never the second tap: it stops.
        s.status.phase = Phase::Recording;
        s.handle(Cmd::Fired(Fired::Release));
        s.handle(Cmd::Toggle(None));
        assert_eq!(s.status.phase, Phase::Idle);
        // Through the daemon the same: its lines are these presses and releases.
        assert_eq!(
            wrat_core::daemon::parse_app_signals("release\npress\n"),
            vec![Fired::Release, Fired::Press(None)]
        );
    }

    /// What the stand-in paste was asked to paste into.
    static PASTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Edit selection: it needs a rewrite; it copies the selection as the
    /// take starts; the edit is pasted over it and the clipboard comes back.
    #[test]
    fn edit_selection_copies_first_pastes_over_and_gives_the_clipboard_back() {
        let (mut s, _) = session();
        s.grab = || panic!("nothing is copied without a rewrite");
        s.handle(Cmd::Fired(Fired::Press(Some("command"))));
        assert_eq!(s.status.phase, Phase::Failed(EDIT_NEEDS_REWRITE.into()));
        // With one: copied before the microphone opens; a take that can't
        // start puts the clipboard straight back.
        s.cfg.polish.backend = "ollama".into();
        s.grab = || {
            Ok(Some((
                "the selected words".into(),
                Some("what was on the clipboard".into()),
            )))
        };
        s.set_phase(Phase::Idle);
        COPIED.lock().unwrap().clear();
        s.handle(Cmd::Fired(Fired::Press(Some("command"))));
        assert_eq!(
            s.status.phase,
            Phase::Failed("no devices under test".into())
        );
        assert_eq!(*COPIED.lock().unwrap(), ["what was on the clipboard"]);
        // Nothing selected: said plainly, nothing recorded.
        s.grab = || Err("Select some text first".into());
        s.set_phase(Phase::Idle);
        s.handle(Cmd::Fired(Fired::Press(Some("command"))));
        assert_eq!(
            s.status.phase,
            Phase::Failed("Select some text first".into())
        );
        // The edit came back: on the clipboard, pasted into the app it came
        // from, then the clipboard as it was.
        s.paste = |app| {
            PASTED.lock().unwrap().push(app.to_string());
            Ok(())
        };
        s.command = true;
        s.front = Some("com.apple.mail".into());
        s.give_back = Some(Lent::new(
            &s.clipboard(),
            "what was on the clipboard".into(),
            "the selected words",
        ));
        COPIED.lock().unwrap().clear();
        s.finished(Ok(TakeDone {
            text: "The shorter words.".into(),
            ..TakeDone::default()
        }));
        assert_eq!(s.status.phase, Phase::Done { pasted: true });
        assert_eq!(*PASTED.lock().unwrap(), ["com.apple.mail"]);
        assert_eq!(
            *COPIED.lock().unwrap(),
            ["passing: The shorter words."],
            "the paste lands first"
        );
        std::thread::sleep(GIVE_BACK_AFTER + Duration::from_millis(300));
        assert_eq!(
            *COPIED.lock().unwrap(),
            ["passing: The shorter words.", "what was on the clipboard"]
        );
        assert!(s.give_back.is_none() && !s.command);
        // The made-up take is no one's history.
        if let Some(path) = history::file_path() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// What the stand-in engine was handed: whether the take was to be
    /// cleaned.
    static CLEANED: Mutex<Vec<bool>> = Mutex::new(Vec::new());

    fn noted(job: TakeJob, _: &AtomicU8) -> Result<TakeDone, String> {
        CLEANED.lock().unwrap().push(job.clean);
        Ok(TakeDone {
            text: "words".into(),
            ..TakeDone::default()
        })
    }

    /// A take that really records (a stand-in voice, no device), stopped
    /// and finished: whether its job was to be cleaned.
    fn record(s: &mut Session, keys: &[TakeKey]) -> bool {
        s.open = |_, path, _| Capture::stand_in(path, vec![0.2; 1600]);
        s.run_take = noted;
        s.set_phase(Phase::Idle);
        s.handle(Cmd::Toggle(None));
        assert_eq!(s.status.phase, Phase::Recording);
        for key in keys {
            s.handle(Cmd::Fired(Fired::Take(*key)));
        }
        // Long enough to be a take, not a slipped finger.
        while s
            .capture
            .as_ref()
            .is_some_and(|c| c.seconds() < take::MIN_RECORDING_SECS + 0.1)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        s.handle(Cmd::Fired(Fired::Take(TakeKey::Stop)));
        assert!(
            matches!(s.status.phase, Phase::Transcribing { .. }),
            "{:?}",
            s.status.phase
        );
        for _ in 0..200 {
            s.tick(0.0);
            if matches!(s.status.phase, Phase::Done { .. }) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        CLEANED.lock().unwrap().pop().expect("the job ran")
    }

    /// Clean mode On a key: a take is raw until the clean key marks it (the
    /// capsule then shows the style), pressed again it is raw once more.
    /// Always and Off: the key changes nothing. The decision reaches the job.
    #[test]
    fn the_clean_key_marks_a_take_only_on_a_key() {
        use wrat_core::config::CleanMode;
        let (mut s, _) = session();
        s.copy = |_| Ok(());
        s.cfg.polish.backend = "ollama".into();
        s.cfg.polish.clean = CleanMode::Key;
        s.cfg.save();
        // Not marked: raw, and no style on the capsule.
        assert!(!record(&mut s, &[]));
        // Marked: shown, and cleaned.
        s.open = |_, path, _| Capture::stand_in(path, vec![0.2; 1600]);
        s.set_phase(Phase::Idle);
        s.handle(Cmd::Toggle(None));
        assert_eq!((s.status.marked, s.status.style.as_deref()), (false, None));
        s.handle(Cmd::Fired(Fired::Take(TakeKey::Clean)));
        assert_eq!(
            (s.status.marked, s.status.style.as_deref()),
            (true, Some("Clean"))
        );
        s.handle(Cmd::Fired(Fired::Take(TakeKey::Clean)));
        assert_eq!(
            (s.status.marked, s.status.style.as_deref()),
            (false, None),
            "pressed again: unmarked"
        );
        s.handle(Cmd::Cancel);
        assert!(record(&mut s, &[TakeKey::Clean]));
        assert!(!record(&mut s, &[TakeKey::Clean, TakeKey::Clean]));
        // Always: cleaned, the key means nothing. Off: never.
        s.cfg.polish.clean = CleanMode::Always;
        s.cfg.save();
        assert!(record(&mut s, &[TakeKey::Clean]));
        assert!(!s.status.marked);
        s.cfg.polish.clean = CleanMode::Off;
        s.cfg.save();
        assert!(!record(&mut s, &[TakeKey::Clean]));
        // No backend: nothing to clean with, whatever the mode.
        s.cfg.polish.clean = CleanMode::Key;
        s.cfg.polish.backend.clear();
        s.cfg.save();
        assert!(!record(&mut s, &[TakeKey::Clean]));
        if let Some(path) = history::file_path() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// "Where it goes" names the online rewrite only while the take will be
    /// sent there: not with clean-up off, and on a key once it is pressed.
    #[test]
    fn where_a_take_goes_follows_the_clean_key() {
        use wrat_core::config::CleanMode;
        let (mut s, _) = session();
        s.open = |_, path, _| Capture::stand_in(path, vec![0.2; 1600]);
        s.cfg.engine = "groq".into();
        s.cfg.polish.backend = "custom".into();
        s.cfg.polish.base_url = "https://llm.example/v1".into();
        for (clean, before, after) in [
            (CleanMode::Off, false, false),
            (CleanMode::Key, false, true),
            (CleanMode::Always, true, true),
        ] {
            s.cfg.polish.clean = clean;
            s.cfg.save();
            s.handle(Cmd::Toggle(None));
            assert_eq!(s.status.phase, Phase::Recording);
            let text = |s: &Session| s.status.destination.contains("text");
            assert!(s.status.destination.contains("audio"));
            assert_eq!(text(&s), before, "{}", s.status.destination);
            s.handle(Cmd::Fired(Fired::Take(TakeKey::Clean)));
            assert_eq!(text(&s), after, "{}", s.status.destination);
            s.handle(Cmd::Cancel);
        }
        // An edit is always written by it.
        s.cfg.polish.clean = CleanMode::Off;
        s.command = true;
        assert!(s.destination().contains("text"));
        s.cfg = Config::default();
        s.cfg.save();
    }

    /// The other keys of a take: stop and discard act on it; after it has
    /// stopped, a late one does nothing.
    #[test]
    fn take_keys_act_on_the_take_being_recorded_only() {
        let (mut s, _) = session();
        let path = wav("take-keys");
        s.wav = Some(path.clone());
        s.status.phase = Phase::Recording;
        s.handle(Cmd::Fired(Fired::Take(TakeKey::Cancel)));
        assert_eq!(s.status.phase, Phase::Idle);
        assert!(!path.exists(), "discarded");
        s.handle(Cmd::Fired(Fired::Take(TakeKey::Stop)));
        s.handle(Cmd::Fired(Fired::Take(TakeKey::Clean)));
        assert_eq!(s.status.phase, Phase::Idle, "nothing to stop");
        assert!(!s.status.marked);
        s.status.phase = Phase::Recording;
        s.handle(Cmd::Fired(Fired::Take(TakeKey::Stop)));
        assert_ne!(s.status.phase, Phase::Recording);
    }

    #[test]
    fn keys_mean_nothing_while_a_shortcut_is_recorded() {
        let (mut s, seen) = session();
        s.handle(Cmd::Hold(true));
        s.handle(Cmd::Fired(Fired::Press(None)));
        assert_eq!(s.status.phase, Phase::Idle);
        assert!(seen.lock().unwrap().is_empty());
        s.handle(Cmd::Hold(false));
        s.handle(Cmd::Fired(Fired::Press(None)));
        assert_ne!(s.status.phase, Phase::Idle);
    }

    #[test]
    fn cancel_throws_the_recording_away() {
        let (mut s, _) = session();
        let path = wav("cancel");
        s.wav = Some(path.clone());
        s.status.phase = Phase::Recording;
        s.handle(Cmd::Cancel);
        assert_eq!(s.status.phase, Phase::Idle);
        assert!(!path.exists(), "the cancelled take's wav is gone");
    }

    /// A take of this many seconds where takes are recorded, as run `pid` left
    /// it: its header does not say how long it is.
    fn cut_short(pid: u32, seconds: usize) -> PathBuf {
        let path = std::env::temp_dir().join(format!("wrat-rec-1700000000-{pid}-0.wav"));
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        bytes.extend(16_000u32.to_le_bytes());
        bytes.extend(32_000u32.to_le_bytes());
        bytes.extend(b"\x02\0\x10\0data\0\0\0\0");
        assert_eq!(bytes.len(), 44);
        bytes.extend(std::iter::repeat_n([1u8, 2], seconds * 16_000).flatten());
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// How long a wav says it is.
    fn says(path: &std::path::Path) -> usize {
        let bytes = std::fs::read(path).unwrap();
        u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize / 32_000
    }

    /// The disk is full as a take is closed: what is in the file is kept, can
    /// be heard and is offered again. Only a file with nothing in it goes.
    #[test]
    fn a_recording_that_cannot_be_closed_can_be_tried_again() {
        let (mut s, _) = session();
        s.run_file = words_of;
        let path = cut_short(std::process::id(), 2);
        s.wav = Some(path.clone());
        s.status.phase = Phase::Recording;
        s.stopped(Err("could not finalize the recording".into()));
        assert!(matches!(&s.status.phase, Phase::Failed(why) if why.contains(SAFE)));
        assert_eq!(s.status.retry.as_deref(), Some("the last take"));
        let kept = s.failed.clone().unwrap().path;
        assert_eq!(says(&kept), 2);
        assert!(!path.exists() && s.status.takes.is_empty(), "offered once");
        s.handle(Cmd::Retry);
        settle_files(&mut s);
        assert!(s.status.last.as_deref().unwrap().starts_with("words of"));
        assert!(!kept.exists() && s.status.last_file.is_none());

        let empty = wav("nothing-in-it");
        s.wav = Some(empty.clone());
        s.status.phase = Phase::Recording;
        s.stopped(Err("could not finalize the recording".into()));
        assert_eq!(s.status.retry, None);
        assert!(!empty.exists());
    }

    /// Quitting with one take being transcribed, one waiting and one being
    /// recorded loses none of them, and leaves nothing in the temp folder.
    #[test]
    fn quitting_keeps_the_takes_that_are_not_text_yet() {
        let (mut s, _) = session();
        for t in kept::list() {
            std::fs::remove_file(t.path).unwrap();
        }
        s.open = |_, path, _| Capture::stand_in(path, vec![0.2; 1600]);
        s.run_take = |_, _| {
            std::thread::sleep(Duration::from_secs(60));
            Err("too late".into())
        };
        speak(&mut s);
        s.handle(Cmd::Fired(Fired::Press(None)));
        speak(&mut s);
        s.handle(Cmd::Fired(Fired::Press(None)));
        speak(&mut s);
        let mut recorded = vec![s.wav.clone().unwrap()];
        recorded.extend(s.sent.iter().map(|sent| sent.wav.clone()));
        assert_eq!(recorded.len(), 3);
        assert!(!s.handle(Cmd::Quit));
        assert!(recorded.iter().all(|wav| !wav.exists()));

        // The next launch.
        let (mut s, _) = session();
        s.look_for_takes();
        let takes = s.status.takes.clone();
        assert_eq!(takes.len(), 3);
        assert!(takes.iter().all(|t| t.seconds.unwrap() > 0.4), "{takes:?}");
        s.run_file = |job, _, _| {
            Ok(TakeDone {
                text: format!("{} bytes", std::fs::metadata(&job.path).unwrap().len()),
                ..TakeDone::default()
            })
        };
        s.paste = |_| panic!("pasted long after it was said");
        s.cfg.keep_recordings = true;
        s.cfg.save();
        s.handle(Cmd::FinishTake(takes[0].path.clone()));
        assert_eq!(s.status.takes.len(), 2, "on its way");
        settle_files(&mut s);
        assert!(s.status.last.as_deref().unwrap().ends_with("bytes"));
        let entry = history::last().unwrap();
        assert!(std::path::Path::new(entry.audio.as_ref().unwrap()).exists());
        assert_eq!(entry.source_file(), None, "a take, not a file");
        s.handle(Cmd::DropTake(takes[1].path.clone()));
        assert!(!takes[1].path.exists());
        assert_eq!(s.status.takes, takes[2..]);
        // Not a recording of wrat's: left alone.
        let other = media("mine.wav");
        s.handle(Cmd::DropTake(other.clone()));
        assert!(other.exists());
        s.handle(Cmd::DropTake(takes[2].path.clone()));
        std::fs::remove_file(entry.audio.unwrap()).unwrap();
        s.cfg = Config::default();
        s.cfg.save();
    }

    /// Words that were waiting for their turn go to the history.
    #[test]
    fn quitting_keeps_words_that_were_not_pasted_yet() {
        let (mut s, _) = session();
        s.open = |_, path, _| Capture::stand_in(path, vec![0.2; 1600]);
        s.run_take = |job, _| {
            let _ = std::fs::remove_file(job.wav);
            Ok(TakeDone {
                text: "Said in time.".into(),
                ..TakeDone::default()
            })
        };
        speak(&mut s);
        s.handle(Cmd::Fired(Fired::Press(None)));
        speak(&mut s);
        until(&mut s, |s| s.sent[0].words.is_some());
        assert!(!s.handle(Cmd::Quit));
        assert_eq!(history::last().unwrap().text, "Said in time.");
        for t in kept::list() {
            std::fs::remove_file(t.path).unwrap();
        }
    }

    /// What a run that is over left in the temp folder: its takes are offered,
    /// the rest goes. A run that is still going keeps its files.
    #[test]
    fn leftovers_of_earlier_runs_are_offered_or_deleted() {
        let (mut s, _) = session();
        // More than any process id.
        let over = 99_999_999;
        let long = cut_short(over, 3);
        let mine = cut_short(std::process::id(), 3);
        let temp = |name: String| {
            let path = std::env::temp_dir().join(name);
            std::fs::write(&path, b"RIFF").unwrap();
            path
        };
        let slip = temp(format!("wrat-rec-1700000001-{over}-1.wav"));
        let voice = temp(format!("wrat-meter-{over}.wav"));
        let times = temp(format!("wrat-times-{over}-7.srt"));
        let piece = temp(format!("wrat-piece-{over}-0.wav"));
        let live = temp(format!("wrat-rec-1700000000-{over}-0.live.wav"));
        let file = temp(format!("wrat-file-1700000000000-{over}-0.m4a"));
        let other = temp("wrat-notes.wav".into());
        kept::sweep();
        let gone = [&long, &slip, &voice, &times, &piece, &live, &file];
        assert!(gone.iter().all(|p| !p.exists()));
        assert_eq!(kept::list().len(), 1, "one take, nothing else");
        assert!(mine.exists() && other.exists());
        s.look_for_takes();
        let take = s.status.takes[0].clone();
        assert_eq!((take.started, take.seconds), (1_700_000_000, Some(3.0)));
        assert_eq!(says(&take.path), 3);
        for path in [&mine, &other, &take.path] {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn done_and_failed_settle_back_to_idle() {
        for phase in [
            Phase::Done { pasted: true },
            Phase::Failed("No speech detected.".into()),
        ] {
            let (mut s, seen) = session();
            s.set_phase(phase.clone());
            assert!(s.settle_at.is_some(), "{phase:?} settles by itself");
            s.tick(0.0);
            assert_eq!(s.status.phase, phase, "not straight away");
            s.settle_at = Some(Instant::now());
            s.tick(0.0);
            assert_eq!(s.status.phase, Phase::Idle);
            assert_eq!(seen.lock().unwrap().last(), Some(&Phase::Idle));
        }
    }

    /// Keep my clipboard: off, the transcript stays on the clipboard; on, it
    /// is there only for the paste (marked so managers skip it) and what was
    /// there comes back. Not pasted, it stays, as an ordinary copy.
    #[test]
    fn keep_my_clipboard_puts_the_old_clipboard_back_after_a_paste() {
        let (mut s, _) = session();
        s.paste = |_| Ok(());
        s.cfg.auto_paste = true;
        s.front = Some("com.apple.mail".into());
        COPIED.lock().unwrap().clear();
        s.finished(Ok(TakeDone {
            text: "Hello there.".into(),
            ..TakeDone::default()
        }));
        std::thread::sleep(GIVE_BACK_AFTER + Duration::from_millis(300));
        assert_eq!(
            *COPIED.lock().unwrap(),
            ["Hello there."],
            "off: the transcript stays"
        );

        s.cfg.keep_clipboard = true;
        s.front = Some("com.apple.mail".into());
        COPIED.lock().unwrap().clear();
        s.finished(Ok(TakeDone {
            text: "Hello again.".into(),
            ..TakeDone::default()
        }));
        assert_eq!(s.status.phase, Phase::Done { pasted: true });
        std::thread::sleep(GIVE_BACK_AFTER + Duration::from_millis(300));
        assert_eq!(
            *COPIED.lock().unwrap(),
            ["passing: Hello again.", "what was on the clipboard"]
        );

        s.paste = |_| Err("no paste under test".into());
        s.front = Some("com.apple.mail".into());
        COPIED.lock().unwrap().clear();
        s.finished(Ok(TakeDone {
            text: "Not pasted.".into(),
            ..TakeDone::default()
        }));
        std::thread::sleep(GIVE_BACK_AFTER + Duration::from_millis(300));
        assert_eq!(
            *COPIED.lock().unwrap(),
            ["passing: Not pasted.", "Not pasted."]
        );
        assert!(s.give_back.is_none());
        if let Some(path) = history::file_path() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// A clipboard with a memory of its own, and how often it changed.
    static BOARD: Mutex<(String, i64)> = Mutex::new((String::new(), 0));

    fn put(text: &str) -> Result<(), String> {
        let mut board = BOARD.lock().unwrap();
        *board = (text.to_string(), board.1 + 1);
        Ok(())
    }

    /// Keep my clipboard, with a second paste before the clipboard was given
    /// back, then with something copied by hand before it was.
    #[test]
    fn keep_my_clipboard_survives_quick_pastes_and_other_copies() {
        let (mut s, _) = session();
        s.copy = put;
        s.copy_transient = put;
        s.read_clipboard = || Some(BOARD.lock().unwrap().0.clone());
        s.paste = |_| Ok(());
        s.cfg.keep_clipboard = true;
        let now = || BOARD.lock().unwrap().0.clone();
        let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
        // By the number of copies, and without one by the text itself.
        let counts: [fn() -> Option<i64>; 2] = [|| Some(BOARD.lock().unwrap().1), || None];
        for count in counts {
            s.count_copies = count;
            s.front = Some("com.apple.mail".into());
            put("a link").unwrap();
            s.deliver("The first take.", true).unwrap();
            nap(300);
            s.deliver("The second take.", true).unwrap();
            // The first paste's turn has come by now, and it is not used.
            nap(500);
            assert_eq!(now(), "The second take.");
            nap(500);
            assert_eq!(now(), "a link");

            s.deliver("The third take.", true).unwrap();
            put("copied by hand").unwrap();
            nap(1000);
            assert_eq!(now(), "copied by hand");

            // Switched off in between: the last transcript stays, as it does.
            s.deliver("The fourth take.", true).unwrap();
            s.cfg.keep_clipboard = false;
            s.deliver("The fifth take.", true).unwrap();
            nap(1000);
            assert_eq!(now(), "The fifth take.");
            s.cfg.keep_clipboard = true;

            // Edit selection straight after a paste.
            put("a link").unwrap();
            s.deliver("The sixth take.", true).unwrap();
            s.cfg.polish.backend = "ollama".into();
            s.cfg.save();
            s.grab = || {
                let before = BOARD.lock().unwrap().0.clone();
                put("the selected words").unwrap();
                Ok(Some(("the selected words".into(), Some(before))))
            };
            s.handle(Cmd::Fired(Fired::Press(Some("command"))));
            assert_eq!(now(), "a link", "it could not start");
            s.command = false;
            s.cfg.polish.backend.clear();
            s.cfg.save();
        }
        s.cfg = Config::default();
        s.cfg.save();
    }

    /// The capsule's graph goes to the part it is given: over a few frames,
    /// or in one under Reduce motion.
    #[test]
    fn the_capsules_graph_goes_where_it_is_told() {
        let span = |from, to, fade| Span { from, to, fade };
        let (whole, strip) = (span(26.0, 200.0, 26.0), span(30.0, 74.0, 7.0));
        for reduced in [false, true] {
            let (mut s, _) = session();
            s.reduced = if reduced { || true } else { || false };
            s.handle(Cmd::CapsuleGraph(whole));
            s.draw_overlay();
            assert_eq!(s.spanned.unwrap().0, whole, "at once to begin with");
            s.handle(Cmd::CapsuleGraph(strip));
            s.spanned = Some((whole, Instant::now() - Duration::from_millis(33)));
            s.draw_overlay();
            let now = s.spanned.unwrap().0;
            assert_eq!(now == strip, reduced);
            assert!(now.to < whole.to && now.to >= strip.to);
        }
    }

    /// Reduce motion: the preview is drawn once, still, and a take ends
    /// without a done effect.
    #[test]
    fn reduce_motion_keeps_the_preview_still_and_skips_the_done_effect() {
        let (mut s, _) = session();
        s.reduced = || true;
        s.handle(Cmd::Preview(true));
        s.tick(0.05);
        assert!(s.preview_still);
        assert_eq!(s.preview_frames, 1);
        for _ in 0..10 {
            s.tick(0.05);
        }
        assert_eq!(s.preview_frames, 1, "nothing more is drawn");
        s.paste = |_| Ok(());
        s.cfg.desk.done = "rings".into();
        s.finished(Ok(TakeDone {
            text: "Still.".into(),
            ..TakeDone::default()
        }));
        assert!(s.done_fx.is_none());
        s.reduced = || false;
        s.finished(Ok(TakeDone {
            text: "Moving.".into(),
            ..TakeDone::default()
        }));
        assert!(s.done_fx.is_some());
        if let Some(path) = history::file_path() {
            let _ = std::fs::remove_file(path);
        }
    }

    static PRESSED: Mutex<u32> = Mutex::new(0);

    /// "Press enter" presses it once the words are in, and only then.
    #[test]
    fn return_is_pressed_only_after_a_paste() {
        let (mut s, _) = session();
        s.press_return = |app| {
            assert_eq!(app, "com.apple.mail");
            *PRESSED.lock().unwrap() += 1;
            Ok(())
        };
        let done = || TakeDone {
            text: "Send it.".into(),
            press_enter: true,
            ..TakeDone::default()
        };
        s.cfg.auto_paste = true;
        s.paste = |_| Err("no paste under test".into());
        s.front = Some("com.apple.mail".into());
        s.finished(Ok(done()));
        s.front = None;
        s.finished(Ok(done()));
        assert_eq!(*PRESSED.lock().unwrap(), 0);
        s.paste = |_| Ok(());
        s.front = Some("com.apple.mail".into());
        s.finished(Ok(done()));
        assert_eq!(*PRESSED.lock().unwrap(), 1);
    }

    /// Another app is in front: the words stay on the clipboard as an
    /// ordinary copy, "Copied" says why, and Return is not pressed.
    #[test]
    fn a_take_whose_app_stays_away_is_copied_and_says_so() {
        let (mut s, _) = session();
        s.press_return = |_| panic!("pressed in another app");
        s.paste = |app| hand::aim(app, || Some("com.apple.Notes".into()), || {}, |_| {});
        s.cfg.auto_paste = true;
        s.cfg.keep_clipboard = true;
        s.front = Some("com.apple.mail".into());
        COPIED.lock().unwrap().clear();
        s.finished(Ok(TakeDone {
            text: "Dear all.".into(),
            press_enter: true,
            ..TakeDone::default()
        }));
        assert_eq!(s.status.phase, Phase::Done { pasted: false });
        assert_eq!(s.status.warning.as_deref(), Some(hand::AWAY));
        assert_eq!(
            COPIED.lock().unwrap().last().map(String::as_str),
            Some("Dear all.")
        );
    }

    /// A note goes to its file: nothing is pasted, the clipboard is left as
    /// it was, and the history has it. Without a file it can be written to,
    /// the clipboard has it.
    #[test]
    fn a_note_goes_to_the_notes_file() {
        let (mut s, _) = session();
        s.paste = |_| panic!("a note is not pasted");
        s.press_return = |_| panic!("nor sent");
        s.front = Some("com.apple.mail".into());
        s.cfg.auto_paste = true;
        let file = media("Ideas.md");
        std::fs::remove_file(&file).unwrap();
        s.cfg.notes.path = file.to_string_lossy().to_string();
        let done = |text: &str| TakeDone {
            text: text.into(),
            press_enter: true,
            ..TakeDone::default()
        };
        COPIED.lock().unwrap().clear();
        s.note = true;
        s.finished(Ok(done("Water the plants.")));
        assert_eq!(s.status.phase, Phase::Done { pasted: false });
        assert_eq!(s.status.noted.as_deref(), Some("Ideas.md"));
        assert!(COPIED.lock().unwrap().is_empty());
        let notes = std::fs::read_to_string(&file).unwrap();
        assert!(notes.contains("Water the plants."), "{notes}");
        assert_eq!(history::load()[0].text, "Water the plants.");

        s.status.noted = None;
        // A folder where the file should be.
        s.cfg.notes.path = file.parent().unwrap().to_string_lossy().to_string();
        s.finished(Ok(done("Buy bread.")));
        assert_eq!(s.status.noted, None);
        assert!(s.status.warning.is_some());
        assert_eq!(*COPIED.lock().unwrap(), ["Buy bread."]);
    }

    /// The newest text of the history, pasted again; not during a take.
    #[test]
    fn paste_last_pastes_the_newest_text() {
        let (mut s, _) = session();
        if let Some(path) = history::file_path() {
            let _ = std::fs::remove_file(path);
        }
        s.handle(Cmd::PasteLast);
        assert!(matches!(s.status.phase, Phase::Failed(_)), "nothing yet");
        s.finished(Ok(TakeDone {
            text: "Once more.".into(),
            ..TakeDone::default()
        }));
        COPIED.lock().unwrap().clear();
        s.status.phase = Phase::Recording;
        s.handle(Cmd::PasteLast);
        assert!(COPIED.lock().unwrap().is_empty());
        s.status.phase = Phase::Idle;
        s.paste = |_| Ok(());
        s.handle(Cmd::PasteLast);
        assert!(matches!(s.status.phase, Phase::Done { .. }));
        assert_eq!(
            COPIED.lock().unwrap()[0].trim_start_matches("passing: "),
            "Once more."
        );
        assert_eq!(history::load().len(), 1, "it is not a new take");
    }

    /// A take that never reached its engine keeps its recording, and trying
    /// again transcribes that.
    /// "Scratch that" and nothing after it: nowhere but in the history.
    #[test]
    fn a_scratched_take_is_kept_and_not_pasted() {
        let (mut s, _) = session();
        s.front = Some("com.apple.Notes".into());
        s.paste = |_| panic!("pasted");
        COPIED.lock().unwrap().clear();
        s.finished(Ok(TakeDone {
            raw: Some("Never mind. Scratch that.".into()),
            ..TakeDone::default()
        }));
        assert_eq!(s.status.phase, Phase::Done { pasted: false });
        assert!(s.status.scratched);
        assert!(COPIED.lock().unwrap().is_empty());
        let kept = history::last().unwrap();
        assert_eq!(kept.text, "Never mind. Scratch that.");
        history::remove(&kept);
    }

    /// An engine on this Mac says when things were said, so the file can be
    /// saved in any format without hearing it again; the words themselves
    /// come out the same.
    #[test]
    fn a_files_times_are_kept_for_subtitles() {
        let (mut s, _) = session();
        s.cfg.engine = "whispercpp".into();
        s.cfg.save();
        s.run_file = |job, _, _| {
            let timed = job.timed.expect("with its times");
            let said = [
                Segment {
                    start: 0.0,
                    end: 2.5,
                    text: "Good morning.".into(),
                    speaker: None,
                },
                Segment {
                    start: 3661.0,
                    end: 3662.0,
                    text: "Good night.".into(),
                    speaker: None,
                },
            ];
            let saved = segments::save(&said, timed.format, "", &timed.to.unwrap())?;
            Ok(TakeDone {
                text: "Good morning. Good night.".into(),
                saved: Some(saved),
                ..TakeDone::default()
            })
        };
        let talk = media("talk.mp4");
        s.handle(Cmd::Files(vec![talk.clone()]));
        settle_files(&mut s);
        assert_eq!(s.status.last.as_deref(), Some("Good morning. Good night."));
        assert_eq!(s.status.saved, None, "nothing beside the file unasked");
        assert_eq!(s.status.timed, Some(talk.clone()));
        s.run_file = |_, _, _| panic!("heard again");
        let to = std::env::temp_dir().join(format!("wrat-saved-{}.vtt", std::process::id()));
        let _ = std::fs::remove_file(&to);
        let save = |format, to: &PathBuf| {
            Cmd::SaveFile(Save {
                path: talk.clone(),
                text: "As it shows.".into(),
                format,
                to: Some(to.clone()),
            })
        };
        s.handle(save(Format::Vtt, &to));
        assert_eq!(s.status.saved.as_ref(), Some(&to));
        let vtt = std::fs::read_to_string(&to).unwrap();
        assert!(
            vtt.contains("01:01:01.000 --> 01:01:02.000\nGood night."),
            "{vtt}"
        );
        std::fs::remove_file(&to).unwrap();
        s.handle(save(Format::Text, &to));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "As it shows.\n");
        std::fs::remove_file(&to).unwrap();
        s.cfg.engine = String::new();
        s.cfg.save();
    }

    /// An online engine gave no times: subtitles take another pass, which
    /// adds nothing to the history.
    #[test]
    fn subtitles_without_times_hear_the_file_again() {
        let (mut s, _) = session();
        s.run_file = |job, _, _| {
            Ok(TakeDone {
                text: "other words".into(),
                saved: job.timed.and_then(|t| t.to),
                ..TakeDone::default()
            })
        };
        let before = history::last();
        s.status.last = Some("the words".into());
        s.handle(Cmd::SaveFile(Save {
            path: media("talk.mp4"),
            text: "the words".into(),
            format: Format::Srt,
            to: Some("/tmp/there.srt".into()),
        }));
        settle_files(&mut s);
        assert_eq!(s.status.saved, Some("/tmp/there.srt".into()));
        assert_eq!(s.status.last.as_deref(), Some("the words"));
        assert_eq!(history::last(), before);
    }

    #[test]
    fn what_failed_can_be_tried_again() {
        let (mut s, _) = session();
        s.run_file = words_of;
        let wav = media("unsent.wav");
        s.finished(Err(format!(
            "dns error. Your recording is safe: {}",
            wav.display()
        )));
        assert_eq!(s.status.retry.as_deref(), Some("the last take"));
        s.handle(Cmd::Retry);
        assert_eq!(s.status.retry, None);
        settle_files(&mut s);
        assert_eq!(s.status.last.as_deref(), Some("words of unsent.wav"));

        s.run_file = |_, _, _| Err("dns error".into());
        s.handle(Cmd::FilesTimed(vec![media("talk.m4a")], Format::Srt));
        assert_eq!(s.status.file_percent, Some(0));
        settle_files(&mut s);
        assert_eq!(s.status.retry.as_deref(), Some("talk.m4a"));
        s.run_file = |job, _, _| {
            assert!(job.timed.is_some(), "still with its times");
            Ok(TakeDone {
                text: "words".into(),
                saved: Some("/tmp/talk.srt".into()),
                ..TakeDone::default()
            })
        };
        s.handle(Cmd::Retry);
        settle_files(&mut s);
        assert_eq!(s.status.saved, Some("/tmp/talk.srt".into()));
        assert_eq!(s.status.file_percent, None);
    }

    /// The file cannot be read right now: "Try again" stays, and works once
    /// it can.
    #[test]
    fn trying_again_stays_until_the_file_is_taken() {
        let (mut s, _) = session();
        s.run_file = words_of;
        let wav = media("away.wav");
        s.finished(Err(format!(
            "dns error. Your recording is safe: {}",
            wav.display()
        )));
        std::fs::remove_file(&wav).unwrap();
        s.handle(Cmd::Retry);
        assert!(s.status.file_problem.is_some());
        assert_eq!(s.status.retry.as_deref(), Some("the last take"));
        media("away.wav");
        s.handle(Cmd::Retry);
        assert_eq!(s.status.retry, None);
        settle_files(&mut s);
        assert_eq!(s.status.last.as_deref(), Some("words of away.wav"));
    }

    /// A meeting that cannot be written up is kept, and offered again. A take
    /// in the middle of one, and quitting, leave it recording and whole.
    #[test]
    fn a_meeting_is_kept_until_it_is_written_up() {
        let (mut s, _) = session();
        // SAFETY: tests that read these run one at a time.
        unsafe {
            std::env::set_var("WRAT_MIC_CMD", "cat /dev/zero");
            std::env::set_var("WRAT_SYSTEM_CMD", "cat /dev/zero");
        }
        s.open_meeting = |cfg| {
            let mut cfg = cfg.clone();
            // No key: it fails before anything is sent.
            cfg.engine = "openai".into();
            Meeting::start(&cfg)
        };
        let ticks = |s: &mut Session, done: &dyn Fn(&Meetings) -> bool| {
            for _ in 0..400 {
                s.tick(0.0);
                if done(&s.status.meetings) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("still {:?}", s.status.meetings);
        };
        s.handle(Cmd::Fired(Fired::Press(Some(hotkeys::MEETING))));
        assert!(s.status.meetings.shows());
        ticks(&mut s, &|m| {
            m.recording.as_ref().is_some_and(|r| r.seconds >= 1)
        });
        s.handle(Cmd::Meeting(Ask::Hide(true)));
        assert!(!s.status.meetings.shows());
        s.handle(Cmd::Meeting(Ask::Pause));
        assert!(s.status.meetings.recording.as_ref().unwrap().paused);
        s.handle(Cmd::Fired(Fired::Press(Some(hotkeys::MEETING))));
        assert_eq!(s.status.meetings.recording, None);
        ticks(&mut s, &|m| m.last.is_some());
        let why = s.status.meetings.last.clone().unwrap().unwrap_err();
        assert!(why.ends_with(KEPT), "{why}");
        assert!(
            s.status.meetings.shows(),
            "a failure is said even if hidden"
        );
        assert_eq!(s.status.meetings.unfinished.len(), 1);
        let started = s.status.meetings.unfinished[0].started;
        s.handle(Cmd::Meeting(Ask::DiscardUnfinished(started)));
        assert!(s.status.meetings.unfinished.is_empty());

        std::thread::sleep(Duration::from_millis(1100));
        s.handle(Cmd::Meeting(Ask::Start));
        ticks(&mut s, &|m| {
            m.recording.as_ref().is_some_and(|r| r.seconds >= 1)
        });
        assert!(!s.handle(Cmd::Quit));
        s.look_for_unfinished();
        let kept = s.status.meetings.unfinished.clone();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].seconds >= 1.0, "{kept:?}");
        s.handle(Cmd::Meeting(Ask::DiscardUnfinished(kept[0].started)));
    }
}
