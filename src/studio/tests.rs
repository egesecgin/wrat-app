use super::speech::{SYSTEM_DEFAULT, mic_options};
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
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("no element {key:?} on the page"));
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

/// Open a section that is put away.
fn unfold(rt: &mut Runtime<Studio>, key: &'static str) {
    if !rt.state.unfolded.contains(&key) {
        click(rt, &format!("{key}-fold"));
        // The rows slide in.
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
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
        click(&mut rt, id);
        assert_eq!(rt.state.cfg.desk.viz, id);
    }
    click(&mut rt, "swatches/ice");
    assert_eq!(rt.state.cfg.theme, "ice");
    click(&mut rt, "surprise");
    assert!(rt.state.cfg.randomize);
    // Picking a view by hand is a decision: surprise steps aside.
    click(&mut rt, "bars");
    assert!(!rt.state.cfg.randomize);
    click(&mut rt, "mode-control/segments/stage");
    assert_eq!(rt.state.cfg.desk.mode, "stage");
    assert!(
        rt.find("size-control/segments/large").is_none(),
        "capsule settings hide in display mode"
    );
    click(&mut rt, "mode-control/segments/pill");
    // And it was written: a fresh read sees the same look.
    let on_disk = Config::load();
    assert_eq!(
        (
            on_disk.desk.viz.as_str(),
            on_disk.theme.as_str(),
            on_disk.desk.mode.as_str()
        ),
        ("bars", "ice", "pill")
    );
}

/// Nothing runs off the right edge, down to the smallest window.
#[test]
fn the_pages_fit_the_window() {
    for size in [REAL, SMALLEST] {
        let mut rt = window_sized(size);
        for tab in [
            "home",
            "history",
            "look",
            "engine",
            "shortcuts",
            "cleanup",
            "access",
            "about",
        ] {
            click(&mut rt, tab);
            let (page, _) = rt
                .presented(&format!("content-{:?}", rt.state.tab))
                .expect("page");
            assert!(
                page[0] + page[2] <= size.0 + 0.5,
                "{tab} at {size:?}: {page:?}"
            );
            if tab == "look" {
                let (shape, _) = rt.presented("shape").expect("overlay");
                assert!(shape[0] >= page[0] && shape[0] + shape[2] <= page[0] + page[2]);
            }
            if tab == "home" {
                let (graph, _) = rt.presented("preview-graph").expect("graph");
                assert!(
                    graph[0] + graph[2] <= page[0] + page[2] - 20.0,
                    "{tab} graph at {size:?}: {graph:?} in {page:?}"
                );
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
    press(
        &mut rt,
        Key::Command('k'),
        Mods {
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    );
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
    press(
        &mut rt,
        Key::Right,
        Mods {
            alt: true,
            ..Mods::default()
        },
    );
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
    // The row that lost its keys says where they went.
    assert!(rt.find("clash2/why").is_some());
    assert_eq!(
        super::shortcuts::slot_trouble(&rt.state, 2).as_deref(),
        Some("F18 now belongs to Edit selection")
    );
    // Two with the same keys, from a settings file edited by hand.
    rt.state.cfg.hotkey_both = Some("F18".into());
    assert_eq!(
        super::shortcuts::slot_trouble(&rt.state, 2).as_deref(),
        Some("Same keys as Edit selection")
    );
    rt.state.cfg.hotkey_both = None;
    // Every saved shortcut is one the listener can parse back.
    for slot in [
        &rt.state.cfg.hotkey,
        &rt.state.cfg.hotkey_desktop,
        &rt.state.cfg.hotkey_command,
    ] {
        assert!(slot.as_deref().and_then(Combo::parse).is_some(), "{slot:?}");
    }
    // The boxes line up whether or not a row has a remove button.
    let x = |rt: &Runtime<Studio>, key: &str| {
        let (r, _) = rt.presented(key).expect(key);
        (r[0] + r[2]).round()
    };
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
            let (r, _) = rt.presented("try").expect("try button");
            if r[1] + r[3] < size.1 - 8.0 {
                break;
            }
            let (x, y) = (size.0 * 0.6, size.1 * 0.5);
            rt.wheel(x, y, -60.0);
            rt.frame(1.0 / 60.0);
        }
        let (field, _) = rt.presented("instructions-field").unwrap();
        let (input, _) = rt.presented("instructions").unwrap();
        let (save, _) = rt.presented("try").unwrap();
        let (block, _) = rt.presented("instructions-block").unwrap();
        // As wide as its card, with room for a few lines.
        assert!(field[2] > block[2] - 40.0, "field {field:?} in {block:?}");
        assert!(
            input[2] > field[2] - 30.0,
            "text {input:?} in field {field:?}"
        );
        assert!(field[3] >= 48.0, "field {field:?}");
        // The buttons sit below it, not on it.
        assert!(
            save[1] >= field[1] + field[3] + 4.0,
            "try {save:?} under field {field:?}"
        );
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
        assert!(
            chip[1] >= row[1] && chip[1] + chip[3] <= row[1] + row[3],
            "{id} is under the free tier"
        );
    }
    click(&mut rt, "run-on-openrouter");
    assert_eq!(rt.state.cfg.polish.backend, "openrouter");
    assert!(rt.find("get-key").is_some());
    assert!(rt.find("free-only").is_some());
    click(&mut rt, "polish-key-row/field/input");
    rt.paste("sk-or-test");
    rt.frame(1.0 / 60.0);
    click(&mut rt, "polish-key-row/save");
    assert_eq!(
        rt.state.cfg.api_keys.get("openrouter").map(String::as_str),
        Some("sk-or-test")
    );
    assert!(rt.find("polish-key-row").is_none());
    assert!(rt.find("polish-key-set").is_some());
    click(&mut rt, "change-key");
    assert!(
        rt.find("polish-key-row").is_some(),
        "a saved key can be replaced"
    );
    // Only OpenRouter has the filter.
    click(&mut rt, "run-on-pick");
    opened(&rt, "run-on-pick");
    pick(&mut rt, "groq");
    assert!(rt.find("free-only").is_none());
}

#[test]
fn permissions_have_a_page_of_their_own() {
    let mut rt = window();
    click(&mut rt, "access");
    assert_eq!(rt.state.tab, Tab::Access);
    for key in [
        "mic-state",
        "ax-state",
        "sys-state",
        "allow-sys",
        "open-sys",
        "reset-access",
    ] {
        assert!(rt.find(key).is_some(), "{key}");
    }
    // Whatever is missing is named on the first page, one click from here.
    rt.state.probe_access = || (State::NotAsked, false);
    rt.state.cfg.auto_paste = true;
    click(&mut rt, "home");
    assert_eq!(
        rt.find("fix-access").is_some(),
        cfg!(target_os = "macos"),
        "missing: {:?}",
        rt.state.access_missing()
    );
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
    click(&mut rt, "lock");
    assert!(rt.state.cfg.double_tap_lock);
    click(&mut rt, "hold");
    assert!(!rt.state.cfg.push_to_talk());
    assert!(
        rt.find("lock").is_none(),
        "nothing to lock without hold to talk"
    );
}

#[test]
fn speech_settings_show_what_applies() {
    let mut rt = window();
    click(&mut rt, "engine");
    assert!(rt.find("mic-pick").is_some());
    assert!(rt.find("mic/words/about").is_none());
    // System audio alone: the microphone row stays, says why it isn't used,
    // and its menu doesn't open.
    click(&mut rt, "source-control/segments/desktop");
    assert_eq!(rt.state.cfg.source(), "desktop");
    assert!(rt.find("mic-pick").is_some());
    assert!(rt.find("mic/words/about").is_some());
    click(&mut rt, "mic-pick");
    assert!(rt.popup_menu().is_none());
    click(&mut rt, "source-control/segments/mic");
    assert!(rt.find("mic-pick").is_some());
    assert_eq!(language_name(rt.state.cfg.language_label()), "Any language");
}

#[test]
fn history_keeps_whatever_number_of_days_is_set() {
    let mut rt = window();
    rt.state.cfg.keep_days = 14;
    click(&mut rt, "history");
    click(&mut rt, "recordings-toggle");
    assert!(
        rt.find("keep-for-control/segments/14").is_some(),
        "14 days shows as 14 days"
    );
    assert!(rt.find("keep-for-control/segments/30").is_some());
}

#[test]
fn clean_up_shows_what_its_backend_needs() {
    let mut rt = window();
    click(&mut rt, "cleanup");
    assert!(
        rt.find("polish-model-pick").is_none(),
        "off: nothing to choose"
    );
    assert!(
        rt.find("voice-off").is_some(),
        "off says so on how it writes"
    );
    // Every provider is in sight; a click turns the rewrite on.
    click(&mut rt, "run-on-ollama");
    assert_eq!(rt.state.cfg.polish.backend, "ollama");
    assert!(rt.find("voice-off").is_none());
    assert!(rt.find("style-email").is_some());
    assert!(rt.find("translate-pick").is_some());
    click(&mut rt, "style-email");
    assert_eq!(rt.state.cfg.polish.style, "email");
    click(&mut rt, "run-on-pick");
    pick(&mut rt, super::cleanup::TRANSLATE_OFF);
    assert!(rt.state.cfg.polish.backend.is_empty());
    rt.state.cfg.polish.backend = "custom".into();
    click(&mut rt, "cleanup"); // re-run the view on the changed state
    assert!(rt.find("url-row").is_some());
    assert!(rt.find("polish-model-pick").is_some());
    assert!(rt.find("try").is_some());
    assert!(
        rt.find("no-models").is_none(),
        "nothing to say before there is an address"
    );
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
    assert!(
        rt.state.cfg.engine.is_empty(),
        "the default config chooses none"
    );
    let id = rt.state.engine_id();
    assert!(engine::ENGINES.contains(&id.as_str()), "{id:?}");
    assert_ne!(engine::label(&id), "unknown");
    assert_eq!(
        wrat_core::take::TakeJob::from_cfg(&rt.state.cfg, "x.wav".into(), None, false).engine,
        id,
        "a take makes the same pick"
    );
    click(&mut rt, "engine");
    unfold(&mut rt, "engines");
    assert!(rt.find("engine-pick").is_some());
    // One this version doesn't know is treated the same way.
    rt.state.cfg.engine = "gone".into();
    assert!(engine::ENGINES.contains(&rt.state.engine_id().as_str()));
}

/// What is missing is a sentence with a button that fixes it, at the
/// smallest window too.
#[test]
fn a_missing_engine_has_a_button_that_fixes_it() {
    let mut rt = window_sized(SMALLEST);
    rt.state.cfg.engine = "groq".into();
    rt.state.cfg.api_keys.remove("groq");
    if std::env::var("GROQ_API_KEY").is_err() {
        click(&mut rt, "home");
        click(&mut rt, "said/fix-key");
        assert_eq!(rt.state.tab, Tab::Engine);
        assert!(rt.find("key-row").is_some(), "the key's field is in sight");
        assert!(
            rt.find("get-key").is_some(),
            "a cloud engine links to its key page"
        );
    }
    // An engine that is here, without its model: a download.
    rt.state.cfg.engine = "whispercpp".into();
    rt.state
        .cfg
        .models
        .insert("whispercpp".into(), "tiny".into());
    let _ = std::fs::remove_file(library::whisper_cpp_path("tiny"));
    if engine::check("whispercpp", None).is_ok() {
        click(&mut rt, "home");
        let (card, _) = rt.presented("engine-missing").expect("a notice");
        assert!(card[0] + card[2] <= SMALLEST.0, "{card:?}");
        assert!(rt.find("said/fix-model").is_some());
    }
    // One wrat can install: a button for that.
    for local in ["parakeet", "mlx"] {
        if engine::check(local, None).is_ok()
            || wrat_core::onboard::install_command(local).is_none()
        {
            continue;
        }
        rt.state.cfg.engine = local.into();
        click(&mut rt, "home");
        assert!(rt.find("said/fix-install").is_some(), "{local}");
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
        assert!(
            rt.find(&format!("style-{}", label.id)).is_some(),
            "{}",
            label.id
        );
    }
}

/// The menu `key` opened, and that it is one Rune will show: an item with an
/// empty (or repeated) id makes Rune refuse the whole menu, which is how the
/// microphone menu never opened.
fn opened(rt: &Runtime<Studio>, key: &str) -> PopupMenu {
    let menu = rt
        .popup_menu()
        .unwrap_or_else(|| panic!("{key}: no menu opened"))
        .clone();
    let dump = format!("{menu:?}");
    assert!(
        !dump.contains("id: \"\""),
        "{key}: an item has an empty id: {dump}"
    );
    menu
}

fn pick(rt: &mut Runtime<Studio>, id: &str) {
    rt.resolve_popup(Some(id))
        .unwrap_or_else(|e| panic!("{id}: {e:?}"));
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn the_microphone_menu_opens_and_its_choice_is_saved() {
    let mut rt = window();
    click(&mut rt, "engine");
    click(&mut rt, "mic-pick");
    let menu = opened(&rt, "mic-pick");
    assert!(
        menu.find(SYSTEM_DEFAULT).is_some(),
        "System default is a choice"
    );
    // A microphone this machine has, when it has one.
    if let Some(device) = rt.state.devices.first().cloned() {
        assert!(menu.find(&device).is_some());
        pick(&mut rt, &device);
        assert_eq!(rt.state.cfg.device.as_deref(), Some(device.as_str()));
        assert_eq!(
            Config::load().device.as_deref(),
            Some(device.as_str()),
            "written to the settings file"
        );
        click(&mut rt, "mic-pick");
        opened(&rt, "mic-pick");
    }
    pick(&mut rt, SYSTEM_DEFAULT);
    assert_eq!(rt.state.cfg.device, None);
    assert_eq!(Config::load().device, None);
    // Any name the system gives, once each, and never an empty id.
    let options = mic_options(&["USB Mic".into(), String::new(), "USB Mic".into()]);
    assert_eq!(
        options
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        [SYSTEM_DEFAULT, "USB Mic"]
    );
}

/// Every picker in the window opens a menu Rune will show.
#[test]
fn every_menu_opens() {
    let mut rt = window();
    rt.state.cfg.polish.backend = "ollama".into();
    for (tab, key) in [
        ("home", "use-speech"),
        ("home", "use-sound"),
        ("home", "use-style"),
        ("cleanup", "run-on-pick"),
        ("cleanup", "polish-model-pick"),
        ("cleanup", "add-example"),
        ("engine", "engine-pick"),
        ("engine", "model-pick"),
        ("engine", "lang-pick"),
        ("engine", "mic-pick"),
        ("look", "done-pick"),
        ("cleanup", "translate-pick"),
    ] {
        // On-device engines list their models in the library instead.
        rt.state.cfg.engine = if key == "model-pick" {
            "groq".into()
        } else {
            String::new()
        };
        click(&mut rt, tab);
        if key == "engine-pick" || key == "model-pick" {
            unfold(&mut rt, "engines");
        }
        click(&mut rt, key);
        opened(&rt, key);
        rt.resolve_popup(None).unwrap();
        rt.frame(1.0 / 60.0);
    }
    // "Off" in the translate menu turns translation off.
    rt.state.cfg.polish.translate = "German".into();
    click(&mut rt, "translate-pick");
    pick(&mut rt, super::cleanup::TRANSLATE_OFF);
    assert!(rt.state.cfg.polish.translate.is_empty());
}

/// A window whose commands land in a channel the test reads.
fn listening() -> (Runtime<Studio>, std::sync::mpsc::Receiver<Cmd>) {
    let mut rt = window();
    let (tx, rx) = std::sync::mpsc::channel();
    rt.state.tx = Some(tx);
    (rt, rx)
}

fn files_sent(rx: &std::sync::mpsc::Receiver<Cmd>) -> Vec<std::path::PathBuf> {
    rx.try_iter()
        .filter_map(|c| if let Cmd::Files(f) = c { Some(f) } else { None })
        .flatten()
        .collect()
}

#[test]
fn files_dropped_on_any_page_are_transcribed() {
    let (mut rt, rx) = listening();
    let files = vec![
        std::path::PathBuf::from("/tmp/a.m4a"),
        std::path::PathBuf::from("/tmp/b.mp4"),
    ];
    for tab in ["history", "engine", "cleanup", "look"] {
        click(&mut rt, tab);
        rt.drop_files(files.clone(), Some((REAL.0 * 0.6, REAL.1 * 0.5)));
        rt.frame(1.0 / 60.0);
        assert_eq!(files_sent(&rx), files, "dropped on {tab}");
        assert_eq!(
            rt.state.tab,
            Tab::Home,
            "the Dictate page shows them going through"
        );
    }
    // Dropped on the sidebar too.
    rt.drop_files(files.clone(), Some((40.0, 300.0)));
    rt.frame(1.0 / 60.0);
    assert_eq!(files_sent(&rx), files);
}

#[test]
fn transcribe_a_file_opens_the_file_picker() {
    let (mut rt, rx) = listening();
    click(&mut rt, "transcribe-file");
    let (kind, options) = rt.file_dialog().expect("a file dialog");
    assert_eq!(kind, rune::FileDialogKind::Open);
    assert!(
        options
            .filters
            .iter()
            .any(|(_, exts)| exts.iter().any(|e| e == "mp4") && exts.iter().any(|e| e == "m4a"))
    );
    rt.resolve_file_dialog(Some("/tmp/talk.mov".into()))
        .unwrap();
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        files_sent(&rx),
        vec![std::path::PathBuf::from("/tmp/talk.mov")]
    );
}

/// A file going through, and what came of the last one, on Dictate.
#[test]
fn a_file_shows_its_progress_and_can_be_cancelled() {
    let (mut rt, rx) = listening();
    rt.state.status.file = Some(crate::session::FileStatus {
        name: "meeting.mp4".into(),
        stage: FileStage::Transcribing,
        index: 1,
        total: 3,
    });
    rt.state.status.file_problem = Some("notes.pdf is not an audio or video file".into());
    click(&mut rt, "home");
    assert!(
        rt.find("file-name").is_some()
            && rt.find("file-stage").is_some()
            && rt.find("file-problem").is_some()
    );
    click(&mut rt, "cancel-file");
    assert!(rx.try_iter().any(|c| matches!(c, Cmd::CancelFiles)));
    rt.state.status.file = None;
    rt.state.status.last = Some("words".into());
    rt.state.status.last_file = Some("meeting.mp4".into());
    click(&mut rt, "home");
    assert!(rt.find("last-title").is_some());
}

/// The folders are a click away: the recordings, the settings file, and
/// each history entry's recording (or file).
#[test]
fn folder_buttons_are_where_you_look() {
    let mut rt = window();
    // The tab reads the history from disk; this one is made up, after it.
    click(&mut rt, "history");
    rt.state.index = wrat_core::search::Index::build(vec![wrat_core::history::Entry {
        before: None,
        text: "from a file".into(),
        timestamp: 0,
        engine: "mlx".into(),
        model: String::new(),
        audio: Some("/nowhere/at all/talk.m4a".into()),
        raw: None,
    }]);
    rt.state.research();
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(rt.find("open-folder").is_none(), "put away until asked for");
    click(&mut rt, "recordings-toggle");
    assert!(rt.find("open-folder").is_some());
    // Its own button, not the entry's copy; a file that has gone says so.
    click(&mut rt, "entry0/actions/reveal");
    assert_eq!(rt.state.copied, None);
    assert_eq!(rt.state.note, "talk.m4a is no longer there");
    click(&mut rt, "about");
    assert!(rt.find("open-settings").is_some());
    // The menu-bar menu has them too.
    assert!(crate::tray::has_item("recordings") && crate::tray::has_item("file"));
}

/// What the fake clipboard was given, in tests that copy.
static COPIED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn fake_copy(text: &str) -> Result<(), String> {
    COPIED.lock().unwrap().push(text.to_string());
    Ok(())
}

/// A window with a made-up history, oldest first, a minute apart and
/// ending now.
fn with_history(texts: &[&str]) -> Runtime<Studio> {
    let mut rt = window();
    // Not what other tests left in the scratch history: going to the page
    // would read that in place of this.
    if let Some(path) = wrat_core::history::file_path() {
        let _ = std::fs::remove_file(path);
    }
    let now = wrat_core::search::now();
    let n = texts.len() as u64;
    rt.state.index = wrat_core::search::Index::build(
        texts
            .iter()
            .enumerate()
            .map(|(i, t)| wrat_core::history::Entry {
                before: None,
                text: t.to_string(),
                timestamp: now - (n - i as u64) * 60,
                engine: "parakeet".into(),
                model: String::new(),
                audio: None,
                raw: None,
            })
            .collect(),
    );
    rt.state.copy = fake_copy;
    rt.state.research();
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt
}

/// What the newest take of a made-up history was before clean-up.
fn heard_as(rt: &mut Runtime<Studio>, raw: &str) {
    let mut entries: Vec<_> = rt.state.index.newest().cloned().collect();
    entries.reverse();
    if let Some(last) = entries.last_mut() {
        last.raw = Some(raw.into());
    }
    rt.state.index = Index::build(entries);
    rt.state.research();
}

fn type_text(rt: &mut Runtime<Studio>, typed: &str) {
    for c in typed.chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }
}

fn texts_shown(rt: &Runtime<Studio>) -> Vec<String> {
    rt.state
        .hits
        .ids
        .iter()
        .take(rt.state.show)
        .filter_map(|&id| rt.state.index.get(id))
        .map(|e| e.text.clone())
        .collect()
}

#[test]
fn history_is_searched_as_you_type_from_any_page() {
    let mut rt = with_history(&[
        "The budget meeting moved to Thursday",
        "Lunch with Zoë at the café",
        "Send Anna the budget",
        "Groceries: milk, bread",
    ]);
    // ⌘F on another page: History, with the field taking the keys.
    assert_eq!(rt.state.tab, Tab::Home);
    press(
        &mut rt,
        Key::Command('f'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.tab, Tab::History);
    assert!(rt.state.find.focused, "the field has the keys");
    type_text(&mut rt, "bud");
    assert_eq!(
        texts_shown(&rt),
        [
            "Send Anna the budget",
            "The budget meeting moved to Thursday"
        ],
        "newest first"
    );
    type_text(&mut rt, "get thursday");
    assert_eq!(texts_shown(&rt), ["The budget meeting moved to Thursday"]);
    assert!(rt.find("entry0/body/text").is_some() && rt.find("entry1").is_none());
    // Accents and case don't matter; nothing found says so plainly.
    rt.state.find = TextEdit::new("CAFE zoe");
    rt.state.research();
    assert_eq!(texts_shown(&rt), ["Lunch with Zoë at the café"]);
    rt.state.find = TextEdit::new("nothing like this");
    rt.state.research();
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(rt.find("empty").is_some());
    // Esc empties the field: everything again, and the arrows pick, Return copies.
    rt.state.find.focused = true;
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.hits.ids.len(), 4);
    COPIED.lock().unwrap().clear();
    press(&mut rt, Key::Enter, Mods::default());
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(rt.state.selected, 1);
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(
        *COPIED.lock().unwrap(),
        ["Groceries: milk, bread", "Send Anna the budget"]
    );
    // The filters narrow it down.
    click(&mut rt, "origin-files");
    assert!(rt.state.hits.ids.is_empty());
    click(&mut rt, "origin-files");
    click(&mut rt, "when-today");
    assert_eq!(rt.state.hits.ids.len(), 4);
}

/// Edit selection is the rewrite at work: its row says when there is none.
#[test]
fn edit_selection_says_when_it_needs_a_rewrite() {
    let mut rt = window();
    click(&mut rt, "shortcuts");
    let about = |rt: &Runtime<Studio>| super::shortcuts::slot_about(&rt.state, 3, SLOTS[3].1);
    assert_eq!(SLOTS[3].0, "Edit selection");
    assert!(rt.find("slot3/words/about").is_some());
    assert_eq!(about(&rt), "Needs a rewrite, set up under Post-processing");
    rt.state.cfg.polish.backend = "ollama".into();
    click(&mut rt, "shortcuts");
    assert_eq!(about(&rt), "Say how to change the selected text");
    assert_eq!(
        super::shortcuts::slot_about(&rt.state, 0, SLOTS[0].1),
        SLOTS[0].1
    );
}

#[test]
fn search_history_is_a_shortcut_the_menu_and_never_a_take() {
    let mut rt = window();
    click(&mut rt, "shortcuts");
    assert!(rt.find("recorder4").is_some());
    assert_eq!(rt.state.cfg.hotkey_search, None, "empty until set");
    click(&mut rt, "recorder4");
    press(&mut rt, Key::Function(17), Mods::default());
    assert_eq!(rt.state.cfg.hotkey_search.as_deref(), Some("f17"));
    assert!(
        rt.state
            .cfg
            .hotkeys()
            .contains(&("f17".to_string(), Some(hotkeys::SEARCH))),
        "the listener hears it"
    );
    click(&mut rt, "clear4");
    assert_eq!(rt.state.cfg.hotkey_search, None);
    assert!(crate::tray::has_item("search"));
    // Pressed, it goes to the window, not to the recorder.
    let (tx, rx) = std::sync::mpsc::channel();
    assert!(route(
        hotkeys::Fired::Press(Some(hotkeys::SEARCH)),
        &tx,
        None
    ));
    assert!(route(hotkeys::Fired::Press(None), &tx, None));
    assert!(matches!(
        rx.try_recv(),
        Ok(Cmd::Fired(hotkeys::Fired::Press(None)))
    ));
    assert!(rx.try_recv().is_err());
}

/// About sits at the bottom of the sidebar: the version, updates and where
/// wrat comes from, at the smallest window too.
#[test]
fn about_shows_the_version_and_the_update_controls() {
    for size in [REAL, SMALLEST] {
        let mut rt = window_sized(size);
        click(&mut rt, "about");
        assert_eq!(rt.state.tab, Tab::About);
        assert!(rt.state.update.line().contains(crate::update::VERSION));
        assert!(
            rt.find("check-now").is_some(),
            "nothing found yet: Check now"
        );
        for key in ["open-source", "open-licence", "open-third-party"] {
            reveal(&mut rt, key);
        }

        // Both switches flip their setting; installing by itself needs checking.
        assert!(
            rt.state.cfg.updates.check && rt.state.cfg.updates.install,
            "both on by default"
        );
        assert!(
            rt.find("auto-install-off").is_some(),
            "a test binary can't put an update in place: said, not switched"
        );
        rt.state.update = crate::update::demo("available");
        click(&mut rt, "about"); // re-run the view on the changed state
        click(&mut rt, "auto-install");
        assert!(!rt.state.cfg.updates.install);
        click(&mut rt, "auto-check");
        assert!(!rt.state.cfg.updates.check);
        click(&mut rt, "auto-install");
        assert!(rt.state.cfg.updates.install && rt.state.cfg.updates.check);
    }
}

#[test]
fn an_update_offers_what_this_copy_can_do_with_it() {
    let mut rt = window_sized(SMALLEST);
    click(&mut rt, "about");
    // A copy that can install it: one button that does.
    rt.state.update = crate::update::demo("available");
    click(&mut rt, "about"); // re-run the view on the changed state
    assert_eq!(rt.state.update.line(), "9.9.0 is out");
    assert!(rt.find("install-update").is_some());
    assert!(rt.find("release-notes").is_some());
    // One that can't (ad hoc, say): the download page instead.
    rt.state.update = crate::update::demo("manual");
    click(&mut rt, "about"); // re-run the view on the changed state
    assert!(rt.find("install-update").is_none());
    assert!(rt.find("download-page").is_some());
    // From Homebrew: that does it, and the command is there to copy.
    rt.state.update = crate::update::demo("brew");
    click(&mut rt, "about"); // re-run the view on the changed state
    assert!(rt.find("brew-update").is_some() && rt.find("copy-brew").is_some());
    // Refused: why, in one line, inside the window, and the page.
    rt.state.update = crate::update::demo("failed");
    click(&mut rt, "about"); // re-run the view on the changed state
    let (line, _) = rt.presented("update-failure").expect("the reason is shown");
    assert!(line[0] + line[2] <= SMALLEST.0, "{line:?}");
    assert!(rt.find("download-page").is_some());
    // Downloading: progress, and nothing to press twice.
    rt.state.update = crate::update::demo("downloading");
    click(&mut rt, "about"); // re-run the view on the changed state
    assert_eq!(rt.state.update.line(), "Downloading 9.9.0 · 43%");
    assert!(rt.find("install-update").is_none() && rt.find("check-now").is_none());
}

#[test]
fn the_menu_bar_can_check_for_updates() {
    assert!(crate::tray::has_item("update"));
}

/// Your own colours: picked, typed, dragged, saved, and painted on the
/// window's accent and its logo, with text on the accent that reads.
#[test]
fn a_custom_palette_is_built_saved_and_painted() {
    use wrat_core::palette::{self, CUSTOM};
    let mut rt = window();
    click(&mut rt, "look");
    assert!(
        rt.find("hue-slider").is_none(),
        "the editor shows only for a custom palette"
    );
    click(&mut rt, "swatches/custom");
    assert_eq!(rt.state.cfg.theme, CUSTOM);
    assert_eq!(rt.state.cfg.desk.colors.len(), 4);
    assert!(rt.find("add-paint").is_none(), "four colours is the most");

    // A pale first colour by hex: the accent takes it, with black text on it.
    click(&mut rt, "paint0");
    rt.state.hex = TextEdit::new("FFE066");
    click(&mut rt, "hex-apply");
    assert_eq!(rt.state.cfg.desk.colors[0], "#ffe066");
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let yellow = srgb([0xff, 0xe0, 0x66]);
    let els = rt.elements();
    let pal = palette::of(&rt.state.cfg);
    let bar = els
        .iter()
        .find(|e| e.path.contains("brand") && e.key.as_deref() == Some("bar0"))
        .expect("the logo's first bar");
    assert!(
        [
            crate::capsule::marks(&pal, true)[0],
            crate::capsule::marks(&pal, false)[0]
        ]
        .contains(&bar.fill),
        "the logo follows the palette"
    );

    // The record button on the Dictate page takes it.
    click(&mut rt, "home");
    let els = rt.elements();
    let button = els
        .iter()
        .find(|e| e.key.as_deref() == Some("record"))
        .expect("the record button");
    assert_eq!(button.fill, yellow, "the button is in the accent");
    let words = |rt: &Runtime<Studio>| {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("record-label"))
            .expect("the record button's words")
            .text_color
    };
    assert_eq!(
        words(&rt),
        Some(srgb([0, 0, 0])),
        "dark text on a pale accent"
    );
    click(&mut rt, "look");

    // A deep colour flips the text to white.
    rt.state.hex = TextEdit::new("#1d2a6b");
    click(&mut rt, "hex-apply");
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    click(&mut rt, "home");
    assert_eq!(words(&rt), Some(srgb([255, 255, 255])));
    click(&mut rt, "look");

    // Fewer colours, then one more again.
    click(&mut rt, "remove-paint");
    assert_eq!(rt.state.cfg.desk.colors.len(), 3);
    click(&mut rt, "add-paint");
    assert_eq!(rt.state.cfg.desk.colors.len(), 4);
    assert_eq!(rt.state.paint, 3);

    // Dragging the hue moves the colour live; letting go saves it.
    let before = rt.state.cfg.desk.colors[3].clone();
    let (x, y) = reveal(&mut rt, "hue-slider");
    rt.pointer_down(x - 90.0, y);
    rt.frame(1.0 / 60.0);
    for k in 1..=10 {
        rt.pointer_move(x - 90.0 + k as f32 * 12.0, y);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x + 30.0, y);
    rt.frame(1.0 / 60.0);
    let after = rt.state.cfg.desk.colors[3].clone();
    assert_ne!(after, before, "the hue moved");
    let (h, _, _) = palette::to_hsv(palette::parse_hex(&after).unwrap());
    assert!(
        (h - 240.0).abs() < 25.0,
        "two thirds along is blue, got hue {h}"
    );

    // The menu-bar icon can take the colours too.
    if cfg!(target_os = "macos") {
        click(&mut rt, "tray-color");
        assert!(rt.state.cfg.desk.tray_color);
    }

    // All of it is in the settings file.
    let on_disk = Config::load();
    assert_eq!(on_disk.theme, CUSTOM);
    assert_eq!(on_disk.desk.colors, rt.state.cfg.desk.colors);
    assert_eq!(on_disk.desk.tray_color, cfg!(target_os = "macos"));
}

/// Every palette, with a custom one among them, fits the smallest window
/// with the editor open.
#[test]
fn the_palettes_and_the_editor_fit_the_smallest_window() {
    let mut rt = window_sized(SMALLEST);
    click(&mut rt, "look");
    click(&mut rt, "swatches/custom");
    let (page, _) = rt
        .presented(&format!("content-{:?}", rt.state.tab))
        .expect("page");
    for key in [
        "graphite",
        "custom",
        "hue-slider",
        "hex-apply",
        "custom-colors",
        "remove-paint",
    ] {
        reveal(&mut rt, key);
        let (r, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("{key} is not shown"));
        assert!(
            r[0] + r[2] <= page[0] + page[2] + 0.5,
            "{key} runs off: {r:?} in {page:?}"
        );
    }
}

// ── the model library and the first-run setup ──────────────────────────────

use wrat_core::engine::library::{self, File};

/// A stand-in model server: answers every request with `body`, slowly when
/// `slow`, so a download can be watched and stopped.
fn stand_in(body: Vec<u8>, slow: bool) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let body = body.clone();
            std::thread::spawn(move || {
                let mut req = [0u8; 2048];
                let _ = s.read(&mut req);
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .as_bytes(),
                );
                for chunk in body.chunks(8192) {
                    if s.write_all(chunk).is_err() {
                        return;
                    }
                    if slow {
                        std::thread::sleep(Duration::from_millis(4));
                    }
                }
            });
        }
    });
    format!("http://{addr}/ggml.bin")
}

/// A made-up model file and its checksum.
fn fake_model(n: usize) -> (Vec<u8>, &'static str) {
    let body: Vec<u8> = (0..n).map(|i| (i * 7 % 253) as u8).collect();
    let path = std::env::temp_dir().join(format!("wrat-fake-model-{}-{n}", std::process::id()));
    std::fs::write(&path, &body).unwrap();
    let sha = library::sha256_of(&path).unwrap();
    let _ = std::fs::remove_file(path);
    (body, Box::leak(sha.into_boxed_str()))
}

/// Run frames (and so the poll) until no download is going.
fn until_downloaded(rt: &mut Runtime<Studio>) {
    for _ in 0..3000 {
        rt.frame(1.0 / 60.0);
        if rt.state.download.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the download never finished");
}

fn speech_page(engine: &str) -> Runtime<Studio> {
    let mut rt = window();
    rt.poll = Some(poll);
    rt.state.cfg.engine = engine.into();
    click(&mut rt, "engine");
    unfold(&mut rt, "engines");
    rt
}

const MODEL: &str = "tiny-q5_1";

#[test]
fn a_model_downloads_with_progress_and_is_then_in_use() {
    let mut rt = speech_page("whispercpp");
    let dest = library::whisper_cpp_path(MODEL);
    let _ = std::fs::remove_file(&dest);
    assert!(
        rt.find("library").is_some(),
        "on-device engines list their models"
    );
    let (body, sha) = fake_model(600_000);
    let file = File {
        url: stand_in(body.clone(), true),
        sha256: sha,
        bytes: body.len() as u64,
        dest: dest.clone(),
        executable: false,
    };
    rt.update(|s, _| s.download = Some(engine::Download::spawn("whispercpp", MODEL, vec![file])));
    rt.frame(1.0 / 60.0);
    // While it runs, its row has a progress bar and a cancel.
    assert!(rt.find("track").is_some() && rt.find("cancel-download").is_some());
    until_downloaded(&mut rt);
    assert_eq!(std::fs::read(&dest).unwrap(), body);
    assert_eq!(rt.state.cfg.model_for("whispercpp"), MODEL);
    assert!(rt.state.note.contains("ready"), "{}", rt.state.note);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("in-use").is_some());
    assert_eq!(
        Config::load().models.get("whispercpp").map(String::as_str),
        Some(MODEL),
        "the choice is saved"
    );
    // Deleted, it is a download again.
    rt.state.delete_model("whispercpp", MODEL);
    assert!(!dest.exists());
    assert!(
        library::list("whispercpp")
            .iter()
            .any(|m| m.id == MODEL && !m.ready())
    );
}

#[test]
fn a_bad_download_is_one_line_with_a_retry_and_nothing_to_select() {
    let mut rt = speech_page("whispercpp");
    let dest = library::whisper_cpp_path(MODEL);
    let _ = std::fs::remove_file(&dest);
    let (body, _) = fake_model(100_000);
    let (_, wrong) = fake_model(10);
    let file = File {
        url: stand_in(body.clone(), false),
        sha256: wrong,
        bytes: body.len() as u64,
        dest: dest.clone(),
        executable: false,
    };
    rt.update(|s, _| s.download = Some(engine::Download::spawn("whispercpp", MODEL, vec![file])));
    until_downloaded(&mut rt);
    rt.frame(1.0 / 60.0);
    let (_, _, why) = rt.state.lib.failed.clone().expect("the failure is kept");
    assert!(why.contains("checksum") && !why.contains('\n'), "{why}");
    assert!(rt.find("why").is_some() && rt.find("retry").is_some());
    assert!(!dest.exists(), "nothing that could be loaded is left");
    assert_ne!(rt.state.cfg.model_for("whispercpp"), MODEL);
}

#[test]
fn cancel_midway_leaves_nothing_selectable() {
    let mut rt = speech_page("whispercpp");
    let dest = library::whisper_cpp_path(MODEL);
    let _ = std::fs::remove_file(&dest);
    let (body, sha) = fake_model(3_000_000);
    let file = File {
        url: stand_in(body.clone(), true),
        sha256: sha,
        bytes: body.len() as u64,
        dest: dest.clone(),
        executable: false,
    };
    rt.update(|s, _| s.download = Some(engine::Download::spawn("whispercpp", MODEL, vec![file])));
    while rt
        .state
        .download
        .as_ref()
        .and_then(|d| d.progress())
        .unwrap_or(0.0)
        < 0.05
    {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    click(&mut rt, "cancel-download");
    until_downloaded(&mut rt);
    assert!(rt.state.lib.failed.is_none(), "a cancel is not a failure");
    assert!(!dest.exists());
    let left: Vec<_> = std::fs::read_dir(library::root())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .filter(|n| n.to_string_lossy().contains(MODEL))
        .collect();
    assert!(left.is_empty(), "left behind: {left:?}");
    assert_ne!(rt.state.cfg.model_for("whispercpp"), MODEL);
    assert!(
        library::list("whispercpp")
            .iter()
            .any(|m| m.id == MODEL && !m.ready())
    );
}

#[test]
fn a_cloud_engine_takes_a_key_with_a_way_to_get_one() {
    let mut rt = speech_page("groq");
    assert!(
        rt.find("library").is_none(),
        "cloud engines have no downloads"
    );
    assert!(rt.find("key-row").is_some() && rt.find("get-key").is_some());
    rt.update(|s, _| drop(s.cfg.api_keys.insert("groq".into(), "test-key".into())));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("key-set").is_some() && rt.find("change-key").is_some());
}

/// A made-up model file for this engine and id; what to clean up after.
fn put_model(engine: &str, id: &str) -> Vec<std::path::PathBuf> {
    let mut made = Vec::new();
    for f in library::files(engine, id).unwrap_or_default() {
        if !f.dest.exists() {
            std::fs::create_dir_all(f.dest.parent().unwrap()).unwrap();
            std::fs::write(&f.dest, b"stand-in").unwrap();
            made.push(f.dest.clone());
        }
    }
    made
}

/// A window on its first run, with nothing chosen and English spoken.
fn first_run() -> Runtime<Studio> {
    let mut rt = window();
    rt.poll = Some(poll);
    rt.state.cfg.engine = String::new();
    rt.state.cfg.hotkey = None;
    rt.state.cfg.setup_done = false;
    rt.state.open = true;
    rt.state.cfg.language = Some("en".into());
    rt.state.set_want(None);
    rt.update(|s, _| s.open_setup());
    rt.frame(1.0 / 60.0);
    rt
}

#[test]
fn the_first_run_setup_never_waits_for_a_download() {
    use super::setup::*;
    let made = put_model("whispercpp", "base");
    let mut rt = first_run();
    assert!(rt.find("setup-step0").is_some() && rt.find("sidebar").is_none());
    assert_eq!(
        rt.state.cfg.hotkey.as_deref(),
        Some("ctrl+x"),
        "onboarding sets ctrl+x as default shortcut"
    );
    click(&mut rt, "next");
    assert_eq!(rt.state.setup, Some(super::setup::MODEL));
    // Something here hears already: the best one is what is offered.
    let best = library::recommended("whispercpp");
    assert_eq!(rt.state.setup_choice().1, best);
    assert!(rt.find("offer-best").is_some() && rt.find("offer-small").is_some());
    // The one that is here, so that nothing is fetched: on it goes.
    rt.state.setup_pick = Some(("whispercpp".into(), "base".into()));
    click(&mut rt, "next");
    assert_eq!(rt.state.setup, Some(KEYS));
    assert_eq!(rt.state.cfg.engine, "whispercpp");
    assert_eq!(rt.state.cfg.model_for("whispercpp"), "base");
    assert!(rt.find("recorder0").is_some());
    // Quitting here picks up here.
    assert_eq!(left_at(), Some(KEYS));
    // Pressing the shortcut answers on the screen and starts no take.
    let (tx, rx) = std::sync::mpsc::channel();
    assert!(route(hotkeys::Fired::Press(None), &tx, None));
    assert!(rx.try_recv().is_err());
    rt.update(|s, tx| s.practise(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.practised && rt.state.pressed.is_some());
    click(&mut rt, "back");
    assert_eq!(rt.state.setup, Some(super::setup::MODEL));
    click(&mut rt, "next");
    click(&mut rt, "next");
    assert_eq!(rt.state.setup, Some(TRY));
    assert!(route(hotkeys::Fired::Press(None), &tx, None));
    assert!(rx.try_recv().is_ok(), "here it is a real take");
    assert!(rt.find("try-record").is_some() && rt.find("transcript").is_some());
    click(&mut rt, "next");
    click(&mut rt, "next");
    assert_eq!(rt.state.setup, Some(READY));
    click(&mut rt, "finish");
    assert_eq!(rt.state.setup, None);
    assert_eq!(left_at(), None);
    assert!(Config::load().setup_done);

    // Back from the Speech page: what was chosen stays, and skipping
    // changes nothing.
    rt.state.cfg.hotkey = Some("ctrl+shift".into());
    click(&mut rt, "engine");
    click(&mut rt, "setup-guide");
    assert_eq!(rt.state.setup, Some(MIC));
    assert_eq!(rt.state.cfg.hotkey.as_deref(), Some("ctrl+shift"));
    assert_eq!(rt.state.setup_choice().1, "base");
    click(&mut rt, "skip-setup");
    assert_eq!(rt.state.setup, None);
    assert_eq!(rt.state.cfg.model_for("whispercpp"), "base");
    for p in made {
        let _ = std::fs::remove_file(p);
    }
}

/// The better model lands while something else is in use: Wrat switches to
/// it once no take is going on, and forgets it was waiting.
#[test]
fn a_better_model_is_switched_to_when_it_lands() {
    let made = put_model("whispercpp", "base");
    let mut rt = window();
    rt.poll = Some(poll);
    rt.state.cfg.engine = "whispercpp".into();
    rt.state.use_model("whispercpp", "base");
    let dest = library::whisper_cpp_path(MODEL);
    let _ = std::fs::remove_file(&dest);
    let (body, sha) = fake_model(300_000);
    let file = File {
        url: stand_in(body.clone(), true),
        sha256: sha,
        bytes: body.len() as u64,
        dest: dest.clone(),
        executable: false,
    };
    rt.update(|s, _| {
        s.set_want(Some(("whispercpp".into(), MODEL.into())));
        s.download = Some(engine::Download::spawn("whispercpp", MODEL, vec![file]));
        s.status.phase = Phase::Recording;
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("sidebar/fetching").is_some(),
        "quietly, at the foot"
    );
    assert_eq!(rt.state.cfg.model_for("whispercpp"), "base");
    until_downloaded(&mut rt);
    assert_eq!(
        rt.state.cfg.model_for("whispercpp"),
        "base",
        "not under a take"
    );
    rt.update(|s, _| {
        s.status.phase = Phase::Idle;
        s.tend_models();
    });
    assert_eq!(rt.state.cfg.model_for("whispercpp"), MODEL);
    assert!(rt.state.lib.want.is_none());
    let _ = std::fs::remove_file(dest);
    for p in made {
        let _ = std::fs::remove_file(p);
    }
}

#[test]
fn every_setup_step_fits_the_window() {
    for size in [REAL, SMALLEST] {
        let mut rt = window_sized(size);
        for step in 0..super::setup::STEPS.len() {
            rt.update(|s, _| s.setup = Some(step));
            rt.frame(1.0 / 60.0);
            let (page, _) = rt.presented(&format!("setup-step{step}")).expect("step");
            assert!(
                page[0] >= 0.0 && page[0] + page[2] <= size.0 + 0.5,
                "step {step} at {size:?}: {page:?}"
            );
            let (footer, _) = reveal_rect(&mut rt, "setup-footer");
            assert!(footer[0] + footer[2] <= size.0 + 0.5);
        }
    }
}

/// In the smallest window the shortcut and the look are seen whole.
#[test]
fn the_shortcut_and_look_steps_fit_the_smallest_window() {
    for mode in ["pill", "stage"] {
        let mut rt = window_sized((600.0, 460.0));
        rt.state.cfg.desk.mode = mode.into();
        for step in [super::setup::KEYS, super::setup::LOOK] {
            rt.update(|s, _| s.setup = Some(step));
            settle(&mut rt);
            let (page, _) = rt.presented(&format!("setup-step{step}")).expect("step");
            let (footer, _) = rt.presented("setup-footer").expect("footer");
            assert!(
                page[1] >= 0.0 && page[1] + page[3] <= footer[1] + 0.5,
                "step {step}, {mode}: {page:?} over {footer:?}"
            );
        }
    }
}

fn reveal_rect(rt: &mut Runtime<Studio>, key: &str) -> ([f32; 4], f32) {
    reveal(rt, key);
    rt.presented(key).expect("presented")
}

/// The dictionary: typed in a word at a time, taken out with its ✕, and in
/// and out as plain text.
#[test]
fn the_dictionary_is_a_list_to_add_to_import_and_export() {
    let mut rt = window();
    rt.state.cfg.polish.dictionary.clear();
    click(&mut rt, "cleanup");
    unfold(&mut rt, "dictionary");
    click(&mut rt, "word-input");
    type_text(&mut rt, "Supabase");
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.cfg.polish.dictionary, ["Supabase"]);
    assert!(
        rt.state.word.text.is_empty() && rt.state.word.focused,
        "ready for the next one"
    );
    type_text(&mut rt, "ratatui");
    click(&mut rt, "add-word");
    type_text(&mut rt, "SUPABASE");
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.cfg.polish.dictionary, ["Supabase", "ratatui"]);
    assert_eq!(rt.state.note, "SUPABASE is already in the dictionary");
    assert_eq!(
        Config::load().polish.dictionary,
        ["Supabase", "ratatui"],
        "written to the settings file"
    );
    click(&mut rt, "dictionary/list/word0/remove");
    assert_eq!(rt.state.cfg.polish.dictionary, ["ratatui"]);
    // In from a text file, one per line; out to one.
    let dir = std::env::temp_dir().join(format!("wrat-words-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mine = dir.join("mine.txt");
    std::fs::write(&mine, "# names\nZoë Halloway\nratatui\nKubernetes\n").unwrap();
    click(&mut rt, "import-words");
    assert_eq!(
        rt.file_dialog().map(|(kind, _)| kind),
        Some(rune::FileDialogKind::Open)
    );
    rt.resolve_file_dialog(Some(mine)).unwrap();
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.cfg.polish.dictionary,
        ["ratatui", "Zoë Halloway", "Kubernetes"]
    );
    assert_eq!(rt.state.note, "2 words added");
    let out = dir.join("out.txt");
    click(&mut rt, "export-words");
    assert_eq!(
        rt.file_dialog().map(|(kind, _)| kind),
        Some(rune::FileDialogKind::Save)
    );
    rt.resolve_file_dialog(Some(out.clone())).unwrap();
    rt.frame(1.0 / 60.0);
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "ratatui\nZoë Halloway\nKubernetes\n"
    );
    let _ = std::fs::remove_dir_all(dir);
    rt.state.cfg.polish.dictionary.clear();
    rt.state.changed();
}

/// Say this, get that: written in two fields, changed by clicking it, taken
/// out with its ✕, and in and out as plain text.
#[test]
fn replacements_are_a_list_to_add_to_change_and_share() {
    let mut rt = window();
    rt.state.cfg.polish.replacements.clear();
    click(&mut rt, "cleanup");
    unfold(&mut rt, "replacements");
    click(&mut rt, "say-input");
    type_text(&mut rt, "my email");
    click(&mut rt, "says-input");
    type_text(&mut rt, "sam@example.com");
    click(&mut rt, "add-replacement");
    let saved = |rt: &Runtime<Studio>| {
        rt.state
            .cfg
            .polish
            .replacements
            .iter()
            .map(|r| (r.say.clone(), r.text.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        saved(&rt),
        [("my email".to_string(), "sam@example.com".to_string())]
    );
    assert!(rt.state.say.text.is_empty() && rt.state.says.text.is_empty());
    // Several lines.
    click(&mut rt, "say-input");
    type_text(&mut rt, "sign off");
    click(&mut rt, "says-input");
    rt.paste("Thanks,\nSam");
    rt.frame(1.0 / 60.0);
    click(&mut rt, "add-replacement");
    assert_eq!(
        saved(&rt)[1],
        ("sign off".to_string(), "Thanks,\nSam".to_string())
    );
    assert!(rt.find("replacements-block/list/rep1/text").is_some());
    // A click brings one back to change it; the button says Save.
    click(&mut rt, "rep0");
    assert_eq!(rt.state.say.text, "my email");
    click(&mut rt, "says-input");
    type_text(&mut rt, "!");
    assert!(rt.find("add-replacement").is_some());
    click(&mut rt, "add-replacement");
    assert_eq!(
        saved(&rt)[0],
        ("my email".to_string(), "sam@example.com!".to_string())
    );
    assert_eq!(saved(&rt).len(), 2);
    assert_eq!(
        Config::load().polish.replacements,
        rt.state.cfg.polish.replacements,
        "written to the settings file"
    );
    click(&mut rt, "rep0/remove");
    assert_eq!(saved(&rt).len(), 1);
    // Out to a file and back in.
    let dir = std::env::temp_dir().join(format!("wrat-reps-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("out.txt");
    click(&mut rt, "export-replacements");
    rt.resolve_file_dialog(Some(out.clone())).unwrap();
    rt.frame(1.0 / 60.0);
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "sign off => Thanks,\\nSam\n"
    );
    std::fs::write(
        &out,
        "my link => https://example.com/sam\nsign off => Thanks,\\nSam\n",
    )
    .unwrap();
    click(&mut rt, "import-replacements");
    rt.resolve_file_dialog(Some(out)).unwrap();
    rt.frame(1.0 / 60.0);
    assert_eq!(saved(&rt).len(), 2);
    assert_eq!(rt.state.note, "1 replacement added");
    let _ = std::fs::remove_dir_all(dir);
    rt.state.cfg.polish.replacements.clear();
    rt.state.changed();
}

/// Style per app: added from the apps open now, each with a style, a
/// language and instructions of its own, and taken out again.
#[test]
fn apps_get_a_style_language_and_instructions_of_their_own() {
    let mut rt = window();
    rt.state.cfg.polish.apps.clear();
    rt.state.list_apps = || {
        vec![
            ("Mail".into(), "com.apple.mail".into()),
            ("wrat".into(), crate::session::BUNDLE_ID.into()),
        ]
    };
    click(&mut rt, "cleanup");
    unfold(&mut rt, "app-styles");
    click(&mut rt, "add-app");
    let menu = opened(&rt, "add-app");
    assert!(menu.find("com.apple.mail").is_some());
    assert!(
        menu.find(crate::session::BUNDLE_ID).is_none(),
        "not wrat itself"
    );
    pick(&mut rt, "com.apple.mail");
    let rule = |rt: &Runtime<Studio>| rt.state.cfg.polish.apps[0].clone();
    assert_eq!(
        (
            rule(&rt).app.as_str(),
            rule(&rt).name.as_str(),
            rule(&rt).style.as_str()
        ),
        ("com.apple.mail", "Mail", "")
    );
    click(&mut rt, "app0/top/style-pick");
    opened(&rt, "style-pick");
    pick(&mut rt, "email");
    click(&mut rt, "app0/top/lang-pick");
    opened(&rt, "lang-pick");
    pick(&mut rt, super::apps::NONE);
    assert_eq!(
        (rule(&rt).style.as_str(), rule(&rt).translate.as_str()),
        ("email", "off")
    );
    click(&mut rt, "app0/bottom/notes-box");
    type_text(&mut rt, "Sign as Sam.");
    click(&mut rt, "app0/bottom/save-notes");
    assert_eq!(rule(&rt).instructions, "Sign as Sam.");
    assert_eq!(
        Config::load().polish.apps,
        rt.state.cfg.polish.apps,
        "written to the settings file"
    );
    // What a take into Mail gets.
    let setup = polish::Setup::from_cfg(&rt.state.cfg, Some("com.apple.mail"));
    assert_eq!(
        (setup.style.as_str(), setup.translate.as_str()),
        ("email", "")
    );
    assert!(setup.instructions.ends_with("Sign as Sam."));
    // Back to the default style from the menu; every open app has a rule now.
    click(&mut rt, "app0/top/style-pick");
    pick(&mut rt, super::apps::DEFAULT);
    assert!(rule(&rt).style.is_empty());
    click(&mut rt, "add-app");
    assert!(rt.popup_menu().is_none());
    assert_eq!(rt.state.note, "No other apps are open");
    click(&mut rt, "app0/top/remove");
    assert!(rt.state.cfg.polish.apps.is_empty());
    rt.state.changed();
}

/// Everything at once: the sidebar holds every page, About and the state
/// line without overlap, and every card of the busiest pages (Speech with
/// its model library, Post-processing with its four, About) fits the page,
/// down to the smallest window.
#[test]
fn the_sidebar_and_the_busiest_pages_fit_together() {
    for size in [REAL, SMALLEST] {
        let mut rt = window_sized(size);
        rt.state.cfg.engine = "whispercpp".into();
        rt.state.unfolded = vec!["engines", "dictionary", "replacements", "app-styles"];
        click(&mut rt, "home");
        let (nav, _) = rt.presented("nav").expect("nav");
        let (about, _) = rt.presented("about").expect("about");
        let (state, _) = rt.presented("state").expect("state");
        assert!(
            nav[1] + nav[3] <= about[1],
            "pages run into About at {size:?}: {nav:?} {about:?}"
        );
        assert!(
            about[1] + about[3] <= state[1] && state[1] + state[3] <= size.1,
            "About and the state at {size:?}: {about:?} {state:?}"
        );
        for (tab, cards) in [
            ("engine", &["speech-top", "offers", "library", "input"][..]),
            (
                "cleanup",
                &["rewrite", "voice", "apps", "dictionary", "replacements"][..],
            ),
            ("about", &["updates", "links"][..]),
        ] {
            click(&mut rt, tab);
            let (page, _) = rt
                .presented(&format!("content-{:?}", rt.state.tab))
                .expect("page");
            for key in cards {
                let (r, _) = reveal_rect(&mut rt, key);
                assert!(
                    r[0] >= page[0] - 0.5 && r[0] + r[2] <= page[0] + page[2] + 0.5,
                    "{key} at {size:?}: {r:?} in {page:?}"
                );
            }
        }
    }
}

/// Every control on every page has a name a screen reader can say, and
/// every switch says whether it is on.
#[test]
fn every_control_on_every_page_has_a_name() {
    fn walk(v: &serde_json::Value, page: &str, bad: &mut Vec<String>) {
        let role = v["role"].as_str().unwrap_or("");
        let acts = v["actions"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>())
            .unwrap_or_default();
        let control = acts.contains(&"click")
            || [
                "button",
                "switch",
                "checkBox",
                "radioButton",
                "tab",
                "comboBox",
                "slider",
                "textInput",
                "multilineTextInput",
            ]
            .contains(&role);
        let name = v["name"].as_str().unwrap_or("").trim();
        let what = format!("{page}: {role} {}", v["key"].as_str().unwrap_or("?"));
        if control && name.is_empty() && v["placeholder"].as_str().unwrap_or("").is_empty() {
            bad.push(format!("{what} has no name"));
        }
        if role == "switch" {
            let states = v["states"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>())
                .unwrap_or_default();
            if !states.iter().any(|s| *s == "checked" || *s == "unchecked") {
                bad.push(format!("{what} ({name}) says neither on nor off"));
            }
        }
        for c in v["children"].as_array().into_iter().flatten() {
            walk(c, page, bad);
        }
    }
    let mut rt = window();
    let mut bad = Vec::new();
    rt.state.unfolded = vec![
        "engines",
        "dictionary",
        "replacements",
        "app-styles",
        "recordings",
        "meeting-files",
    ];
    rt.state.held.past = vec![super::meetings_page::Past {
        path: "/tmp/a.md".into(),
        title: "Release planning".into(),
        when: "Today".into(),
        says: String::new(),
        summary: false,
    }];
    let tabs = [
        Tab::Home,
        Tab::History,
        Tab::Look,
        Tab::Engine,
        Tab::Shortcuts,
        Tab::Cleanup,
        Tab::Access,
        Tab::About,
        Tab::Meetings,
        Tab::Notes,
    ];
    for tab in tabs {
        rt.update(|s, _| s.tab = tab);
        rt.frame(1.0 / 60.0);
        walk(&rt.accessibility_json(), &format!("{tab:?}"), &mut bad);
    }
    for step in 0..super::setup::STEPS.len() {
        rt.update(|s, _| s.setup = Some(step));
        rt.frame(1.0 / 60.0);
        walk(
            &rt.accessibility_json(),
            &format!("setup step {step}"),
            &mut bad,
        );
    }
    rt.update(|s, _| s.setup = None);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The keys a take listens for: a card of their own on Shortcuts, each set
/// with the recorder and removable; clean starts as ⌃C, the rest empty; a
/// bare modifier is refused; one combo is never two jobs, global or not.
#[test]
fn during_a_take_shortcuts_are_set_like_the_others() {
    let mut rt = window();
    click(&mut rt, "shortcuts");
    let clean = TAKE
        + hotkeys::TAKE_KEYS
            .iter()
            .position(|(k, ..)| *k == hotkeys::TakeKey::Clean)
            .unwrap();
    let stop = TAKE
        + hotkeys::TAKE_KEYS
            .iter()
            .position(|(k, ..)| *k == hotkeys::TakeKey::Stop)
            .unwrap();
    assert!(rt.find("during").is_some() && rt.find("during-hint").is_some());
    assert_eq!(
        rt.state.cfg.take_keys.clean.as_deref(),
        Some("ctrl+c"),
        "clean starts on ⌃C"
    );
    for (j, (key, ..)) in hotkeys::TAKE_KEYS.iter().enumerate() {
        assert!(rt.find(&format!("recorder{}", TAKE + j)).is_some());
        if *key != hotkeys::TakeKey::Clean {
            assert!(
                rt.state.cfg.take_keys.get(*key).is_none(),
                "{key:?} starts empty"
            );
        }
    }
    // Set one, as any other.
    click(&mut rt, &format!("recorder{stop}"));
    press(
        &mut rt,
        Key::Enter,
        Mods {
            ctrl: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.cfg.take_keys.stop.as_deref(), Some("ctrl+enter"));
    // A bare modifier can't be registered: refused, nothing changes.
    rt.state.capturing = Some(clean);
    rt.state.set_slot(
        clean,
        Some(Combo {
            ctrl: true,
            shift: true,
            ..Combo::default()
        }),
    );
    assert_eq!(rt.state.cfg.take_keys.clean.as_deref(), Some("ctrl+c"));
    assert!(rt.state.note.contains("needs a key"), "{}", rt.state.note);
    assert_eq!(rt.state.capturing, None);
    // Taken by a global shortcut: it leaves the take's.
    click(&mut rt, "recorder1");
    press(
        &mut rt,
        Key::Enter,
        Mods {
            ctrl: true,
            ..Mods::default()
        },
    );
    assert_eq!(rt.state.cfg.hotkey_desktop.as_deref(), Some("ctrl+enter"));
    assert_eq!(rt.state.cfg.take_keys.stop, None, "one combo, one job");
    // Clean can be removed, and it says when it means nothing.
    click(&mut rt, &format!("clear{clean}"));
    assert_eq!(rt.state.cfg.take_keys.clean, None);
    assert!(
        super::shortcuts::take_about(&rt.state, hotkeys::TakeKey::Clean)
            .contains("Needs a rewrite")
    );
    rt.state.cfg.polish.backend = "ollama".into();
    assert!(super::shortcuts::take_about(&rt.state, hotkeys::TakeKey::Clean).contains("On a key"));
    // Saved: a fresh read has them.
    let disk = Config::load();
    assert_eq!((disk.take_keys.clean, disk.take_keys.stop), (None, None));
    // Show shortcuts is a global shortcut like Search history.
    assert_eq!(slot_title(5), "Show shortcuts");
    click(&mut rt, "recorder5");
    press(&mut rt, Key::Function(19), Mods::default());
    assert!(
        rt.state
            .cfg
            .hotkeys()
            .contains(&("f19".to_string(), Some(hotkeys::SHEET)))
    );
}

/// Where a during-a-take key goes: the take's own to the session; Open,
/// History and the sheet to the window, never to the session.
#[test]
fn take_keys_and_the_sheet_are_routed_where_they_belong() {
    use hotkeys::{Fired, TakeKey};
    let (tx, rx) = std::sync::mpsc::channel();
    for key in [
        TakeKey::Clean,
        TakeKey::Stop,
        TakeKey::Cancel,
        TakeKey::View,
        TakeKey::Colors,
    ] {
        assert!(route(Fired::Take(key), &tx, None));
        assert!(matches!(rx.try_recv(), Ok(Cmd::Fired(Fired::Take(k))) if k == key));
    }
    for fired in [
        Fired::Take(TakeKey::Open),
        Fired::Take(TakeKey::History),
        Fired::Press(Some(hotkeys::SHEET)),
    ] {
        assert!(route(fired, &tx, None));
        assert!(rx.try_recv().is_err(), "{fired:?}");
    }
    assert!(crate::tray::has_item("shortcuts"));
}

/// `?` in the window and the Shortcuts page's button bring up the sheet; `?`
/// typed into a field is only typed.
#[test]
fn question_mark_and_show_all_open_the_sheet() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    let mut rt = window();
    rt.state.sheet = Some(Arc::new(|| {
        ASKED.fetch_add(1, Ordering::SeqCst);
    }));
    press(
        &mut rt,
        Key::Text("?".into()),
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(ASKED.load(Ordering::SeqCst), 1);
    click(&mut rt, "shortcuts");
    click(&mut rt, "show-sheet");
    assert_eq!(ASKED.load(Ordering::SeqCst), 2);
    click(&mut rt, "cleanup");
    click(&mut rt, "instructions-field");
    press(
        &mut rt,
        Key::Text("?".into()),
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(ASKED.load(Ordering::SeqCst), 2, "typed, not a shortcut");
    assert!(rt.state.instructions.text.ends_with('?'));
}

/// Clean takes: a three-way switch at the top of the rewrite card, saved,
/// saying what each way does.
#[test]
fn clean_mode_is_set_at_the_top_of_the_rewrite_card() {
    use wrat_core::config::CleanMode;
    let mut rt = window();
    rt.state.cfg.polish.backend = "ollama".into();
    click(&mut rt, "cleanup");
    let paths: Vec<String> = rt
        .elements()
        .into_iter()
        .map(|e| e.path)
        .filter(|p| p.ends_with("clean-mode") || p.ends_with("/backend"))
        .collect();
    let (mode, _) = rt
        .presented("clean-mode")
        .unwrap_or_else(|| panic!("clean mode row in {paths:?}"));
    let (backend, _) = rt.presented("backend").expect("backend row");
    assert!(mode[1] < backend[1], "at the top");
    assert_eq!(rt.state.cfg.polish.clean, CleanMode::Always);
    click(&mut rt, "clean-control/segments/key");
    assert_eq!(rt.state.cfg.polish.clean, CleanMode::Key);
    let about = |rt: &Runtime<Studio>| {
        rt.elements()
            .into_iter()
            .find(|e| e.path.contains("clean-mode/words/about"))
            .and_then(|e| e.text)
            .unwrap_or_default()
    };
    assert!(
        about(&rt).contains("Only takes you press"),
        "{}",
        about(&rt)
    );
    click(&mut rt, "clean-control/segments/off");
    assert_eq!(Config::load().polish.clean, CleanMode::Off);
    assert_eq!(about(&rt), "Takes are pasted as said");
    rt.state.cfg.polish.backend.clear();
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("clean-mode").is_none() && rt.find("run-on-ollama").is_some(),
        "off: the places it can run instead"
    );
}

/// Position: the presets one click each, Custom once it was dragged, and
/// Reset back to the start.
#[test]
fn the_capsule_goes_to_a_preset_or_where_it_was_dragged() {
    let mut rt = window();
    click(&mut rt, "look");
    click(&mut rt, "place-pick");
    let menu = opened(&rt, "place-pick");
    assert!(menu.find("custom").is_none(), "nothing dragged yet");
    rt.resolve_popup(None).unwrap();
    rt.frame(1.0 / 60.0);
    for (id, _, edge, align) in crate::place::PRESETS {
        click(&mut rt, "place-pick");
        pick(&mut rt, id);
        assert_eq!(
            (
                rt.state.cfg.desk.edge.as_str(),
                rt.state.cfg.desk.align.as_str()
            ),
            (edge, align),
            "{id}"
        );
        assert!(!rt.state.cfg.desk.custom);
    }
    // Dragged: Custom, and where it went is kept.
    rt.state.dragged_to([300.0, 400.0, 320.0, 48.0]);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(rt.state.cfg.desk.custom);
    click(&mut rt, "place-pick");
    let menu = opened(&rt, "place-pick");
    assert!(menu.find("custom").is_some());
    rt.resolve_popup(None).unwrap();
    rt.frame(1.0 / 60.0);
    let disk = Config::load();
    assert!(disk.desk.custom && disk.desk.spots.len() == 1);
    assert_eq!((disk.desk.spots[0].x, disk.desk.spots[0].w), (300.0, 320.0));
    // A preset size while dragged: the spot takes it where it is.
    click(&mut rt, "size-control/segments/large");
    assert_eq!(
        (
            rt.state.cfg.desk.spots[0].x,
            rt.state.cfg.desk.spots[0].w,
            rt.state.cfg.desk.spots[0].h
        ),
        (300.0, 348.0, 52.0)
    );
    // A preset again, then Custom again: it goes back where it was.
    click(&mut rt, "place-pick");
    pick(&mut rt, "bottom");
    assert!(!rt.state.cfg.desk.custom);
    click(&mut rt, "place-pick");
    pick(&mut rt, "custom");
    assert!(rt.state.cfg.desk.custom);
    // Reset: as it started.
    click(&mut rt, "reset-place");
    let d = &rt.state.cfg.desk;
    assert!(!d.custom && d.spots.is_empty());
    assert_eq!(
        (d.edge.as_str(), d.align.as_str(), d.size.as_str()),
        ("top", "center", "medium")
    );
}

/// The new cards fit beside the others, at both window sizes.
#[test]
fn the_shortcuts_and_look_cards_fit_the_page() {
    for size in [REAL, SMALLEST] {
        let mut rt = window_sized(size);
        rt.state.cfg.desk.custom = true;
        rt.state.cfg.polish.backend = "ollama".into();
        for (tab, cards) in [
            (
                "shortcuts",
                &["hotkeys", "during", "behaviour", "show-sheet"][..],
            ),
            ("look", &["on-screen", "position", "reset-place"][..]),
            ("cleanup", &["clean-mode"][..]),
        ] {
            click(&mut rt, tab);
            let (page, _) = rt
                .presented(&format!("content-{:?}", rt.state.tab))
                .expect("page");
            for key in cards {
                let (r, _) = reveal_rect(&mut rt, key);
                assert!(
                    r[0] >= page[0] - 0.5 && r[0] + r[2] <= page[0] + page[2] + 0.5,
                    "{key} at {size:?}: {r:?} in {page:?}"
                );
            }
        }
    }
}

#[test]
fn terminal_style_shortcuts_cycle_views_palettes_modes_tabs_and_history() {
    COPIED.lock().unwrap().clear();
    let mut rt = with_history(&["first take", "second take", "cleaned latest take"]);
    heard_as(&mut rt, "um cleaned latest take");
    rt.invalidate();
    rt.frame(1.0 / 60.0);

    // v cycles visualizer view live
    let before_viz = rt.state.cfg.desk.viz.clone();
    press(&mut rt, Key::Text("v".into()), Mods::default());
    assert_ne!(rt.state.cfg.desk.viz, before_viz);
    assert!(!rt.state.cfg.randomize);

    // t cycles colour palette live
    let before_theme = rt.state.cfg.theme.clone();
    press(&mut rt, Key::Text("t".into()), Mods::default());
    assert_ne!(rt.state.cfg.theme, before_theme);
    assert!(!rt.state.cfg.randomize);

    // d toggles floating overlay mode (capsule <-> stage/display)
    assert_eq!(rt.state.cfg.desk.mode, "pill");
    press(&mut rt, Key::Text("d".into()), Mods::default());
    assert_eq!(rt.state.cfg.desk.mode, "stage");
    press(&mut rt, Key::Text("d".into()), Mods::default());
    assert_eq!(rt.state.cfg.desk.mode, "pill");

    // c copies latest transcript; u toggles Raw vs. Cleaned
    press(&mut rt, Key::Text("c".into()), Mods::default());
    assert_eq!(
        COPIED.lock().unwrap().last().map(String::as_str),
        Some("cleaned latest take")
    );
    press(&mut rt, Key::Text("u".into()), Mods::default());
    assert!(rt.state.show_raw);
    press(&mut rt, Key::Text("c".into()), Mods::default());
    assert_eq!(
        COPIED.lock().unwrap().last().map(String::as_str),
        Some("um cleaned latest take")
    );
    press(&mut rt, Key::Text("u".into()), Mods::default());
    assert!(!rt.state.show_raw);

    // Cmd+1..Cmd+9 switch pages, in the sidebar's order
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    for (digit, expected) in [
        ('2', Tab::History),
        ('3', Tab::Meetings),
        ('4', Tab::Notes),
        ('5', Tab::Look),
        ('6', Tab::Engine),
        ('7', Tab::Shortcuts),
        ('8', Tab::Cleanup),
        ('9', Tab::Access),
        ('1', Tab::Home),
    ] {
        press(&mut rt, Key::Command(digit), cmd);
        assert_eq!(rt.state.tab, expected, "Cmd+{digit}");
    }

    // j / k + Enter on History page navigate and copy selected take
    press(&mut rt, Key::Command('2'), cmd);
    assert_eq!(rt.state.tab, Tab::History);
    assert_eq!(rt.state.selected, 0);
    press(&mut rt, Key::Text("j".into()), Mods::default());
    assert_eq!(rt.state.selected, 1);
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(
        COPIED.lock().unwrap().last().map(String::as_str),
        Some("second take")
    );
    press(&mut rt, Key::Text("k".into()), Mods::default());
    assert_eq!(rt.state.selected, 0);

    // Shortcuts must NOT fire while focused in a text input
    let viz_now = rt.state.cfg.desk.viz.clone();
    let mode_now = rt.state.cfg.desk.mode.clone();
    click(&mut rt, "find-box");
    assert!(rt.state.find.focused);
    press(&mut rt, Key::Text("v".into()), Mods::default());
    press(&mut rt, Key::Text("d".into()), Mods::default());
    assert_eq!(rt.state.cfg.desk.viz, viz_now);
    assert_eq!(rt.state.cfg.desk.mode, mode_now);
}

#[test]
fn dictation_stats_and_raw_toggle_work_on_home_and_history() {
    COPIED.lock().unwrap().clear();
    let mut rt = with_history(&[
        "hello world from wrat",
        "this is a second dictation take with ten total words",
    ]);
    heard_as(
        &mut rt,
        "um this is a second dictation take with ten total words",
    );
    rt.state.status.seconds = 4.0;
    rt.invalidate();
    rt.frame(1.0 / 60.0);

    let st = home::dictation_stats(&rt.state);
    assert_eq!(st.takes, 2);
    assert_eq!(st.words, 14);
    assert!(st.saved_secs > 0);
    assert_eq!(home::format_saved(61), "a minute");
    assert_eq!(home::format_saved(180), "3 minutes");
    assert_eq!(home::format_saved(7300), "2 hours");

    // The stats and the Raw and Clean switch are on Dictate.
    assert!(rt.find("stats").is_some());
    click(&mut rt, "version-control/segments/raw");
    assert!(rt.state.show_raw);
    click(&mut rt, "copy-last");
    assert_eq!(
        COPIED.lock().unwrap().last().map(String::as_str),
        Some("um this is a second dictation take with ten total words")
    );

    // History also reflects Raw/Cleaned toggle and copies the active view
    click(&mut rt, "history");
    assert!(rt.find("entry0/actions/raw").is_some());
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(
        COPIED.lock().unwrap().last().map(String::as_str),
        Some("um this is a second dictation take with ten total words")
    );
    click(&mut rt, "entry0/actions/raw");
    assert!(!rt.state.show_raw);
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(
        COPIED.lock().unwrap().last().map(String::as_str),
        Some("this is a second dictation take with ten total words")
    );
}

#[test]
fn the_usual_apps_and_the_small_mlx_models_are_a_click_away() {
    COPIED.lock().unwrap().clear();
    let mut rt = window();
    rt.state.copy = fake_copy;
    // Seed a custom Slack rule to verify they never overwrite user rules.
    rt.state.cfg.polish.apps.push(wrat_core::config::AppStyle {
        app: "com.tinyspeck.slackmacgap".into(),
        name: "Slack".into(),
        style: "formal".into(),
        translate: String::new(),
        instructions: "Keep my custom rule".into(),
    });
    click(&mut rt, "cleanup");
    unfold(&mut rt, "app-styles");
    click(&mut rt, "add-usual-apps");

    assert_eq!(rt.state.cfg.polish.apps.len(), apps::USUAL_APPS.len());
    let slack = rt
        .state
        .cfg
        .polish
        .apps
        .iter()
        .find(|r| r.app == "com.tinyspeck.slackmacgap")
        .unwrap();
    assert_eq!(slack.style, "formal");
    assert_eq!(slack.instructions, "Keep my custom rule");
    let mail = rt
        .state
        .cfg
        .polish
        .apps
        .iter()
        .find(|r| r.app == "com.apple.mail")
        .unwrap();
    assert_eq!(mail.style, "email");
    let vscode = rt
        .state
        .cfg
        .polish
        .apps
        .iter()
        .find(|r| r.app == "com.microsoft.VSCode")
        .unwrap();
    assert_eq!(vscode.style, "code");

    // Clicking again is idempotent.
    let count = rt.state.cfg.polish.apps.len();
    click(&mut rt, "add-usual-apps");
    assert_eq!(rt.state.cfg.polish.apps.len(), count);

    // MLX has small models to pick from before any is on this Mac.
    click(&mut rt, "run-on-mlx");
    click(&mut rt, "polish-model-pick");
    opened(&rt, "polish-model-pick");
    pick(&mut rt, cleanup::MLX_PICKS[1].0);
    assert_eq!(
        rt.state.cfg.polish.models.get("mlx").map(String::as_str),
        Some(cleanup::MLX_PICKS[1].0)
    );
}

#[test]
fn all_pages_fit_compact_600x460_window() {
    let compact = (600.0, 460.0);
    let mut rt = window_sized(compact);
    for tab in [
        "home",
        "history",
        "meetings",
        "notes",
        "look",
        "engine",
        "shortcuts",
        "cleanup",
        "access",
        "about",
    ] {
        click(&mut rt, tab);
        let (page, _) = rt
            .presented(&format!("content-{:?}", rt.state.tab))
            .expect("page");
        assert!(
            page[0] + page[2] <= compact.0 + 0.5,
            "{tab} at {compact:?}: {page:?}"
        );
    }
}

#[test]
fn the_setups_look_step_changes_the_look_and_frees_the_overlay() {
    let (mut rt, rx) = listening();
    rt.state.open_setup();
    rt.state.setup_step(super::setup::LOOK);
    rt.invalidate();
    rt.frame(1.0 / 60.0);

    assert!(rt.state.adjusting);
    let cmds: Vec<Cmd> = rx.try_iter().collect();
    assert!(cmds.iter().any(|c| matches!(c, Cmd::SetAdjusting(true))));

    // The swatches change the look at once.
    assert!(rt.find("setup-look").is_some());
    assert!(rt.find("setup-overlay-hint").is_some());
    click(&mut rt, "warp");
    assert_eq!(rt.state.cfg.desk.viz, "warp");
    click(&mut rt, "palettes/palette-synthwave");
    assert_eq!(rt.state.cfg.theme, "synthwave");

    // Finishing setup locks floating overlay adjustment again.
    rt.state.close_setup();
    assert!(!rt.state.adjusting);
    let cmds: Vec<Cmd> = rx.try_iter().collect();
    assert!(cmds.iter().any(|c| matches!(c, Cmd::SetAdjusting(false))));

    // The Look page's switch controls SetAdjusting.
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    click(&mut rt, "look");
    click(&mut rt, "adjust-overlay");
    assert!(rt.state.adjusting);
    let cmds: Vec<Cmd> = rx.try_iter().collect();
    assert!(cmds.iter().any(|c| matches!(c, Cmd::SetAdjusting(true))));
    click(&mut rt, "adjust-overlay");
    assert!(!rt.state.adjusting);
    let cmds: Vec<Cmd> = rx.try_iter().collect();
    assert!(cmds.iter().any(|c| matches!(c, Cmd::SetAdjusting(false))));
}

#[test]
fn the_style_changes_on_dictate_and_examples_never_overwrite() {
    let mut rt = window();
    // Without a rewrite, the style's menu leads to where one is set up.
    click(&mut rt, "use-style");
    pick(&mut rt, "wrat:more");
    assert_eq!(rt.state.tab, Tab::Cleanup);
    rt.state.cfg.polish.backend = "ollama".into();
    click(&mut rt, "home");
    click(&mut rt, "use-style");
    opened(&rt, "use-style");
    pick(&mut rt, "code");
    assert_eq!(rt.state.cfg.polish.style, "code");

    // The example replacements go in once, around what is there.
    rt.state
        .cfg
        .polish
        .replacements
        .push(wrat_core::config::Replacement {
            say: "shrug".into(),
            text: "custom-shrug".into(),
        });
    click(&mut rt, "cleanup");
    unfold(&mut rt, "replacements");
    click(&mut rt, "add-starter-snippets");
    assert_eq!(
        rt.state.cfg.polish.replacements.len(),
        words::STARTER_SNIPPETS.len()
    );
    let shrug = rt
        .state
        .cfg
        .polish
        .replacements
        .iter()
        .find(|r| r.say == "shrug")
        .unwrap();
    assert_eq!(shrug.text, "custom-shrug");
    let todo = rt
        .state
        .cfg
        .polish
        .replacements
        .iter()
        .find(|r| r.say == "todo")
        .unwrap();
    assert_eq!(todo.text, "- [ ] ");

    // Clicking again is idempotent.
    let count = rt.state.cfg.polish.replacements.len();
    click(&mut rt, "add-starter-snippets");
    assert_eq!(rt.state.cfg.polish.replacements.len(), count);
}

/// An example goes under what is already written, once, and is saved.
#[test]
fn examples_add_to_the_instructions() {
    let mut rt = window();
    rt.state.cfg.polish.instructions = "Sign off as Sam.".into();
    click(&mut rt, "cleanup");
    for _ in 0..2 {
        click(&mut rt, "add-example");
        opened(&rt, "add-example");
        pick(&mut rt, "british");
    }
    assert_eq!(
        rt.state.cfg.polish.instructions,
        "Sign off as Sam.\nUse British spelling."
    );
    assert_eq!(rt.state.instructions.text, rt.state.cfg.polish.instructions);
}

/// Everything the page says, as a screen reader would hear it.
fn on_page(rt: &Runtime<Studio>) -> Vec<String> {
    fn walk(v: &serde_json::Value, all: &mut Vec<String>) {
        for key in ["name", "value"] {
            all.extend(v[key].as_str().map(str::to_string));
        }
        for c in v["children"].as_array().into_iter().flatten() {
            walk(c, all);
        }
    }
    let mut all = Vec::new();
    walk(&rt.accessibility_json(), &mut all);
    all
}

/// These entries in the scratch history, on disk, and read from there.
fn history_on_disk(rt: &mut Runtime<Studio>, entries: &[wrat_core::history::Entry]) {
    if let Some(path) = wrat_core::history::file_path() {
        let _ = std::fs::remove_file(path);
    }
    for e in entries {
        wrat_core::history::append(e);
    }
    rt.state.index = Index::new();
    rt.state.refresh_history();
    rt.state.copy = fake_copy;
    settle(rt);
}

/// A few frames, for what was set on the state to show.
fn settle(rt: &mut Runtime<Studio>) {
    rt.invalidate();
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

fn take(ago: u64, text: &str, raw: Option<&str>) -> wrat_core::history::Entry {
    wrat_core::history::Entry {
        text: text.into(),
        raw: raw.map(str::to_string),
        timestamp: search::now() - ago,
        engine: "parakeet".into(),
        ..Default::default()
    }
}

/// A rewrite takes the place of the words it was made from, on Dictate and
/// in the history alike, and can be undone back to what was said.
#[test]
fn a_take_is_rewritten_in_place_and_back() {
    let mut rt = window();
    let said = take(5, "Tuesday at three.", Some("um tuesday at three"));
    history_on_disk(&mut rt, &[take(90, "One.", None), said.clone()]);
    // Without a backend the menu leads to where one is set up.
    click(&mut rt, "rewrite-as");
    let menu = opened(&rt, "rewrite-as");
    assert!(menu.find("wrat:setup").is_some() && menu.find("email").is_none());
    pick(&mut rt, "wrat:undo");
    assert_eq!(
        rt.state.last_shown().as_deref(),
        Some("um tuesday at three")
    );
    click(&mut rt, "rewrite-as");
    pick(&mut rt, "wrat:undo");
    assert_eq!(rt.state.last_shown().as_deref(), Some("Tuesday at three."));

    rt.state.cfg.polish.backend = "ollama".into();
    let old = rt.state.latest().cloned().unwrap();
    rt.state
        .rewrote(&old, Ok("Hello,\nTuesday at three.\nSam".into()));
    settle(&mut rt);
    let on_disk = wrat_core::history::last().unwrap();
    assert_eq!(on_disk.text, "Hello,\nTuesday at three.\nSam");
    assert_eq!(on_disk.raw.as_deref(), Some("um tuesday at three"));
    assert_eq!(rt.state.index.len(), 2);

    // The same menu in the history, and what went wrong under the words.
    click(&mut rt, "history");
    let id = rt.state.hits.ids[0];
    let button = format!("entry0/actions/again{id}");
    click(&mut rt, &button);
    assert!(opened(&rt, &button).find("email").is_some());
    pick(&mut rt, "wrat:undo");
    assert_eq!(
        wrat_core::history::last().unwrap().text,
        "Tuesday at three."
    );
    let old = rt.state.latest().cloned().unwrap();
    rt.state.rewrote(&old, Err("ollama is not running".into()));
    settle(&mut rt);
    assert!(on_page(&rt).contains(&"Ollama is not running".to_string()));

    // Said in words what to change.
    click(&mut rt, &button);
    pick(&mut rt, "wrat:say");
    click(&mut rt, "wish");
    type_text(&mut rt, "shorter");
    assert!(rt.state.typing());
    press(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.rewriting(&old) && rt.find("wish").is_none());
    assert_eq!(rt.state.copied, None, "the row under it was not pressed");
}

/// Every button on the Meetings page asks the session for what it says, and
/// throwing a recording away asks first.
#[test]
fn a_meeting_is_run_from_its_page() {
    use crate::session::{Ask, Recording, Waiting, WriteUp};
    let (mut rt, rx) = listening();
    let asks = |rx: &std::sync::mpsc::Receiver<Cmd>| -> Vec<Ask> {
        rx.try_iter()
            .filter_map(|c| match c {
                Cmd::Meeting(ask) if !matches!(ask, Ask::Watch(_)) => Some(ask),
                _ => None,
            })
            .collect()
    };
    click(&mut rt, "meetings");
    assert!(on_page(&rt).contains(&"Audio and text stay on this Mac".to_string()));
    click(&mut rt, "start-meeting");
    assert_eq!(asks(&rx), [Ask::Start]);

    let mut status = Status::default();
    status.meetings.recording = Some(Recording {
        paused: false,
        seconds: 3,
        problem: None,
        listening: true,
    });
    rt.state.set_status(status.clone());
    settle(&mut rt);
    click(&mut rt, "pause-meeting");
    click(&mut rt, "discard-meeting");
    assert_eq!(asks(&rx), [Ask::Pause], "it only asks");
    click(&mut rt, "discard-no");
    click(&mut rt, "discard-meeting");
    click(&mut rt, "discard-yes");
    click(&mut rt, "finish-meeting");
    assert_eq!(asks(&rx), [Ask::Discard, Ask::Finish]);

    status.meetings.recording = None;
    status.meetings.writing = vec![WriteUp {
        percent: 40,
        summarising: false,
    }];
    status.meetings.unfinished = vec![Waiting {
        started: 1_796_000_000,
        seconds: 1900.0,
    }];
    rt.state.set_status(status);
    settle(&mut rt);
    assert!(on_page(&rt).contains(&"40%".to_string()));
    click(&mut rt, "write-up");
    click(&mut rt, "drop");
    click(&mut rt, "drop-yes");
    assert_eq!(
        asks(&rx),
        [
            Ask::FinishUnfinished(1_796_000_000),
            Ask::DiscardUnfinished(1_796_000_000)
        ]
    );
}

/// The meetings in the folder are listed, and one without a summary offers
/// it, saying who would read the text.
#[test]
fn past_meetings_come_from_their_files() {
    let mut rt = window();
    let dir = std::env::temp_dir().join(format!("wrat-past-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("2026-12-03 10.30 Release planning.md"),
        "# Release planning\n\nLength 32:10\n\n## Summary\n\n- Publish on Monday\n\n## Transcript\n\n**You** 0:00 Hello.\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("2026-12-04 14.05.md"),
        "# Meeting, 4 December 2026, 14:05\n\nLength 1:05\n\n## Transcript\n\n**You** 0:00 Hello.\n",
    )
    .unwrap();
    rt.state.cfg.meetings.dir = dir.display().to_string();
    click(&mut rt, "meetings");
    let shown = on_page(&rt);
    for words in ["Release planning", "Publish on Monday", "Meeting", "Hello."] {
        assert!(shown.contains(&words.to_string()), "{words}: {shown:?}");
    }
    assert!(rt.find("meeting0/actions/sum-up").is_none(), "no backend");
    rt.state.cfg.polish.backend = "groq".into();
    settle(&mut rt);
    assert!(on_page(&rt).contains(&"Write a summary with Groq".to_string()));
    assert!(rt.find("meeting1/actions/sum-up").is_none(), "it has one");
    // The setting says who gets the text when it is sent unasked.
    unfold(&mut rt, "meeting-files");
    click(&mut rt, "summary-when-control/segments/always");
    assert_eq!(
        rt.state.cfg.meetings.summary,
        wrat_core::config::Summary::Always
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Notes: one file or one a day, and today's show.
#[test]
fn the_notes_page_reads_todays_file() {
    let (mut rt, rx) = listening();
    let dir = std::env::temp_dir().join(format!("wrat-notes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    rt.state.cfg.notes.path = dir.join("Ideas.md").display().to_string();
    click(&mut rt, "notes");
    assert!(on_page(&rt).contains(&"No notes today".to_string()));
    assert!(rt.find("note-open").is_none(), "there is no file yet");
    click(&mut rt, "take-note");
    assert!(
        rx.try_iter()
            .any(|c| matches!(c, Cmd::Fired(hotkeys::Fired::Press(Some(hotkeys::NOTE)))))
    );
    wrat_core::notes::append(&rt.state.cfg, "Buy lamp oil.").unwrap();
    let status = Status {
        noted: Some("Ideas.md".into()),
        ..Status::default()
    };
    rt.state.set_status(status);
    settle(&mut rt);
    assert!(on_page(&rt).contains(&"Buy lamp oil.".to_string()));
    assert!(rt.find("note-open").is_some());
    // A file each day, and back to the one from before.
    click(&mut rt, "note-dated");
    assert!(rt.state.cfg.notes.path.ends_with("/%Y-%m-%d.md"));
    assert!(rt.state.today.is_empty());
    click(&mut rt, "note-dated");
    assert!(rt.state.cfg.notes.path.ends_with("/Ideas.md"));
    assert_eq!(rt.state.today.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A transcribed file is saved as what is picked.
#[test]
fn a_files_words_are_saved_as_subtitles() {
    let (mut rt, rx) = listening();
    let mut file = take(5, "Good morning.", None);
    file.audio = Some("/tmp/Lecture 4.mp4".into());
    history_on_disk(&mut rt, &[file]);
    click(&mut rt, "file-as-control/segments/vtt");
    assert!(
        on_page(&rt)
            .iter()
            .any(|t| t.ends_with("Transcribes the file again")),
        "its times are not known"
    );
    rt.state.status.timed = Some("/tmp/Lecture 4.mp4".into());
    settle(&mut rt);
    click(&mut rt, "save-beside");
    let save = rx
        .try_iter()
        .find_map(|c| match c {
            Cmd::SaveFile(save) => Some(save),
            _ => None,
        })
        .expect("nothing was sent");
    assert_eq!(save.format, wrat_core::segments::Format::Vtt);
    assert_eq!(
        (save.path.to_str(), save.to),
        (Some("/tmp/Lecture 4.mp4"), None)
    );
    rt.state.status.saved = Some("/tmp/Lecture 4.vtt".into());
    settle(&mut rt);
    assert!(on_page(&rt).contains(&"Saved as Lecture 4.vtt".to_string()));
}

/// What can be said, live words and the three newer shortcuts are switches
/// and rows like the others.
#[test]
fn commands_live_words_and_the_newer_shortcuts_are_settings() {
    let mut rt = window();
    click(&mut rt, "shortcuts");
    for i in 6..9 {
        reveal(&mut rt, &format!("recorder{i}"));
    }
    let names: Vec<&str> = SLOTS.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, crate::sheet::GLOBAL, "the sheet has the same names");
    *rt.state.slot_mut(7) = Some("ctrl+alt+v".into());
    assert_eq!(
        rt.state.cfg.hotkey_paste_last.as_deref(),
        Some("ctrl+alt+v")
    );
    click(&mut rt, "commands-send");
    assert!(rt.state.cfg.commands.send);
    click(&mut rt, "commands-on");
    assert!(!rt.state.cfg.commands.on && rt.find("commands-send").is_none());
    click(&mut rt, "look");
    click(&mut rt, "live-words");
    assert!(!rt.state.cfg.live_words);
}

/// What failed is a press away from another try.
#[test]
fn a_failed_file_can_be_tried_again_from_the_page() {
    let (mut rt, rx) = listening();
    rt.state.status.file_problem = Some("talk.m4a: dns error".into());
    rt.state.status.retry = Some("talk.m4a".into());
    settle(&mut rt);
    click(&mut rt, "try-again");
    assert!(rx.try_iter().any(|c| matches!(c, Cmd::Retry)));
}

/// Long names and long words stay inside the smallest window, and a row's
/// buttons never take the room of its title.
#[test]
fn long_words_and_names_stay_in_the_smallest_window() {
    let word = "Muvaffakiyetsizleştiricileştiriveremeyebileceklerimizdenmişsinizcesine";
    let mut rt = with_history(&[word]);
    rt.set_viewport((600.0, 460.0), 2.0);
    rt.update(|s, _| s.tab = Tab::History);
    settle(&mut rt);
    let (at, _) = rt.presented("text").expect("the words");
    assert!(at[0] + at[2] <= 600.0 && at[3] >= 40.0, "{at:?}");

    rt.update(|s, _| {
        s.cfg.polish.backend = "openrouter".into();
        s.held.past = vec![super::meetings_page::Past {
            title: "Vierteljährliche Geschwindigkeitsüberprüfung".into(),
            when: "Yesterday 14:00, 2 h 4 min".into(),
            ..Default::default()
        }];
        s.tab = Tab::Meetings;
    });
    settle(&mut rt);
    let (name, _) = rt.presented("name").expect("the title");
    assert!(name[2] > 90.0, "{name:?}");
}

/// The window closed on the setup's shortcut step: the shortcut dictates
/// again, and answers on the step once the window is back.
#[test]
fn the_shortcut_works_with_the_setup_closed_on_its_step() {
    use wrat_core::hotkeys::Fired;
    let mut rt = window();
    let (tx, rx) = std::sync::mpsc::channel();
    let dictates = || {
        super::route(Fired::Press(None), &tx, None);
        rx.try_recv().is_ok()
    };
    let s = &mut rt.state;
    s.open = true;
    s.cfg.setup_done = true;
    s.open_setup();
    s.setup_step(super::setup::KEYS);
    assert!(!dictates(), "it answers on the step");
    // As the window's `on_close` does.
    s.open = false;
    s.sync_preview();
    assert!(dictates());
    s.open = true;
    s.sync_preview();
    assert!(!dictates());
    s.close_setup();
    assert!(dictates());
}

/// Under Post-processing, an online service is said to get the words of each
/// take only while it does.
#[test]
fn the_rewrite_page_says_when_words_are_sent() {
    use wrat_core::config::CleanMode;
    let mut rt = window();
    rt.state.tab = Tab::Cleanup;
    rt.state.cfg.polish.backend = "openrouter".into();
    for (clean, words) in [
        (CleanMode::Always, "The words of each take are sent to it"),
        (CleanMode::Key, "sent to it once its key is pressed"),
        (CleanMode::Off, "No take is sent to it"),
    ] {
        rt.state.cfg.polish.clean = clean;
        settle(&mut rt);
        assert!(on_page(&rt).iter().any(|t| t.contains(words)), "{words}");
    }
}

/// A take that quitting cut short is a quiet row on Dictate: it can be
/// transcribed, or deleted once that is confirmed.
#[test]
fn an_unfinished_take_is_offered_on_dictate() {
    let mut rt = window();
    let (tx, rx) = std::sync::mpsc::channel();
    rt.state.tx = Some(tx);
    settle(&mut rt);
    assert!(rt.find("take-finish").is_none());
    let path = std::path::PathBuf::from("/tmp/wrat-unfinished-1.wav");
    rt.state.status.takes = vec![crate::session::Unfinished {
        path: path.clone(),
        started: search::now(),
        seconds: Some(72.4),
    }];
    settle(&mut rt);
    assert!(on_page(&rt).iter().any(|t| t == "1:12"));
    // The row comes up.
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let sent = |rt: &mut Runtime<Studio>, key: &str| {
        click(rt, key);
        settle(rt);
        rx.try_iter()
            .filter(|c| matches!(c, Cmd::FinishTake(_) | Cmd::DropTake(_)))
            .map(|c| format!("{c:?}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        sent(&mut rt, "take-finish"),
        [format!("{:?}", Cmd::FinishTake(path.clone()))]
    );
    assert!(sent(&mut rt, "take-drop").is_empty(), "asked first");
    assert!(sent(&mut rt, "take-no").is_empty());
    assert!(sent(&mut rt, "take-drop").is_empty());
    assert_eq!(
        sent(&mut rt, "take-yes"),
        [format!("{:?}", Cmd::DropTake(path))]
    );
}
