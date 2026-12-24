//! The setup's microphone check: opens the microphone for as long as the
//! step is up and draws what it hears into the window's graph, in the view
//! and colours chosen. Nothing it hears is kept, not even on disk.

use crate::session::PREVIEW;
use crate::viz::{self, Signal};
use rune::Pixels;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wrat_core::audio::{Capture, Source};
use wrat_core::palette::Palette;

pub struct Meter {
    stop: Arc<AtomicBool>,
    /// A voice came through, not only the room.
    heard: Arc<AtomicBool>,
    trouble: Arc<Mutex<Option<String>>>,
    /// Points across, as the window lays the graph out.
    width: Arc<AtomicU32>,
}

/// Loud enough, for long enough, to be someone talking.
const VOICE: f32 = 0.06;
const FRAMES: u32 = 12;

fn file() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("wrat-meter-{}.wav", std::process::id()))
}

impl Meter {
    pub fn start(device: Option<String>, view: String, pal: Palette, px: Pixels, w: f32) -> Meter {
        let meter = Meter {
            stop: Arc::default(),
            heard: Arc::default(),
            trouble: Arc::default(),
            width: Arc::new(AtomicU32::new(w as u32)),
        };
        let (stop, heard, trouble, width) = (
            meter.stop.clone(),
            meter.heard.clone(),
            meter.trouble.clone(),
            meter.width.clone(),
        );
        std::thread::spawn(move || {
            let path = file();
            let opened = if crate::session::stand_in_words().is_some() {
                Capture::stand_in(&path, stand_in_voice())
            } else {
                Capture::start_with(device.as_deref(), &path, Source::from_name("mic"), None)
            };
            let cap = match opened {
                Ok(cap) => cap,
                Err(why) => {
                    if let Ok(mut t) = trouble.lock() {
                        *t = Some(why);
                    }
                    return;
                }
            };
            // A capture writes to a file. This one has no name from here on, so
            // it is gone however the app ends. Windows keeps an open file: it
            // goes below, or at the next launch.
            let _ = std::fs::remove_file(&path);
            let mut signal = Signal::new(cap.rates[0]);
            let mut loud = 0;
            let mut last = Instant::now();
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(16));
                let dt = last.elapsed().as_secs_f32().min(0.1);
                last = Instant::now();
                let track = &cap.shared.tracks[0];
                if let Ok(samples) = track.viz.lock() {
                    signal.feed(&samples, track.level(), dt);
                }
                loud = if track.level() > VOICE {
                    loud + 1
                } else {
                    loud
                };
                if loud >= FRAMES {
                    heard.store(true, Ordering::Relaxed);
                }
                let (w, h) = (
                    width.load(Ordering::Relaxed) as usize * 2,
                    PREVIEW.1 as usize * 2,
                );
                px.set(
                    w as u32,
                    h as u32,
                    viz::render(&view, &signal, &pal, w, h, 2.0),
                );
                if let Some(why) = cap.error() {
                    if let Ok(mut t) = trouble.lock() {
                        *t = Some(why);
                    }
                    break;
                }
            }
            drop(cap);
            let _ = std::fs::remove_file(path);
        });
        meter
    }

    pub fn heard(&self) -> bool {
        self.heard.load(Ordering::Relaxed)
    }

    pub fn trouble(&self) -> Option<String> {
        self.trouble.lock().ok().and_then(|t| t.clone())
    }

    pub fn set_width(&self, w: f32) {
        self.width.store(w.max(2.0) as u32, Ordering::Relaxed);
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The Look page's graph: a made-up voice in the view, colours and size
/// chosen, for a few seconds after each change. Then it rests.
pub struct Sample {
    stop: Arc<AtomicBool>,
}

/// Seconds the voice goes on, and the longest it gets to come to rest.
const TALKS: f32 = 9.0;
const RESTS: f32 = 3.0;

impl Sample {
    pub fn start(view: String, pal: Palette, px: Pixels, (w, h): (usize, usize)) -> Sample {
        let sample = Sample {
            stop: Arc::default(),
        };
        let stop = sample.stop.clone();
        std::thread::spawn(move || {
            let step = Duration::from_millis(33);
            let mut signal = Signal::new(16_000);
            let mut voice = std::collections::VecDeque::new();
            let quiet: std::collections::VecDeque<f32> = std::iter::repeat_n(0.0, 4096).collect();
            let (dt, mut t) = (step.as_secs_f32(), 0.0);
            let mut last = Vec::new();
            while !stop.load(Ordering::Relaxed) && t < TALKS + RESTS {
                if t < TALKS {
                    let peak = viz::demo_voice(&mut voice, t, dt, 16_000);
                    signal.feed(&voice, peak, dt);
                } else {
                    signal.feed(&quiet, 0.0, dt);
                }
                let now = viz::render(&view, &signal, &pal, w, h, 2.0);
                if t >= TALKS && now == last {
                    break;
                }
                px.set(w as u32, h as u32, now.clone());
                last = now;
                t += dt;
                std::thread::sleep(step);
            }
        });
        sample
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Something like speech, for a run that must leave the microphone alone.
fn stand_in_voice() -> Vec<f32> {
    let mut voice = std::collections::VecDeque::new();
    let mut all = Vec::new();
    let step = 0.1;
    for i in 0..100 {
        voice.clear();
        viz::demo_voice(&mut voice, i as f32 * step, step, 16_000);
        all.extend(voice.iter().copied());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The check hears a voice and leaves no recording of it, whatever
    /// becomes of the app.
    #[test]
    #[cfg(unix)]
    fn the_microphone_check_writes_no_voice_to_disk() {
        crate::test_home();
        // SAFETY: tests that read this run one at a time.
        unsafe { std::env::set_var("WRAT_MIC_CMD", "cat /dev/urandom") };
        let pal = wrat_core::palette::of(&wrat_core::config::Config::default());
        let meter = Meter::start(None, "bars".into(), pal, Pixels::new(), 200.0);
        let started = Instant::now();
        while !meter.heard() {
            assert_eq!(meter.trouble(), None);
            assert!(started.elapsed() < Duration::from_secs(10), "not heard");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!file().exists(), "it is recording to {:?}", file());
    }
}
