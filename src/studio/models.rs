//! The model library: each model of the chosen engine with its size, what it
//! is good at and where it stands; one click downloads it (progress, cancel),
//! uses it, or deletes it. Also the engine's runtime (Install), a cloud
//! engine's key, and the few choices most people need, named by what they
//! mean. Used by the Speech page and the first-run setup.

use super::controls::*;
use super::*;
use wrat_core::engine::library::{self, Model, State as Have};

/// What the library remembers between frames.
#[derive(Default)]
pub struct Library {
    /// Every model shows, not only the short list.
    pub all: bool,
    /// The last download that failed: (engine, model, why in one line).
    pub failed: Option<(String, String, String)>,
    /// An engine being installed, and why the last install failed.
    pub install: Option<wrat_core::onboard::InstallJob>,
    pub install_failed: Option<String>,
    /// The model asked for, (engine, id): it is used from the moment it is
    /// here. Kept in a file, so quitting halfway only puts it off.
    pub want: Option<(String, String)>,
    /// It is here, and waits for the take going on to end.
    landed: Option<(String, String)>,
    /// No connection: when to try again.
    retry: Option<std::time::Instant>,
    /// The language this Mac is set to, asked once.
    system_lang: Option<String>,
}

/// How long a download that lost its connection waits.
const RETRY: Duration = Duration::from_secs(30);

/// What Whistle understands.
const WHISTLE_LANGS: [&str; 7] = ["en", "de", "fr", "es", "it", "nl", "pl"];
/// What the 25-language Parakeet understands.
const PARAKEET_LANGS: [&str; 25] = [
    "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt",
    "pl", "pt", "ro", "sk", "sl", "es", "sv", "ru", "uk",
];

/// Whether this model understands the language.
pub(super) fn speaks(engine: &str, m: &Model, lang: &str) -> bool {
    match (engine, m.languages) {
        (_, "English") => lang == "en",
        ("whistle", _) => WHISTLE_LANGS.contains(&lang),
        ("parakeet", _) => PARAKEET_LANGS.contains(&lang),
        _ => true,
    }
}

/// One of the few choices most people need.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Offer {
    /// "best", "small", "many" or "now".
    pub key: &'static str,
    /// What it means: "Best on this Mac".
    pub title: &'static str,
    pub engine: String,
    pub id: String,
}

fn want_file() -> Option<std::path::PathBuf> {
    Some(Config::path()?.with_file_name("model.want"))
}

/// The error is about the connection, so later may well be better.
fn passing(why: &str) -> bool {
    ["Could not reach", "broke off", "stopped early"]
        .iter()
        .any(|w| why.contains(w))
}

/// The language macOS is set to ("de"), or English when it won't say.
fn system_language() -> String {
    let said = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    first_language(&said).unwrap_or_else(|| "en".into())
}

/// "de" from `( "de-CH", "en-US" )`.
fn first_language(said: &str) -> Option<String> {
    let code: String = said
        .chars()
        .skip_while(|c| !c.is_ascii_lowercase())
        .take_while(|c| c.is_ascii_lowercase())
        .collect();
    (code.len() == 2).then_some(code)
}

impl Studio {
    /// Fetch `id`, pinned and checked. One download at a time.
    pub fn download_model(&mut self, engine: &str, id: &str, tx: &mut Tx) {
        if self.download.is_some() {
            return;
        }
        self.lib.failed = None;
        self.note.clear();
        let Some(m) = library::list(engine).into_iter().find(|m| m.id == id) else {
            return;
        };
        if m.state == Have::ByTool {
            // Parakeet: its own tool fetches it on first use.
            self.use_model(engine, id);
            self.warm = Some(wrat_core::onboard::spawn_warm(
                engine.to_string(),
                id.to_string(),
            ));
            tx.wake_after(Duration::from_millis(300));
            return;
        }
        match library::download(engine, id) {
            Ok(dl) => {
                self.download = Some(dl);
                tx.wake_after(Duration::from_millis(120));
            }
            Err(why) => self.lib.failed = Some((engine.to_string(), id.to_string(), why)),
        }
    }

    /// The language takes are in: the one set, else this Mac's.
    pub(super) fn spoken(&self) -> &str {
        match self.cfg.language_label() {
            "auto" => self.lib.system_lang.as_deref().unwrap_or("en"),
            set => set,
        }
    }

    pub(super) fn ask_system_language(&mut self) {
        if self.lib.system_lang.is_none() {
            self.lib.system_lang = Some(system_language());
        }
    }

    /// A take started now would be understood by this: the engine and model
    /// chosen, if they can; else the best that is on this Mac.
    pub(super) fn can_hear(&self) -> Option<(String, String)> {
        let works = |id: &str| engine::check(id, self.cfg.api_key_for(id).as_deref()).is_ok();
        let chosen = self.engine_id();
        if works(&chosen) {
            let model = self.cfg.model_for(&chosen);
            if engine::is_cloud(&chosen) {
                if self.cfg.engine == chosen {
                    return Some((chosen, model));
                }
            } else if self.is_here(&chosen, &model) {
                return Some((chosen, model));
            }
        }
        ["mlx", "parakeet", "whispercpp", "whistle"]
            .into_iter()
            .filter(|e| works(e))
            .find_map(|e| {
                library::list(e)
                    .into_iter()
                    .rfind(|m| m.ready() && speaks(e, m, self.spoken()))
                    .map(|m| (e.to_string(), m.id))
            })
    }

    /// The model is on this Mac and understands the language.
    pub(super) fn is_here(&self, engine: &str, id: &str) -> bool {
        library::list(engine)
            .iter()
            .any(|m| m.id == id && m.ready() && speaks(engine, m, self.spoken()))
    }

    /// The choice in use can't hear, and something here can: use that.
    pub(super) fn settle(&mut self) {
        let Some((engine, id)) = self.can_hear() else {
            return;
        };
        if self.cfg.engine != engine || self.cfg.model_for(&engine) != id {
            self.cfg.engine = engine.clone();
            self.use_model(&engine, &id);
        }
    }

    /// The choices worth showing first, best first.
    pub(super) fn offers(&self) -> Vec<Offer> {
        let offer = |key, title, engine: &str, id: &str| Offer {
            key,
            title,
            engine: engine.into(),
            id: id.into(),
        };
        let best = library::recommended("whispercpp");
        let mut out = vec![offer("best", "Best on this Mac", "whispercpp", best)];
        let whistle = library::list("whistle")
            .iter()
            .any(|m| speaks("whistle", m, self.spoken()));
        if whistle {
            out.push(offer("small", "Smallest", "whistle", "whistle"));
        }
        if best != "base" {
            out.push(if whistle {
                offer("many", "Small, most languages", "whispercpp", "base")
            } else {
                offer("small", "Smallest", "whispercpp", "base")
            });
        }
        out
    }

    /// Use this from now on: at once if it is here, else as soon as it is.
    pub(super) fn choose(&mut self, engine: &str, id: &str) {
        self.lib.failed = None;
        self.note.clear();
        let state = library::list(engine)
            .into_iter()
            .find(|m| m.id == id)
            .map(|m| (m.ready(), m.state == Have::ByTool));
        if let Some((false, true)) = state {
            // Parakeet: its own tool fetches it on first use.
            self.set_want(None);
            self.cfg.engine = engine.to_string();
            self.use_model(engine, id);
            self.warm = Some(wrat_core::onboard::spawn_warm(
                engine.to_string(),
                id.to_string(),
            ));
            self.wake();
            return;
        }
        if let Some((true, _)) = state {
            self.set_want(None);
            self.cfg.engine = engine.to_string();
            self.use_model(engine, id);
            return;
        }
        self.set_want(Some((engine.to_string(), id.to_string())));
        self.lib.retry = None;
        // One download at a time: another one makes way.
        if self
            .download
            .as_ref()
            .is_some_and(|d| d.engine != engine || d.model_id != id)
        {
            self.cancel_download();
        }
        self.tend_models();
    }

    /// What is wanted, or nothing any more; in the file too.
    pub(super) fn set_want(&mut self, want: Option<(String, String)>) {
        if self.lib.want == want {
            return;
        }
        if let Some(file) = want_file() {
            let _ = match &want {
                Some((engine, id)) => std::fs::write(file, format!("{engine}\n{id}\n")),
                None => std::fs::remove_file(file),
            };
        }
        self.lib.want = want;
        self.lib.retry = None;
    }

    /// Pick up a download that quitting cut short.
    pub fn resume_models(&mut self) {
        let Some(said) = want_file().and_then(|f| std::fs::read_to_string(f).ok()) else {
            return;
        };
        let mut lines = said.lines().map(str::to_string);
        if let (Some(engine), Some(id)) = (lines.next(), lines.next()) {
            self.lib.want = Some((engine, id));
            self.tend_models();
        }
    }

    /// Move what is wanted along: start its download, wait out a lost
    /// connection, and switch to it once no take is going on.
    pub fn tend_models(&mut self) {
        let busy = matches!(
            self.status.phase,
            Phase::Recording | Phase::Transcribing { .. }
        );
        if !busy && let Some((engine, id)) = self.lib.landed.take() {
            self.cfg.engine = engine.clone();
            self.use_model(&engine, &id);
            self.note = format!("Now using {}", nice_name(&id));
        }
        let waiting = self
            .lib
            .retry
            .is_some_and(|at| at > std::time::Instant::now());
        if self.download.is_some() || waiting {
            return;
        }
        let Some((engine, id)) = self.lib.want.clone() else {
            return;
        };
        self.lib.retry = None;
        if library::list(&engine)
            .iter()
            .any(|m| m.id == id && m.ready())
        {
            self.set_want(None);
            self.lib.landed = Some((engine, id));
            return self.tend_models();
        }
        match library::download(&engine, &id) {
            Ok(dl) => {
                self.lib.failed = None;
                self.download = Some(dl);
                self.wake();
            }
            Err(why) => {
                self.set_want(None);
                self.lib.failed = Some((engine, id, why));
            }
        }
    }

    /// Something outside the view changed: run a frame, and so the poll.
    fn wake(&self) {
        if let Some(me) = &self.me {
            me.update(|_: &mut Studio, tx: &mut Tx| tx.wake_after(Duration::from_millis(120)));
        }
    }

    /// Stop fetching what was asked for.
    pub(super) fn stop_fetching(&mut self) {
        self.set_want(None);
        self.lib.failed = None;
        self.cancel_download();
    }

    pub fn cancel_download(&mut self) {
        if let Some(dl) = &self.download {
            dl.cancel();
        }
    }

    /// This model, for this engine, from now on. An engine not chosen yet
    /// becomes this one.
    pub fn use_model(&mut self, engine: &str, id: &str) {
        if self.cfg.engine.is_empty() {
            self.cfg.engine = engine.to_string();
        }
        self.cfg.models.insert(engine.to_string(), id.to_string());
        self.models = engine::models(&self.engine_id());
        self.changed();
    }

    pub fn delete_model(&mut self, engine: &str, id: &str) {
        if self.download.as_ref().is_some_and(|d| d.model_id == id) {
            return;
        }
        match library::delete(engine, id) {
            Ok(()) => self.note = format!("{} deleted", nice_name(id)),
            Err(why) => self.note = why,
        }
        self.models = engine::models(&self.engine_id());
    }

    /// Install what the engine runs on (uv, pipx or Homebrew), in the
    /// background.
    pub fn install_engine(&mut self, tx: &mut Tx) {
        if self.lib.install.is_some() {
            return;
        }
        let id = self.engine_id();
        let Some((bin, args)) = wrat_core::onboard::install_command(&id) else {
            return;
        };
        self.lib.install_failed = None;
        self.lib.install = Some(wrat_core::onboard::spawn_install(
            format!("{bin} {}", args.join(" ")),
            bin,
            args,
        ));
        tx.wake_after(Duration::from_millis(300));
    }

    /// Between frames: a download or an install that finished.
    pub(super) fn follow_library(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        if let Some(dl) = self.download.clone() {
            tx.wake_after(Duration::from_millis(120));
            changed = true;
            if let Some(result) = dl.finished() {
                self.download = None;
                let this = (dl.engine.clone(), dl.model_id.clone());
                let wanted = self.lib.want.as_ref() == Some(&this);
                match result {
                    Ok(()) if wanted => {
                        self.set_want(None);
                        self.lib.landed = Some(this);
                    }
                    Ok(()) => {
                        self.use_model(&dl.engine, &dl.model_id);
                        self.note = format!("{} is ready", nice_name(&dl.model_id));
                    }
                    Err(why) if why == library::CANCELLED => {
                        if wanted {
                            self.set_want(None);
                        }
                    }
                    Err(why) => {
                        if wanted && passing(&why) {
                            self.lib.retry = Some(std::time::Instant::now() + RETRY);
                        } else if wanted {
                            self.set_want(None);
                        }
                        self.lib.failed = Some((this.0, this.1, why));
                    }
                }
                self.models = engine::models(&self.engine_id());
            }
        }
        if self.lib.want.is_some() || self.lib.landed.is_some() {
            tx.wake_after(Duration::from_millis(if self.download.is_some() {
                120
            } else {
                1000
            }));
            let before = (self.download.is_some(), self.lib.landed.is_some());
            self.tend_models();
            changed |= before != (self.download.is_some(), self.lib.landed.is_some());
        }
        if let Some(job) = &self.lib.install {
            tx.wake_after(Duration::from_millis(300));
            changed = true;
            if let Some(result) = job.finished() {
                let last = job.log.lock().ok().and_then(|l| l.last().cloned());
                self.lib.install = None;
                match result {
                    Ok(()) => {
                        self.note = format!("{} is installed", engine::label(&self.engine_id()))
                    }
                    Err(why) => {
                        self.lib.install_failed =
                            Some(last.filter(|l| !l.trim().is_empty()).unwrap_or(why))
                    }
                }
            }
        }
        changed
    }
}

/// A model by a name people can say: "Whisper large v3 turbo" for
/// "large-v3-turbo-q5_0".
pub(super) fn nice_name(id: &str) -> String {
    let id = id.rsplit('/').next().unwrap_or(id);
    if id == "whistle" {
        return "Whistle".into();
    }
    if let Some(rest) = id.strip_prefix("parakeet-") {
        // The size every copy of it has; the version is what tells them apart.
        let rest = rest.strip_prefix("tdt-0.6b-").unwrap_or(rest);
        return format!("Parakeet {}", rest.replace('-', " "));
    }
    let base = id
        .strip_prefix("whisper-")
        .unwrap_or(id)
        .trim_end_matches("-mlx");
    let (base, compact) = match base.find("-q") {
        Some(at) if base[at + 2..].starts_with(|c: char| c.is_ascii_digit()) => (&base[..at], true),
        _ => (base, false),
    };
    let (base, english) = match base.strip_suffix(".en") {
        Some(b) => (b, true),
        None => (base, false),
    };
    let known = ["tiny", "base", "small", "medium", "large", "distil"]
        .iter()
        .any(|k| base.starts_with(k));
    if !known {
        return id.to_string();
    }
    let mut name = format!("Whisper {}", base.replace('-', " "));
    if english {
        name.push_str(", English");
    }
    if compact {
        name.push_str(", compact");
    }
    name
}

/// What a choice costs and covers: "574 MB · 99 languages".
fn offer_facts(o: &Offer) -> String {
    if engine::is_cloud(&o.engine) {
        return "Online, with your key".into();
    }
    match library::list(&o.engine).iter().find(|m| m.id == o.id) {
        Some(m) => {
            let size = match m.state {
                Have::Ready { on_disk, .. } if on_disk > 0 => on_disk,
                _ => m.bytes,
            };
            format!("{} · {}", library::size(size), m.languages)
        }
        None => String::new(),
    }
}

/// One choice as a card to click: what it means, what it costs, its
/// technical name small, and where it stands.
pub(super) fn offer_card(
    s: &Studio,
    p: Ink,
    o: &Offer,
    on: bool,
    pick: impl Fn(&mut Studio) + 'static,
) -> El {
    let t = p.t;
    let here = library::list(&o.engine)
        .iter()
        .any(|m| m.id == o.id && m.ready())
        || engine::is_cloud(&o.engine);
    let coming = s
        .download
        .as_ref()
        .filter(|d| d.engine == o.engine && d.model_id == o.id);
    let wanted = s
        .lib
        .want
        .as_ref()
        .is_some_and(|w| w.0 == o.engine && w.1 == o.id);
    let used = here && s.engine_id() == o.engine && s.cfg.model_for(&o.engine) == o.id;
    let state: Option<(String, Color)> = if let Some(dl) = coming {
        Some((
            format!("{:.0}%", dl.progress().unwrap_or(0.0) * 100.0),
            p.tint,
        ))
    } else if wanted {
        Some(("Waiting".into(), amber(p)))
    } else if used {
        Some(("In use".into(), green(p)))
    } else if here {
        Some(("On this Mac".into(), t.text_secondary))
    } else {
        None
    };
    col()
        .key(format!("offer-{}", o.key))
        .role("radio")
        .label(format!(
            "{}, {}, {}",
            o.title,
            offer_facts(o),
            nice_name(&o.id)
        ))
        .checked(on)
        .focusable(true)
        .px(14.0)
        .py(12.0)
        .gap(10.0)
        .radius(radius::LG)
        .fill(if on {
            p.accent.alpha(if p.dark { 0.13 } else { 0.09 })
        } else {
            t.card
        })
        .border(
            if on { 1.5 } else { p.hair },
            if on { p.accent } else { t.card_border },
        )
        .hover(if on { Color::TRANSPARENT } else { t.hover })
        .on_press(pick)
        .child(
            row()
                .key("line")
                .gap(12.0)
                .center_y()
                .child(radio_dot(p, on))
                .child(
                    col()
                        .key("words")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(o.title)
                                .key("title")
                                .font(TextStyle::new(14.0, 600.0))
                                .color(t.text)
                                .truncate(),
                        )
                        .child(
                            text(format!("{} · {}", offer_facts(o), nice_name(&o.id)))
                                .key("facts")
                                .font(TextStyle::new(12.0, 400.0))
                                .color(t.text_secondary)
                                .truncate(),
                        ),
                )
                .children(state.map(|(words, tint)| {
                    text(words)
                        .key("state")
                        .font(TextStyle::new(12.0, 550.0).features("'tnum' 1"))
                        .color(tint)
                })),
        )
        .children(coming.map(|dl| {
            progress(
                p,
                &format!("Downloading {}", nice_name(&o.id)),
                dl.progress().unwrap_or(0.0) as f32,
            )
        }))
}

/// What a failed or waiting download says, in words for someone who has
/// never seen one: the first line, and whether it comes back by itself.
pub(super) fn fetch_trouble(s: &Studio) -> Option<(String, bool)> {
    let (_, _, why) = s.lib.failed.as_ref()?;
    if s.lib.want.is_some() && passing(why) {
        return Some(("No connection. It goes on when there is one.".into(), true));
    }
    Some((why.clone(), false))
}

/// The sidebar's quiet line about a model on its way.
pub(super) fn fetching(s: &Studio, p: Ink) -> Option<El> {
    let (id, done) = match (&s.download, &s.lib.want) {
        (Some(dl), _) => (dl.model_id.clone(), dl.progress().map(|d| d as f32)),
        (None, Some((_, id))) => (id.clone(), None),
        _ => return None,
    };
    let trouble = fetch_trouble(s).filter(|_| s.download.is_none());
    let says = match (&trouble, done) {
        (Some(_), _) => "Waiting for a connection".to_string(),
        (_, Some(d)) => format!("{:.0}% of the model", d * 100.0),
        _ => "Getting the model".to_string(),
    };
    Some(
        col()
            .key("fetching")
            .role("button")
            .label(format!("{}, {says}", nice_name(&id)))
            .focusable(true)
            .px(9.0)
            .py(8.0)
            .gap(6.0)
            .radius(radius::MD)
            .hover(p.t.hover)
            .press(p.t.press)
            .on_press(|s: &mut Studio| s.go(Tab::Engine))
            .child(
                text(says)
                    .key("fetching-says")
                    .font(TextStyle::new(11.5, 500.0).features("'tnum' 1"))
                    .color(p.t.text_secondary)
                    .truncate(),
            )
            .children(done.map(|d| progress(p, "Downloading a speech model", d))),
    )
}

/// Models worth showing: the short list, the recommended one, and any that
/// is here, on its way, or just failed; or all of them.
pub(super) fn shown_models(s: &Studio, engine: &str, all: bool) -> Vec<Model> {
    let recommended = library::recommended(engine);
    let busy = s.download.as_ref().map(|d| d.model_id.clone());
    let failed = s.lib.failed.as_ref().map(|f| f.1.clone());
    library::list(engine)
        .into_iter()
        .filter(|m| {
            all || m.featured
                || m.ready()
                || m.id == recommended
                || Some(&m.id) == busy.as_ref()
                || Some(&m.id) == failed.as_ref()
        })
        .collect()
}

/// One model: name, what it is, and what can be done with it now.
pub(super) fn model_row(s: &Studio, p: Ink, engine: &str, m: &Model, i: usize) -> El {
    let t = p.t;
    let in_use = s.cfg.engine == engine && s.cfg.model_for(engine) == m.id
        || (s.cfg.engine.is_empty() && s.engine_id() == engine && s.cfg.model_for(engine) == m.id);
    let recommended = library::recommended(engine) == m.id;
    let short = m.id.rsplit('/').next().unwrap_or(&m.id).to_string();
    let mut about = m.summary();
    if let Have::Ready { on_disk, .. } = m.state
        && on_disk > 0
    {
        about = format!(
            "{} on disk · {} · {}",
            library::size(on_disk),
            m.languages,
            m.speed.word()
        );
    }
    about.push_str(&format!(" · {short}"));
    let (e, id) = (engine.to_string(), m.id.clone());
    let downloading = s
        .download
        .as_ref()
        .filter(|d| d.model_id == m.id && d.engine == engine);
    let control: El = if let Some(dl) = downloading {
        let done = dl.progress().unwrap_or(0.0) as f32;
        row()
            .key("progress")
            .gap(space::S2)
            .center_y()
            .child(el().key("bar").w(110.0).child(progress(
                p,
                &format!("Downloading {}", m.label),
                done,
            )))
            .child(
                text(format!("{:.0}%", done * 100.0))
                    .key("percent")
                    .w(34.0)
                    .font(TextStyle::new(12.0, 500.0).features("'tnum' 1"))
                    .color(t.text_secondary),
            )
            .child(button(p, "cancel-download", "Cancel", |s: &mut Studio| {
                s.cancel_download()
            }))
    } else {
        match &m.state {
            Have::Ready { removable, .. } => {
                let mut side = row().key("side").gap(space::S2).center_y();
                if *removable && !in_use {
                    let (e, id) = (e.clone(), id.clone());
                    side = side.child(small_button(
                        p,
                        "delete",
                        "Delete",
                        move |s: &mut Studio| s.delete_model(&e, &id),
                    ));
                }
                if in_use {
                    side.child(pill("in-use", "In use", p.accent))
                } else {
                    side.child(button_tx(
                        p,
                        "use",
                        "Use",
                        move |s: &mut Studio, _: &mut Tx| {
                            s.use_model(&e, &id);
                            s.note = format!("Now using {}", nice_name(&id));
                        },
                    ))
                }
            }
            _ => {
                let busy = s.download.is_some();
                let go = move |s: &mut Studio, tx: &mut Tx| s.download_model(&e, &id, tx);
                if busy {
                    quiet_button(p, "download", "Download")
                } else if recommended {
                    primary_button_tx(p, "download", "Download", go)
                } else {
                    button_tx(p, "download", "Download", go)
                }
            }
        }
    };
    let title = row()
        .key("title")
        .gap(space::S2)
        .center_y()
        .child(
            text(nice_name(&m.id))
                .key("label")
                .font(type_::BODY)
                .color(t.text)
                .truncate(),
        )
        .children(recommended.then(|| pill("recommended", "Best here", t.text_secondary)));
    let words = col()
        .key("words")
        .gap(1.0)
        .grow(1.0)
        .min_w(0.0)
        .child(title)
        .child(
            text(about)
                .key("about")
                .font(TextStyle::new(11.5, 400.0))
                .color(t.text_secondary)
                .truncate(),
        );
    let line = row()
        .key("line")
        .min_h(52.0)
        .px(space::S3)
        .gap(space::S3)
        .center_y()
        .child(words)
        .child(control);
    let failed = s
        .lib
        .failed
        .as_ref()
        .filter(|f| f.0 == engine && f.1 == m.id);
    let mut block = col()
        .key(format!("model{i}"))
        .label(nice_name(&m.id))
        .child(line);
    if let Some((_, _, why)) = failed {
        let (e, id) = (engine.to_string(), m.id.clone());
        block = block.child(
            row()
                .key("failed")
                .px(space::S3)
                .pb(10.0)
                .gap(space::S2)
                .center_y()
                .child(
                    text(why.clone())
                        .key("why")
                        .font(TextStyle::new(12.0, 450.0))
                        .color(amber(p))
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(button_tx(
                    p,
                    "retry",
                    "Try again",
                    move |s: &mut Studio, tx: &mut Tx| s.download_model(&e, &id, tx),
                )),
        );
    }
    block
}

/// The library as a card's rows, and the size of everything downloaded.
pub(super) fn library_rows(s: &Studio, p: Ink, engine: &str) -> Vec<El> {
    let shown = shown_models(s, engine, s.lib.all);
    let total = library::list(engine).len();
    let mut rows: Vec<El> = shown
        .iter()
        .enumerate()
        .map(|(i, m)| model_row(s, p, engine, m, i))
        .collect();
    if total > shown.len() || s.lib.all {
        let words = if s.lib.all {
            "Fewer models".to_string()
        } else {
            format!("All {total} models")
        };
        rows.push(
            row()
                .key("more-row")
                .px(space::S3)
                .py(8.0)
                .child(small_button(p, "more", &words, |s: &mut Studio| {
                    s.lib.all = !s.lib.all
                })),
        );
    }
    rows
}

/// What the engine runs on, when it is not here: Install, and how it goes.
pub(super) fn runtime_row(s: &Studio, p: Ink, engine: &str, missing: &engine::Missing) -> El {
    if let Some(job) = &s.lib.install {
        let last = job
            .log
            .lock()
            .ok()
            .and_then(|l| l.last().cloned())
            .unwrap_or_default();
        return setting(
            p,
            "runtime",
            &format!("Installing {}…", engine::label(engine)),
            &last,
            state_label_busy(p),
            None,
        );
    }
    match wrat_core::onboard::install_command(engine) {
        Some((bin, args)) => {
            let about = match &s.lib.install_failed {
                Some(why) => why.clone(),
                None => format!("{bin} {}", args.join(" ")),
            };
            let label = if s.lib.install_failed.is_some() {
                "Try again"
            } else {
                "Install"
            };
            setting(
                p,
                "runtime",
                &missing.message,
                &about,
                primary_button_tx(p, "install", label, |s: &mut Studio, tx: &mut Tx| {
                    s.install_engine(tx)
                }),
                None,
            )
        }
        None => engine_missing(p, "runtime", missing, "Open website", None),
    }
}

fn state_label_busy(p: Ink) -> El {
    text("Working…")
        .key("installing")
        .font(type_::LABEL)
        .color(p.t.text_secondary)
}

/// A cloud engine's key: a field while there is none, otherwise where it
/// comes from; and the provider's key page.
pub(super) fn cloud_key_row(s: &Studio, p: Ink, engine: &str) -> El {
    let Some(provider) = engine::cloud::provider(engine) else {
        return el().key("no-key");
    };
    let get = button_tx(p, "get-key", "Get a key", |s: &mut Studio, tx: &mut Tx| {
        let id = s.engine_id();
        if let Some(provider) = engine::cloud::provider(&id) {
            let url = if provider.key_url.contains("://") {
                provider.key_url.to_string()
            } else {
                format!("https://{}", provider.key_url)
            };
            let _ = tx.open_url(&url);
        }
    });
    let from_env = std::env::var(provider.env_key).is_ok_and(|k| !k.is_empty());
    if s.cfg.api_key_for(engine).is_some() && !s.key_editing {
        let about = if from_env { provider.env_key } else { "Saved" };
        let change = button(p, "change-key", "Replace", |s: &mut Studio| {
            s.key_editing = true;
            s.api_key = TextEdit::new("");
        });
        return setting(
            p,
            "key-set",
            "API key",
            about,
            row()
                .key("key-side")
                .gap(space::S2)
                .center_y()
                .children((!from_env).then_some(change))
                .child(get),
            None,
        );
    }
    let save = |s: &mut Studio| {
        let key = s.api_key.text.trim().to_string();
        if key.is_empty() {
            return;
        }
        let engine = s.engine_id();
        s.cfg.api_keys.insert(engine, key);
        s.api_key = TextEdit::new("");
        s.key_editing = false;
        s.note = "Key saved".into();
        s.changed();
    };
    field_row(
        p,
        "key-row",
        "API key",
        &s.api_key,
        &format!("{} API key", provider.label),
        true,
        |s: &mut Studio| &mut s.api_key,
        save,
    )
    .children((p.w >= 480.0 || s.api_key.text.trim().is_empty()).then_some(get))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_have_names_people_can_say() {
        for (id, name) in [
            ("large-v3-turbo-q5_0", "Whisper large v3 turbo, compact"),
            ("base.en", "Whisper base, English"),
            ("base", "Whisper base"),
            (
                "mlx-community/whisper-large-v3-turbo",
                "Whisper large v3 turbo",
            ),
            ("mlx-community/whisper-small-mlx", "Whisper small"),
            ("whistle", "Whistle"),
            ("whisper-1", "whisper-1"),
        ] {
            assert_eq!(nice_name(id), name);
        }
    }

    #[test]
    fn the_macs_language_is_read_from_its_list() {
        assert_eq!(
            first_language("(\n    \"de-CH\",\n    \"en-US\"\n)\n").as_deref(),
            Some("de")
        );
        assert_eq!(
            first_language("(\n    tr,\n    en\n)").as_deref(),
            Some("tr")
        );
        assert_eq!(first_language(""), None);
    }

    #[test]
    fn a_lost_connection_is_worth_another_try() {
        assert!(passing("Could not reach huggingface.co: dns"));
        assert!(passing("The download of base broke off"));
        assert!(!passing("base did not match its checksum and was deleted"));
        assert!(!passing("Could not write the file: no space"));
    }
}
