//! The one thread that records. It owns the microphone, the visualizer state
//! and the take in flight, hears about hotkeys and clicks as messages, and
//! tells the windows what to show. Nothing else touches audio, so there is
//! nothing to lock and nothing a slow window can stall.

use crate::viz::{self, Signal};
use rune::{LiveText, Pixels};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wrat_core::audio::{self, Capture, SystemState};
use wrat_core::config::Config;
use wrat_core::hotkeys::Fired;
use wrat_core::take::{self, TakeDone, TakeJob};
use wrat_core::{clipboard, history, paste};

/// Our own bundle id: dictating into wrat's own window isn't a thing.
pub const BUNDLE_ID: &str = "dev.wrat.desk";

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
    /// A shortcut is being recorded in the window: hotkeys mean nothing until
    /// it is done.
    Hold(bool),
    /// Step to the next view, or the next colours (the overlay's menu).
    NextView,
    NextColors,
    Quit,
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
        }
    }
}

/// Where the session draws and whom it tells.
pub struct Outputs {
    pub publish: Box<dyn Fn(Status) + Send>,
    pub history_changed: Box<dyn Fn() + Send>,
    /// The session changed the look itself (surprise, the overlay's menu).
    pub look_changed: Box<dyn Fn(&Config) + Send>,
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

/// Points. The part of the capsule the graph gets.
pub fn capsule_graph(size: &str) -> (f32, f32) {
    let (w, h) = capsule_size(size);
    (w - 86.0, h - 14.0)
}

/// Points. The display's outer size: what was asked for, within reason.
pub fn display_size(asked: (f32, f32)) -> (f32, f32) {
    (asked.0.clamp(220.0, 640.0), asked.1.clamp(160.0, 480.0))
}

pub const DISPLAY_PAD: f32 = 10.0;
pub const DISPLAY_BAR: f32 = 38.0;

/// Points. The part of the display the graph gets.
pub fn display_graph(asked: (f32, f32)) -> (f32, f32) {
    let (w, h) = display_size(asked);
    (w - 2.0 * DISPLAY_PAD, h - DISPLAY_PAD - DISPLAY_BAR)
}

/// Points. The main window's preview graph at its widest; it narrows with
/// the window.
pub const PREVIEW: (f32, f32) = (520.0, 150.0);
/// Images are drawn at twice their point size, crisp on any display.
const SCALE: f32 = 2.0;

/// Start the session thread. The channel is made by the caller, because the
/// windows that send on it have to exist before the session can talk to them.
pub fn spawn(rx: Receiver<Cmd>, out: Outputs) {
    std::thread::Builder::new()
        .name("wrat-session".into())
        .spawn(move || Session::new(out).run(rx))
        .expect("could not start the session thread");
}

/// Opens the recording: the real devices, or a stand-in under test.
type Open = fn(&Config, &std::path::Path, &str) -> Result<Capture, String>;

fn open_devices(cfg: &Config, path: &std::path::Path, source: &str) -> Result<Capture, String> {
    Capture::start_with(cfg.device.as_deref(), path, audio::Source::from_name(source), cfg.desktop_device.as_deref())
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
    job: Option<Receiver<Result<TakeDone, String>>>,
    /// How far the job has got (transcribing or polishing), set by the job.
    progress: Arc<AtomicU8>,
    kept: Option<std::path::PathBuf>,
    /// When the capsule should stop showing "copied" or an error.
    settle_at: Option<Instant>,
    take_started: Instant,
    last_checkpoint: Instant,
    last_clock: u32,
    /// The preview's stand-in voice, and how long it has been talking.
    preview: bool,
    /// Points. How wide the main window's preview is drawn.
    preview_w: f32,
    demo: VecDeque<f32>,
    demo_t: f32,
    /// The display's graph, in image pixels, while the display is the shape.
    display_px: Option<(usize, usize)>,
    /// The effect playing over the display since a take landed.
    done_fx: Option<(String, u32, Instant)>,
    /// Keep drawing the display until then: lets a view settle after a take
    /// instead of freezing mid-motion, then costs nothing.
    settle_display: Option<Instant>,
    silence: VecDeque<f32>,
    /// Hotkeys are being ignored (see `Cmd::Hold`).
    held: bool,
}

/// How long a done effect plays.
const DONE_SECS: f32 = 0.9;

/// A different number every call, well mixed.
fn seed() -> u32 {
    use std::sync::atomic::AtomicU32;
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let n = CALLS.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(0);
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
    if others.is_empty() { names[0] } else { others[seed as usize % others.len()] }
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
            job: None,
            progress: Arc::new(AtomicU8::new(0)),
            kept: None,
            settle_at: None,
            take_started: Instant::now(),
            last_checkpoint: Instant::now(),
            last_clock: u32::MAX,
            preview: false,
            preview_w: PREVIEW.0,
            demo: VecDeque::new(),
            demo_t: 0.0,
            display_px: None,
            done_fx: None,
            settle_display: None,
            silence: std::iter::repeat_n(0.0, 4096).collect(),
            held: false,
        }
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        let mut last = Instant::now();
        loop {
            // Asleep unless something moves: an idle wrat costs nothing.
            let display_moving = self.display_px.is_some() && (self.done_fx.is_some() || self.settle_display.is_some());
            let wait = if self.capture.is_some() || display_moving {
                Some(Duration::from_millis(16))
            } else if self.preview {
                // A sample on made-up sound: half the frames are plenty.
                Some(Duration::from_millis(33))
            } else if self.job.is_some() || self.settle_at.is_some() {
                Some(Duration::from_millis(50))
            } else {
                None
            };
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
            Cmd::Fired(Fired::Press(source)) | Cmd::Toggle(source) => match self.status.phase {
                Phase::Recording => self.stop(),
                // Let it finish; a second take can wait two seconds.
                Phase::Transcribing { .. } => {}
                _ => self.start(source),
            },
            // Push-to-talk let go: only ever ends a take, never starts one.
            Cmd::Fired(Fired::Release) => {
                if self.status.phase == Phase::Recording {
                    self.stop();
                }
            }
            Cmd::Cancel => {
                if self.status.phase == Phase::Recording {
                    // An unfinished capture deletes its own recording when
                    // dropped; the path goes too, in case there was none.
                    self.capture = None;
                    if let Some(wav) = self.wav.take() {
                        let _ = std::fs::remove_file(wav);
                    }
                    self.set_phase(Phase::Idle);
                }
            }
            Cmd::ConfigChanged => self.cfg = Config::load(),
            Cmd::Preview(on) => {
                self.preview = on;
                if on && self.capture.is_none() {
                    self.signals[0].reset(16_000);
                }
            }
            Cmd::PreviewWidth(w) => self.preview_w = w.clamp(80.0, PREVIEW.0),
            Cmd::Display(size) => {
                self.display_px = size.map(|(w, h)| {
                    // Twice the point size for a crisp image, but never more
                    // pixels than a frame can afford: past that the GPU scales.
                    let (mut w, mut h) = (w.max(40.0) * SCALE, h.max(40.0) * SCALE);
                    let over = (w * h / 460_000.0).sqrt();
                    if over > 1.0 {
                        w /= over;
                        h /= over;
                    }
                    (w as usize, h as usize)
                });
                self.settle_display = Some(Instant::now() + Duration::from_millis(600));
            }
            Cmd::NextView | Cmd::NextColors => {
                self.cfg.refresh();
                if matches!(cmd, Cmd::NextView) {
                    let ids: Vec<&str> = viz::VIEWS.iter().map(|(id, _)| *id).collect();
                    let at = ids.iter().position(|id| *id == self.cfg.desk.viz).unwrap_or(0);
                    self.cfg.desk.viz = ids[(at + 1) % ids.len()].to_string();
                } else {
                    let names: Vec<&str> = wrat_core::palette::PALETTES.iter().map(|p| p.name).collect();
                    let at = names.iter().position(|n| *n == self.cfg.theme).unwrap_or(0);
                    self.cfg.theme = names[(at + 1) % names.len()].to_string();
                }
                // Chosen by hand: it stays until you choose again.
                self.cfg.randomize = false;
                self.cfg.save();
                (self.out.look_changed)(&self.cfg);
                self.settle_display = Some(Instant::now() + Duration::from_millis(900));
            }
            Cmd::Quit => {
                self.capture = None;
                return false;
            }
        }
        true
    }

    fn publish(&self) {
        (self.out.publish)(self.status.clone());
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
            let names: Vec<&str> = wrat_core::palette::PALETTES.iter().map(|p| p.name).collect();
            self.cfg.desk.viz = another(&ids, &self.cfg.desk.viz, seed()).to_string();
            self.cfg.theme = another(&names, &self.cfg.theme, seed()).to_string();
            self.cfg.save();
            (self.out.look_changed)(&self.cfg);
        }
        self.done_fx = None;
        self.command = pinned == Some("command");
        let source = match pinned {
            Some("desktop") => "desktop",
            Some("both") => "both",
            _ => self.cfg.source(),
        };
        // Where you are right now is where the words go back to. Noted before
        // anything else happens, and never our own window.
        self.front = front_app().filter(|id| id != BUNDLE_ID);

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
                self.status = Status {
                    phase: Phase::Recording,
                    source: match source {
                        "desktop" => "system",
                        "both" if self.live == 2 => "mic+sys",
                        _ => "mic",
                    },
                    device: cap.device_name.clone(),
                    notice: cap.warning.clone(),
                    last: self.status.last.take(),
                    raw: self.status.raw.take(),
                    warning: None,
                    seconds: 0.0,
                };
                self.capture = Some(cap);
                self.take_started = Instant::now();
                self.last_checkpoint = Instant::now();
                self.last_clock = u32::MAX;
                self.settle_at = None;
                self.out.clock.set("0:00");
                self.publish();
            }
            Err(e) => self.set_phase(Phase::Failed(e)),
        }
    }

    /// A short system sound, if sounds are on.
    fn cue(&self, name: &str) {
        if !self.cfg.desk.sounds {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            let played = std::process::Command::new("/usr/bin/afplay")
                .args(["-v", "0.5", &format!("/System/Library/Sounds/{name}.aiff")])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            // Waited for off this thread, so it never lingers as a zombie.
            if let Ok(mut child) = played {
                std::thread::spawn(move || drop(child.wait()));
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = name;
    }

    fn stop(&mut self) {
        let Some(capture) = self.capture.take() else {
            // Nothing is recording after all: don't stay saying it is.
            if self.status.phase == Phase::Recording {
                self.wav = None;
                self.set_phase(Phase::Idle);
            }
            return;
        };
        self.cue("Pop");
        let finished = capture.finish();
        self.stopped(finished);
    }

    /// The recording is closed: hand it to the transcriber, or let it go.
    fn stopped(&mut self, finished: Result<(std::path::PathBuf, f32), String>) {
        let path = self.wav.take();
        let (wav, seconds) = match finished {
            Ok(pair) => pair,
            Err(e) => {
                // Half a file is no use to anyone.
                if let Some(path) = path {
                    let _ = std::fs::remove_file(path);
                }
                return self.set_phase(Phase::Failed(e));
            }
        };
        if seconds < take::MIN_RECORDING_SECS {
            let _ = std::fs::remove_file(&wav);
            // A slipped finger, not a failed dictation: just go away.
            return self.set_phase(Phase::Idle);
        }
        self.status.seconds = seconds;
        self.settle_display = Some(Instant::now() + Duration::from_millis(2500));
        let job = TakeJob::from_cfg(&self.cfg, wav, self.front.clone(), self.command);
        self.kept = job.archive.clone();
        let progress = self.progress.clone();
        progress.store(take::STAGE_TRANSCRIBING, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job.run(&progress));
        });
        self.job = Some(rx);
        self.set_phase(Phase::Transcribing { polishing: false });
    }

    fn tick(&mut self, dt: f32) {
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
                            let other = if m == 0 { 0.0 } else { y[(i * m / n).min(m - 1)] };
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
                self.out.clock.set(format!("{}:{:02}", whole / 60, whole % 60));
            }
            if self.last_checkpoint.elapsed() > Duration::from_secs(5) {
                self.last_checkpoint = Instant::now();
                cap.checkpoint();
            }
            // The system side fails without errors; say what is going on.
            let waited = self.take_started.elapsed();
            let notice = match cap.system_state() {
                SystemState::Waiting if waited > Duration::from_millis(1500) => {
                    Some("Waiting for system audio. If macOS is asking, allow Wrat Audio.".to_string())
                }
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
            if let Some(e) = died {
                // The device went away mid-sentence. What was said so far is
                // still worth transcribing.
                self.status.warning = Some(e);
                self.stop();
            }
        } else if self.preview {
            // The stand-in voice is one track.
            self.live = 1;
            self.demo_t += dt;
            let peak = viz::demo_voice(&mut self.demo, self.demo_t, dt, 16_000);
            self.signals[0].feed(&self.demo, peak, dt);
            self.draw_preview();
            self.draw_display();
        } else if self.display_px.is_some() && (self.done_fx.is_some() || self.settle_display.is_some()) {
            // Nobody is talking: let the view come to rest, then stop drawing.
            for signal in self.signals.iter_mut().take(self.live) {
                signal.feed(&self.silence, 0.0, dt);
            }
            self.draw_display();
        }
        if self.done_fx.as_ref().is_some_and(|(_, _, at)| at.elapsed().as_secs_f32() >= DONE_SECS) {
            self.done_fx = None;
            self.settle_display = Some(Instant::now() + Duration::from_millis(400));
        }
        if self.settle_display.is_some_and(|at| Instant::now() >= at) {
            self.settle_display = None;
        }

        if let Some(rx) = &self.job {
            let polishing = self.progress.load(Ordering::Relaxed) == take::STAGE_POLISHING;
            if self.status.phase == (Phase::Transcribing { polishing: !polishing }) {
                self.status.phase = Phase::Transcribing { polishing };
                self.publish();
            }
            match rx.try_recv() {
                Ok(result) => {
                    self.job = None;
                    self.finished(result);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.set_phase(Phase::Failed("the transcription stopped unexpectedly".into()));
                }
            }
        }

        if self.settle_at.is_some_and(|at| Instant::now() >= at) {
            self.set_phase(Phase::Idle);
        }
    }

    fn finished(&mut self, result: Result<TakeDone, String>) {
        let done = match result {
            Ok(done) if done.text.trim().is_empty() => {
                let why = if self.status.source != "mic" && cfg!(target_os = "macos") {
                    "Nothing was captured. Allow Wrat Audio under Privacy & Security > System Audio Recording."
                } else {
                    "No speech detected."
                };
                return self.set_phase(Phase::Failed(why.into()));
            }
            Ok(done) => done,
            Err(e) => return self.set_phase(Phase::Failed(e)),
        };
        if let Err(e) = clipboard::copy(&done.text) {
            self.status.last = Some(done.text);
            return self.set_phase(Phase::Failed(e));
        }
        let mut warning = done.warning.or(self.status.warning.take());
        let mut pasted = false;
        if (self.cfg.auto_paste || self.command) && self.front.is_some() {
            match paste_back(self.front.as_deref().unwrap_or_default()) {
                Ok(()) => pasted = true,
                Err(e) => warning = warning.or(Some(e)),
            }
        }
        history::append(&history::Entry {
            text: done.text.clone(),
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            engine: self.cfg.engine.clone(),
            model: self.cfg.model_for(&self.cfg.engine),
            audio: TakeJob::kept(self.kept.as_ref()).map(|p| p.to_string_lossy().to_string()),
        });
        if self.cfg.keep_days > 0 {
            history::prune_recordings(self.cfg.keep_days);
        }
        self.status.last = Some(done.text);
        self.status.raw = done.raw;
        self.status.warning = warning;
        self.command = false;
        if self.cfg.desk.done != "off" {
            let ids: Vec<&str> = viz::DONE_FX.iter().map(|(id, _)| *id).collect();
            let roll = seed();
            let fx = if ids.contains(&self.cfg.desk.done.as_str()) { self.cfg.desk.done.clone() } else { ids[roll as usize % ids.len()].to_string() };
            self.done_fx = Some((fx, roll, Instant::now()));
        }
        (self.out.history_changed)();
        self.set_phase(Phase::Done { pasted });
    }

    /// Mic and system audio are recorded and asked to be shown apart.
    fn split(&self) -> bool {
        self.live == 2 && self.cfg.desk.split
    }

    /// The graph as `w`×`h` image pixels, the same for the capsule, the
    /// preview and the display: one graph, or mic and system side by side.
    fn compose(&self, w: usize, h: usize, scale: f32) -> Vec<u8> {
        let pal = wrat_core::palette::by_name(&self.cfg.theme);
        let view = self.cfg.desk.viz.as_str();
        if !self.split() {
            return viz::render(view, &self.signals[0], pal, w, h, scale);
        }
        let gap = (6.0 * scale) as usize;
        let half = w.saturating_sub(gap) / 2;
        let left = viz::render(view, &self.signals[0], pal, half, h, scale);
        let right = viz::render(view, &self.signals[1], pal, half, h, scale);
        let mut out = vec![0u8; w * h * 4];
        for y in 0..h {
            let row = y * w * 4;
            out[row..row + half * 4].copy_from_slice(&left[y * half * 4..(y + 1) * half * 4]);
            let at = row + (w - half) * 4;
            out[at..at + half * 4].copy_from_slice(&right[y * half * 4..(y + 1) * half * 4]);
        }
        out
    }

    fn draw(&mut self) {
        let (w, h) = capsule_graph(&self.cfg.desk.size);
        let (w, h) = ((w * SCALE) as usize, (h * SCALE) as usize);
        self.out.capsule.set(w as u32, h as u32, self.compose(w, h, SCALE));
        if self.preview {
            self.draw_preview();
        }
        self.draw_display();
    }

    /// The display's graph, at whatever size the display is.
    fn draw_display(&mut self) {
        let Some((w, h)) = self.display_px else { return };
        let pal = wrat_core::palette::by_name(&self.cfg.theme);
        let scale = SCALE.min(w as f32 / 180.0).max(1.0);
        let mut rgba = self.compose(w, h, scale);
        if let Some((fx, roll, at)) = &self.done_fx {
            let over = viz::render_done(fx, (at.elapsed().as_secs_f32() / DONE_SECS).min(1.0), *roll, pal, w, h, scale);
            composite(&mut rgba, &over);
        }
        self.out.display.set(w as u32, h as u32, rgba);
    }

    /// The main window's preview, as wide as the window lets it be.
    fn draw_preview(&mut self) {
        let (w, h) = ((self.preview_w * SCALE) as usize, (PREVIEW.1 * SCALE) as usize);
        self.out.preview.set(w as u32, h as u32, self.compose(w, h, SCALE));
    }
}

/// `top` over `bottom`, both straight-alpha RGBA of the same size.
fn composite(bottom: &mut [u8], top: &[u8]) {
    for (b, t) in bottom.chunks_exact_mut(4).zip(top.chunks_exact(4)) {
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

/// Put the clipboard into the app the take came from.
fn paste_back(app: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        // The capsule never took focus, so that app is normally still in
        // front and the key press goes straight to it. If you clicked away
        // meanwhile, switch back first.
        if paste::frontmost().as_deref() != Some(app) {
            let _ = std::process::Command::new("open").args(["-b", app]).status();
            std::thread::sleep(Duration::from_millis(220));
        }
        paste::paste_here()
    }
    #[cfg(not(target_os = "macos"))]
    {
        paste::paste_into(app)
    }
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
            history_changed: Box::new(|| {}),
            look_changed: Box::new(|_| {}),
            capsule: Pixels::new(),
            preview: Pixels::new(),
            display: Pixels::new(),
            clock: LiveText::new("0:00"),
        };
        let mut s = Session::new(out);
        s.open = |_, _, _| Err("no devices under test".into());
        (s, seen)
    }

    /// A file standing in for a take's recording.
    fn wav(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("wrat-test-{}-{name}.wav", std::process::id()));
        std::fs::write(&path, b"RIFF").unwrap();
        path
    }

    #[test]
    fn a_press_starts_a_take_when_idle() {
        let (mut s, seen) = session();
        s.handle(Cmd::Fired(Fired::Press(None)));
        assert_eq!(s.status.phase, Phase::Failed("no devices under test".into()), "it tried to open the devices");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_press_while_transcribing_waits() {
        let (mut s, seen) = session();
        s.status.phase = Phase::Transcribing { polishing: false };
        s.handle(Cmd::Fired(Fired::Press(None)));
        s.handle(Cmd::Toggle(None));
        assert_eq!(s.status.phase, Phase::Transcribing { polishing: false });
        assert!(seen.lock().unwrap().is_empty(), "nothing was started");
    }

    #[test]
    fn a_release_only_ever_stops() {
        let (mut s, seen) = session();
        s.handle(Cmd::Fired(Fired::Release));
        assert_eq!(s.status.phase, Phase::Idle);
        assert!(seen.lock().unwrap().is_empty(), "a release never starts a take");
        s.status.phase = Phase::Recording;
        s.handle(Cmd::Fired(Fired::Release));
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

    #[test]
    fn a_recording_that_cannot_be_closed_is_deleted() {
        let (mut s, _) = session();
        let path = wav("unfinished");
        s.wav = Some(path.clone());
        s.status.phase = Phase::Recording;
        s.stopped(Err("could not finalize the recording".into()));
        assert!(matches!(s.status.phase, Phase::Failed(_)));
        assert!(!path.exists());
    }

    #[test]
    fn done_and_failed_settle_back_to_idle() {
        for phase in [Phase::Done { pasted: true }, Phase::Failed("No speech detected.".into())] {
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
}
