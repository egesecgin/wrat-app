use super::*;
use rune::{Env, Mods, Runtime};
use std::cell::Cell;

/// The app's own window size.
const REAL: (f32, f32) = (800.0, 620.0);
/// The smallest it can be made.
const SMALLEST: (f32, f32) = (720.0, 520.0);

thread_local! {
    /// The size of the test window, for scrolling things into it.
    static SIZE: Cell<(f32, f32)> = const { Cell::new(REAL) };
}

/// A window on made-up settings, at the real window size. Saves go to a
/// throwaway folder: this refuses to run unless HOME is one.
fn window() -> Runtime<Studio> {
    window_sized(REAL)
}

fn window_sized(size: (f32, f32)) -> Runtime<Studio> {
    crate::test_home();
    SIZE.with(|s| s.set(size));
    let mut cfg = Config::default();
    cfg.hotkey = Some("ctrl+shift".into());
    let mut s = Studio::new(cfg, Pixels::new(), rune::LiveText::new("0:00"));
    // Never the system's answers in a test: each test says what they are.
    s.probe_access = || (State::Allowed, true);
    s.access = (s.probe_access)();
    let mut rt = Runtime::new(s, view, size, Env::new(true, 2.0));
    rt.on_key = Some(on_key);
    rt.frame(0.0);
    rt
}

/// Scroll the page until `key` is in the window, the way a person gets
/// there, and say where it is.
fn reveal(rt: &mut Runtime<Studio>, key: &str) -> (f32, f32) {
    let (w, h) = SIZE.with(Cell::get);
    for _ in 0..80 {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key:?} on the page"));
        let step = if y > h - 24.0 {
            -60.0
        } else if y < 24.0 {
            60.0
        } else {
            return (x, y);
        };
        rt.wheel(w * 0.6, h * 0.5, step);
        rt.frame(1.0 / 60.0);
    }
    panic!("could not scroll {key:?} into the window");
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = reveal(rt, key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<Studio>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

#[test]
fn the_sidebar_and_the_look_controls_do_what_they_say() {
    let mut rt = window();
    click(&mut rt, "look");
    assert_eq!(rt.state.tab, Tab::Look);
    for (id, _) in viz::VIEWS {
        click(&mut rt, &format!("views/{id}"));
        assert_eq!(rt.state.cfg.desk.viz, id);
    }
    click(&mut rt, "swatches/ice");
    assert_eq!(rt.state.cfg.theme, "ice");
    click(&mut rt, "surprise");
    assert!(rt.state.cfg.randomize);
    // Picking a view by hand is a decision: surprise steps aside.
    click(&mut rt, "views/bars");
    assert!(!rt.state.cfg.randomize);
    click(&mut rt, "mode-control/segments/stage");
    assert_eq!(rt.state.cfg.desk.mode, "stage");
    assert!(rt.find("size-control/segments/large").is_none(), "capsule settings hide in display mode");
    click(&mut rt, "mode-control/segments/pill");
    // And it was written: a fresh read sees the same look.
    let on_disk = Config::load();
    assert_eq!((on_disk.desk.viz.as_str(), on_disk.theme.as_str(), on_disk.desk.mode.as_str()), ("bars", "ice", "pill"));
}

/// Nothing runs off the right edge, down to the smallest window.
#[test]
fn the_pages_fit_the_window() {
    for size in [REAL, SMALLEST] {
        let mut rt = window_sized(size);
        for tab in ["home", "history", "look", "engine", "shortcuts", "cleanup", "access"] {
            click(&mut rt, tab);
            let (page, _) = rt.presented(&format!("content-{:?}", rt.state.tab)).expect("page");
            assert!(page[0] + page[2] <= size.0 + 0.5, "{tab} at {size:?}: {page:?}");
            if matches!(tab, "home" | "look") {
                let (graph, _) = rt.presented("preview-graph").expect("graph");
                assert!(graph[0] + graph[2] <= page[0] + page[2] - 20.0, "{tab} graph at {size:?}: {graph:?} in {page:?}");
                assert!(graph[2] > 200.0);
            }
        }
    }
}

#[test]
fn the_recorder_takes_any_key() {
    let mut rt = window();
    click(&mut rt, "shortcuts");
    click(&mut rt, "recorder1");
    assert_eq!(rt.state.capturing, Some(1));
    // cmd+shift+K: a terminal never sees the cmd.
    press(&mut rt, Key::Command('k'), Mods { cmd: true, shift: true, ..Mods::default() });
    assert_eq!(rt.state.capturing, None);
    if cfg!(target_os = "macos") {
        assert_eq!(rt.state.cfg.hotkey_desktop.as_deref(), Some("cmd+shift+k"));
    }
    // A function key alone, a letter alone, an arrow with a modifier.
    click(&mut rt, "recorder2");
    press(&mut rt, Key::Function(18), Mods::default());
    assert_eq!(rt.state.cfg.hotkey_both.as_deref(), Some("f18"));
    click(&mut rt, "recorder3");
    press(&mut rt, Key::Text("j".into()), Mods::default());
    assert_eq!(rt.state.cfg.hotkey_command.as_deref(), Some("j"));
    click(&mut rt, "recorder3");
    press(&mut rt, Key::Right, Mods { alt: true, ..Mods::default() });
    assert_eq!(rt.state.cfg.hotkey_command.as_deref(), Some("alt+right"));
    // Esc leaves it as it was; rebinding a combo moves it between slots.
    click(&mut rt, "recorder3");
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.capturing, None);
    assert_eq!(rt.state.cfg.hotkey_command.as_deref(), Some("alt+right"));
    click(&mut rt, "recorder3");
    press(&mut rt, Key::Function(18), Mods::default());
    assert_eq!(rt.state.cfg.hotkey_command.as_deref(), Some("f18"));
    assert_eq!(rt.state.cfg.hotkey_both, None, "one combo, one job");
    // Every saved shortcut is one the listener can parse back.
    for slot in [&rt.state.cfg.hotkey, &rt.state.cfg.hotkey_desktop, &rt.state.cfg.hotkey_command] {
        assert!(slot.as_deref().and_then(Combo::parse).is_some(), "{slot:?}");
    }
    // The boxes line up whether or not a row has a remove button.
    let x = |rt: &Runtime<Studio>, key: &str| rt.presented(key).expect(key).0[0];
    assert_eq!(x(&rt, "recorder0"), x(&rt, "recorder3"));
    assert_eq!(x(&rt, "recorder2"), x(&rt, "recorder3"));
    // The others can be removed; the main one has no button for it.
    click(&mut rt, "clear3");
    assert_eq!(rt.state.cfg.hotkey_command, None);
    assert!(rt.find("clear0").is_none());
    // Closing the window mid-recording ends it, as Esc does.
    click(&mut rt, "recorder1");
    rt.state.end_capture();
    assert_eq!(rt.state.capturing, None);
}

#[test]
fn instructions_can_be_typed_and_saved() {
    let mut rt = window();
    // Writable whether or not the rewrite is on: what you wrote waits for it.
    click(&mut rt, "cleanup");
    assert!(rt.state.cfg.polish.backend.is_empty());
    click(&mut rt, "instructions");
    for ch in ["h", "i"] {
        press(&mut rt, Key::Text(ch.into()), Mods::default());
    }
    assert_eq!(rt.state.instructions.text, "hi");
    click(&mut rt, "save-instructions");
    assert_eq!(rt.state.cfg.polish.instructions, "hi");
}

/// The app's own window size, scrolled the way a person gets there: the
/// field spans its card, takes a click anywhere on it, and keeps what is
/// typed and pasted.
#[test]
fn instructions_work_at_the_real_window_size() {
    for size in [REAL, SMALLEST] {
        let mut rt = window_sized(size);
        rt.state.cfg.polish.backend = "groq".into();
        rt.state.cfg.api_keys.insert("groq".into(), "k".into());
        click(&mut rt, "cleanup");
        // Scroll until the whole field and its buttons are in the window.
        for _ in 0..40 {
            let (r, _) = rt.presented("save-instructions").expect("save button");
            if r[1] + r[3] < size.1 - 8.0 {
                break;
            }
            let (x, y) = (size.0 * 0.6, size.1 * 0.5);
            rt.wheel(x, y, -60.0);
            rt.frame(1.0 / 60.0);
        }
        let (field, _) = rt.presented("instructions-field").unwrap();
        let (input, _) = rt.presented("instructions").unwrap();
        let (save, _) = rt.presented("save-instructions").unwrap();
        let (block, _) = rt.presented("instructions-block").unwrap();
        // As wide as its card, with room for a few lines.
        assert!(field[2] > block[2] - 40.0, "field {field:?} in {block:?}");
        assert!(input[2] > field[2] - 30.0, "text {input:?} in field {field:?}");
        assert!(field[3] >= 60.0, "field {field:?}");
        // The buttons sit below it, not on it.
        assert!(save[1] >= field[1] + field[3] + 4.0, "save {save:?} under field {field:?}");
        // A click near the field's corner, away from any text, still focuses it.
        let (x, y) = (field[0] + field[2] - 6.0, field[1] + field[3] - 6.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        for ch in ["h", "i", " "] {
            press(&mut rt, Key::Text(ch.into()), Mods::default());
        }
        rt.paste("there");
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.instructions.text, "hi there");
        // A click inside the text puts the caret there, not at the end.
        let (input, _) = rt.presented("instructions").unwrap();
        rt.pointer_down(input[0] + 1.0, input[1] + 6.0);
        rt.pointer_up(input[0] + 1.0, input[1] + 6.0);
        rt.frame(1.0 / 60.0);
        press(&mut rt, Key::Text("o".into()), Mods::default());
        assert_eq!(rt.state.instructions.text, "ohi there");
        press(&mut rt, Key::Backspace, Mods::default());
        assert_eq!(rt.state.instructions.text, "hi there");
        click(&mut rt, "save-instructions");
        assert_eq!(rt.state.cfg.polish.instructions, "hi there");
        assert_eq!(Config::load().polish.instructions, "hi there");
        rt.state.cfg.polish.instructions.clear();
        rt.state.changed();
    }
}

#[test]
fn free_providers_take_a_key_and_list_free_models() {
    let mut rt = window();
    if std::env::var("OPENROUTER_API_KEY").is_ok() {
        return;
    }
    click(&mut rt, "cleanup");
    let (row, _) = rt.presented("free-tier").unwrap();
    for id in ["groq", "gemini", "openrouter", "nvidia", "mistral"] {
        let (chip, _) = rt.presented(&format!("run-on-{id}")).unwrap();
        assert!(chip[1] >= row[1] && chip[1] + chip[3] <= row[1] + row[3], "{id} is under the free tier");
    }
    click(&mut rt, "run-on-openrouter");
    assert_eq!(rt.state.cfg.polish.backend, "openrouter");
    assert!(rt.find("get-key").is_some());
    assert!(rt.find("free-only").is_some());
    click(&mut rt, "polish-key-row/field/input");
    rt.paste("sk-or-test");
    rt.frame(1.0 / 60.0);
    click(&mut rt, "polish-key-row/save");
    assert_eq!(rt.state.cfg.api_keys.get("openrouter").map(String::as_str), Some("sk-or-test"));
    assert!(rt.find("polish-key-row").is_none());
    assert!(rt.find("polish-key-set").is_some());
    click(&mut rt, "change-key");
    assert!(rt.find("polish-key-row").is_some(), "a saved key can be replaced");
    // Only OpenRouter has the filter.
    click(&mut rt, "run-on-groq");
    assert!(rt.find("free-only").is_none());
}

#[test]
fn permissions_have_a_page_of_their_own() {
    let mut rt = window();
    click(&mut rt, "access");
    assert_eq!(rt.state.tab, Tab::Access);
    for key in ["mic-state", "ax-state", "sys-state", "allow-sys", "open-sys", "reset-access"] {
        assert!(rt.find(key).is_some(), "{key}");
    }
    // Whatever is missing is named on the first page, one click from here.
    rt.state.probe_access = || (State::NotAsked, false);
    rt.state.cfg.auto_paste = true;
    click(&mut rt, "home");
    assert_eq!(rt.find("fix-access").is_some(), cfg!(target_os = "macos"), "missing: {:?}", rt.state.access_missing());
    click(&mut rt, "fix-access");
    assert_eq!(rt.state.tab, Tab::Access);
    // And once it is allowed, the first page says nothing about it.
    rt.state.probe_access = || (State::Allowed, true);
    click(&mut rt, "home");
    assert!(rt.find("fix-access").is_none());
}

#[test]
fn the_newer_settings_flip() {
    let mut rt = window();
    click(&mut rt, "look");
    click(&mut rt, "split-control/segments/two");
    assert!(rt.state.cfg.desk.split);
    click(&mut rt, "private");
    assert!(rt.state.cfg.desk.private);
    if cfg!(target_os = "macos") {
        click(&mut rt, "shortcuts");
        click(&mut rt, "sounds");
        assert!(rt.state.cfg.desk.sounds);
    }
    click(&mut rt, "hold");
    assert!(!rt.state.cfg.push_to_talk());
}

#[test]
fn speech_settings_show_what_applies() {
    let mut rt = window();
    click(&mut rt, "engine");
    assert!(rt.find("mic-pick").is_some());
    // System audio alone: no microphone to pick.
    click(&mut rt, "source-control/segments/desktop");
    assert_eq!(rt.state.cfg.source(), "desktop");
    assert!(rt.find("mic-pick").is_none());
    click(&mut rt, "source-control/segments/mic");
    assert!(rt.find("mic-pick").is_some());
    assert_eq!(language_name(rt.state.cfg.language_label()), "Automatic");
}

#[test]
fn history_keeps_whatever_number_of_days_is_set() {
    let mut rt = window();
    rt.state.cfg.keep_days = 14;
    click(&mut rt, "history");
    assert!(rt.find("keep-for-control/segments/14").is_some(), "14 days shows as 14 days");
    assert!(rt.find("keep-for-control/segments/30").is_some());
}

#[test]
fn clean_up_shows_what_its_backend_needs() {
    let mut rt = window();
    click(&mut rt, "cleanup");
    assert!(rt.find("polish-model-pick").is_none(), "off: nothing to choose");
    assert!(rt.find("voice/header/tag").is_some(), "off says so on how it writes");
    // Every provider is in sight; a click turns the rewrite on.
    click(&mut rt, "run-on-ollama");
    assert_eq!(rt.state.cfg.polish.backend, "ollama");
    assert!(rt.find("voice/header/tag").is_none());
    assert!(rt.find("style-email").is_some());
    assert!(rt.find("translate-pick").is_some());
    click(&mut rt, "style-email");
    assert_eq!(rt.state.cfg.polish.style, "email");
    click(&mut rt, "run-on-off");
    assert!(rt.state.cfg.polish.backend.is_empty());
    rt.state.cfg.polish.backend = "custom".into();
    click(&mut rt, "cleanup"); // re-run the view on the changed state
    assert!(rt.find("url-row").is_some());
    assert!(rt.find("polish-model-pick").is_some());
    assert!(rt.find("try").is_some());
    assert!(rt.find("no-models").is_none(), "nothing to say before there is an address");
    // A cloud backend with no key asks for one; with one it doesn't.
    rt.state.cfg.polish.backend = "groq".into();
    click(&mut rt, "cleanup"); // re-run the view on the changed state
    if std::env::var("GROQ_API_KEY").is_err() {
        assert!(rt.find("polish-key-row").is_some());
        rt.state.cfg.api_keys.insert("groq".into(), "k".into());
        click(&mut rt, "cleanup"); // re-run the view on the changed state
    }
    assert!(rt.find("polish-key-row").is_none());
    assert!(rt.find("url-row").is_none());
}

/// A fresh install: no settings at all. Every page names a real engine (the
/// one a take would use), and a take needs no visit to Speech first.
#[test]
fn no_engine_chosen_means_the_one_wrat_picks() {
    let mut rt = window();
    assert!(rt.state.cfg.engine.is_empty(), "the default config chooses none");
    let id = rt.state.engine_id();
    assert!(engine::ENGINES.contains(&id.as_str()), "{id:?}");
    assert_ne!(engine::label(&id), "unknown");
    assert_eq!(wrat_core::take::TakeJob::from_cfg(&rt.state.cfg, "x.wav".into(), None, false).engine, id, "a take makes the same pick");
    click(&mut rt, "engine");
    assert!(rt.find("engine-pick").is_some());
    // One this version doesn't know is treated the same way.
    rt.state.cfg.engine = "gone".into();
    assert!(engine::ENGINES.contains(&rt.state.engine_id().as_str()));
}

/// What an engine lacks is a sentence, its fix a command on one line, and
/// a key page a button; at the smallest window too.
#[test]
fn a_missing_engine_says_what_to_run() {
    let mut rt = window_sized(SMALLEST);
    rt.state.cfg.engine = "groq".into();
    rt.state.cfg.api_keys.remove("groq");
    if std::env::var("GROQ_API_KEY").is_err() {
        click(&mut rt, "engine");
        assert!(rt.find("why/fix/open-link").is_some(), "a cloud engine links to its key page");
        assert!(rt.find("key-row").is_some());
        click(&mut rt, "home");
        assert!(rt.find("engine-missing/fix/open-link").is_some());
    }
    // A local engine that isn't installed: its command, whole, on one line.
    for local in ["parakeet", "mlx", "whispercpp", "whistle"] {
        let Err(m) = engine::check(local, None) else { continue };
        let Some(command) = m.command else { continue };
        rt.state.cfg.engine = local.into();
        click(&mut rt, "home");
        let (chip, _) = rt.presented("command-text").unwrap_or_else(|| panic!("{local}: no command for {command:?}"));
        assert!(chip[3] < 20.0, "{local}: {command:?} wraps: {chip:?}");
        assert!(chip[0] + chip[2] <= SMALLEST.0, "{local}: {chip:?}");
    }
}

/// A settings file that no longer parses is said so on the first page.
#[test]
fn a_broken_settings_file_is_named() {
    crate::test_home();
    let path = Config::path().expect("a settings path");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{ \"engine\": ").unwrap();
    let cfg = Config::load();
    let _ = std::fs::remove_file(&path);
    assert!(cfg.load_error().is_some());
    let mut s = Studio::new(cfg, Pixels::new(), rune::LiveText::new("0:00"));
    s.probe_access = || (State::Allowed, true);
    s.access = (s.probe_access)();
    let rt = Runtime::new(s, view, REAL, Env::new(true, 2.0));
    let mut rt = rt;
    rt.frame(0.0);
    assert!(rt.find("config-error").is_some());
}

#[test]
fn styles_go_by_their_names() {
    let mut rt = window();
    click(&mut rt, "cleanup");
    for label in polish::STYLE_LABELS {
        assert!(rt.find(&format!("style-{}", label.id)).is_some(), "{}", label.id);
    }
}
