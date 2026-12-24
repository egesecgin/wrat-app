//! Recordings of takes that never became words: wrat was quit, or went down,
//! while they were recorded or transcribed. They wait beside the kept
//! recordings, as unfinished meetings do in their folder, and the Dictate page
//! offers them. Also the sweep of what earlier runs left in the temp folder.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use wrat_core::history;
use wrat_core::take::MIN_RECORDING_SECS;

const NAME: &str = "wrat-unfinished-";
/// Bytes. What comes before the samples in a wav of wrat's own.
const HEADER: u64 = 44;
/// Bytes a second: 16 kHz, mono, 16 bits.
const RATE: f32 = 32_000.0;

/// A take waiting to be transcribed or deleted.
#[derive(Clone, Debug, PartialEq)]
pub struct Unfinished {
    pub path: PathBuf,
    pub started: u64,
    /// None for one that was already packed as m4a.
    pub seconds: Option<f32>,
}

/// Every one there is, newest first.
pub fn list() -> Vec<Unfinished> {
    let mut found: Vec<Unfinished> = files(&history::recordings_dir())
        .into_iter()
        .filter_map(|path| {
            Some(Unfinished {
                started: name(&path)
                    .strip_prefix(NAME)?
                    .split(['-', '.'])
                    .next()?
                    .parse()
                    .ok()?,
                seconds: (path.extension()? == "wav").then(|| length(&path)),
                path,
            })
        })
        .collect();
    found.sort_by(|a, b| (b.started, &b.path).cmp(&(a.started, &a.path)));
    found
}

pub fn is_one(path: &Path) -> bool {
    path.starts_with(history::recordings_dir()) && name(path).starts_with(NAME)
}

/// Keep the recording at `path`, whatever state its file is in. Where it is
/// from now on, or None when there is nothing to hear in it: then it is gone.
pub fn keep(path: &Path) -> Option<PathBuf> {
    let wav = path.extension().is_some_and(|e| e == "wav");
    if wav && length(path) < MIN_RECORDING_SECS {
        let _ = std::fs::remove_file(path);
        return None;
    }
    if !path.is_file() {
        return None;
    }
    if wav && let Err(e) = mend(path) {
        eprintln!("wrat: {} was kept as it is ({e})", path.display());
    }
    let started = stamp_of(&name(path)).unwrap_or_else(wrat_core::search::now);
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    Some(shift(path, &format!("{NAME}{started}"), &ext))
}

/// It has been transcribed: it stays with the kept recordings under a name
/// like theirs, or goes, as the settings have it. Where it is then.
pub fn done(path: &Path, keep_recordings: bool) -> Option<PathBuf> {
    if !keep_recordings {
        let _ = std::fs::remove_file(path);
        return None;
    }
    let started = name(path)[NAME.len()..]
        .split(['-', '.'])
        .next()
        .unwrap_or_default()
        .to_string();
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    Some(shift(path, &format!("wrat-{started}"), &ext))
}

/// Clear up after runs that are over: takes are kept, the rest is deleted.
pub fn sweep() {
    for path in files(&std::env::temp_dir()) {
        let name = name(&path);
        if !pid_of(&name).is_some_and(|pid| gone(pid, &path)) {
            continue;
        }
        // Beside a take there may be the piece of it the live words heard.
        if name.starts_with("wrat-rec-") && !name.ends_with(".live.wav") {
            keep(&path);
        } else if path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().to_string()
}

/// When a take began: `wrat-rec-<when>-<pid>-<n>.wav`.
fn stamp_of(name: &str) -> Option<u64> {
    name.strip_prefix("wrat-rec-")?
        .split('-')
        .next()?
        .parse()
        .ok()
}

/// Which run left this file, for the kinds of files wrat works with.
fn pid_of(name: &str) -> Option<u32> {
    const DATED: [&str; 2] = ["wrat-rec-", "wrat-file-"];
    const OTHERS: [&str; 7] = [
        "wrat-meter-",
        "wrat-access-",
        "wrat-check-",
        "wrat-times-",
        "wrat-piece-",
        "wrat-mlx-",
        "wrat-parakeet-",
    ];
    let after = |kinds: &[&str]| kinds.iter().find_map(|kind| name.strip_prefix(kind));
    let (rest, nth) = after(&DATED)
        .map(|rest| (rest, 1))
        .or_else(|| after(&OTHERS).map(|rest| (rest, 0)))?;
    rest.split(['-', '.']).nth(nth)?.parse().ok()
}

/// Whether the run with this pid is over.
fn gone(pid: u32, path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = path;
        !wrat_core::daemon::pid_alive(pid as i32)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if cfg!(target_os = "linux") {
            return !Path::new(&format!("/proc/{pid}")).exists();
        }
        // No way to ask: nothing is still being written after a day.
        const DAY: std::time::Duration = std::time::Duration::from_secs(86_400);
        std::fs::metadata(path)
            .and_then(|m| m.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > DAY))
    }
}

/// Move `path` into the recordings folder under a free name that starts with
/// `stem`. If that cannot be done it stays where it is.
fn shift(path: &Path, stem: &str, ext: &str) -> PathBuf {
    let dir = history::ensure_recordings_dir();
    let mut to = dir.join(format!("{stem}.{ext}"));
    let mut n = 1;
    while to.exists() {
        n += 1;
        to = dir.join(format!("{stem}-{n}.{ext}"));
    }
    if std::fs::rename(path, &to).is_ok() {
        return to;
    }
    match std::fs::copy(path, &to) {
        Ok(_) => {
            wrat_core::private::tighten(&to);
            let _ = std::fs::remove_file(path);
            to
        }
        Err(_) => {
            let _ = std::fs::remove_file(&to);
            path.to_path_buf()
        }
    }
}

fn length(wav: &Path) -> f32 {
    let bytes = std::fs::metadata(wav).map(|m| m.len()).unwrap_or(0);
    bytes.saturating_sub(HEADER) as f32 / RATE
}

/// Say in the header how much sound there is: it is only as new as the last
/// time the file was seen to.
fn mend(wav: &Path) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(wav)?;
    let mut head = [0u8; HEADER as usize];
    f.read_exact(&mut head)?;
    if &head[..4] != b"RIFF" || &head[36..40] != b"data" {
        return Err(std::io::Error::other("not a recording"));
    }
    let data = (f.metadata()?.len() - HEADER) & !1;
    f.seek(SeekFrom::Start(4))?;
    f.write_all(&((HEADER - 8 + data) as u32).to_le_bytes())?;
    f.seek(SeekFrom::Start(40))?;
    f.write_all(&(data as u32).to_le_bytes())
}
