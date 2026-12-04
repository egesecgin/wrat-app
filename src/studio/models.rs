//! The model library: each model of the chosen engine with its size, what it
//! is good at and where it stands; one click downloads it (progress, cancel),
//! uses it, or deletes it. Also the engine's runtime (Install) and a cloud
//! engine's key. Used by the Speech page and the first-run setup.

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
            Ok(()) => self.note = format!("{} deleted", short_name(id)),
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
        let id = if self.setup.is_some() {
            self.setup_engine()
        } else {
            self.engine_id()
        };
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
                match result {
                    Ok(()) => {
                        self.use_model(&dl.engine, &dl.model_id);
                        self.note = format!("{} is ready", short_name(&dl.model_id));
                    }
                    Err(why) if why == library::CANCELLED => {}
                    Err(why) => {
                        self.lib.failed = Some((dl.engine.clone(), dl.model_id.clone(), why))
                    }
                }
                self.models = engine::models(&self.engine_id());
            }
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

/// "whisper-large-v3-turbo" for "mlx-community/whisper-large-v3-turbo".
pub(super) fn short_name(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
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
    about.push_str(&format!(" · {}", m.host));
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
            .child(
                row()
                    .key("track")
                    .role("progressbar")
                    .label(format!("Downloading {}", m.label))
                    .w(110.0)
                    .h(4.0)
                    .radius(2.0)
                    .fill(t.control_track)
                    .child(
                        el().key("fill")
                            .h(4.0)
                            .min_w(4.0)
                            .grow(done.max(0.001))
                            .radius(2.0)
                            .fill(p.accent),
                    )
                    .child(el().key("rest").h(4.0).grow((1.0 - done).max(0.0))),
            )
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
                            s.note = format!("{} is in use", short_name(&id));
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
            text(m.label.clone())
                .key("label")
                .font(type_::BODY)
                .color(t.text),
        )
        .children(recommended.then(|| pill("recommended", "Recommended", t.text_secondary)));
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
        .label(m.label.clone())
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
                        .color(rune::oklch(if p.dark { 0.75 } else { 0.55 }, 0.17, 40.0))
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(button_tx(
                    p,
                    "retry",
                    "Retry",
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
                "Retry"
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
        let id = if s.setup.is_some() {
            s.setup_engine()
        } else {
            s.engine_id()
        };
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
        let about = if from_env { provider.env_key } else { "saved" };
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
        let engine = if s.setup.is_some() {
            s.setup_engine()
        } else {
            s.engine_id()
        };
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
    .child(get)
}
