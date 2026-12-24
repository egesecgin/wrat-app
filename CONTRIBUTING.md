# Contributing to wrat-app

Thanks for looking. This repository is the native Mac app: a menu-bar item with a floating capsule and a settings window. The recording, transcription and pasting live in [wrat](https://github.com/egesecgin/wrat), which this app depends on by git.

By taking part you agree to the [code of conduct](CODE_OF_CONDUCT.md).

## Build

You need macOS and the Rust toolchain pinned in `rust-toolchain.toml`; rustup installs it on first use.

```sh
cargo run
./bundle.sh            # builds target/bundle/Wrat.app
./bundle.sh --install  # also copies it to ~/Applications
```

The app uses `wrat-core` from the `main` branch of the wrat repository. To try a change to the core together with the app, point `Cargo.toml` at your local checkout while you work, and put it back before you commit.

## Test and lint

The UI tests write settings, so they refuse to run outside a scratch home. Set `WRAT_TEST_HOME=1` and a throwaway `HOME`:

```sh
HOME=$(mktemp -d) WRAT_TEST_HOME=1 cargo test -- --test-threads=1
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

CI runs these on every pull request and fails on unformatted code or any clippy warning.

To look at a page or the overlay without opening it, have it drawn from made-up content:

```sh
HOME=$(mktemp -d) WRAT_PREVIEW=studio:look:dark target/debug/wrat-app --snap look.png --scale 2 --at 1.2
```

The forms are listed above `preview` in `src/main.rs`. `scripts/shots.sh` draws the pictures in the README the same way.

## What is in which file

Everything is in `src/`. Each file starts with a few lines that say more.

| file | what it does |
|---|---|
| `main.rs` | starts the app, connects the windows, the hotkeys and the session; previews |
| `session.rs` | the one thread that records: the microphone, the take in flight |
| `session/meetings.rs` | the meeting being recorded and those being written up |
| `capsule.rs`, `spoken.rs` | the capsule and the display, and the words on them |
| `viz.rs` | the twelve views |
| `place.rs` | where the capsule and the display sit, dragging and resizing |
| `sheet.rs`, `tray.rs` | the shortcut sheet, the menu-bar item |
| `update.rs` | looking for, downloading and installing a new version |
| `icon.rs` | the app icon in any palette |
| `script.rs` | a run that presses its own shortcuts, for tests |
| `studio/mod.rs` | the main window: its state, the sidebar, the page in front |
| `studio/controls.rs`, `icons.rs` | what every page is built from |
| `studio/setup.rs`, `meter.rs` | the first-run setup and its microphone check |
| `studio/home.rs`, `rewrite.rs` | the Dictate page, and "Rewrite as" there and in the history |
| `studio/history_page.rs`, `meetings_page.rs`, `notes_page.rs`, `look.rs`, `speech.rs`, `shortcuts.rs`, `cleanup.rs`, `permissions.rs`, `about.rs` | one page each; `cleanup.rs` is Post-processing |
| `studio/models.rs` | the model library, for the Speech page and the setup |
| `studio/words.rs`, `apps.rs`, `colors.rs` | the word lists, the style for each app, the palettes |
| `studio/recorder.rs`, `login.rs` | recording a shortcut, opening at login |
| `studio/demo.rs`, `tests.rs` | made-up content for previews, and the window driven without a screen |

The icon and the logo are SVGs in `brand/`; `brand/make.sh` draws them into `docs/`. Releases are in [RELEASING.md](RELEASING.md).

## Commits and pull requests

Keep a change small and about one thing. Commit subjects are short and imperative and say what changes for whoever uses the app. Look at `git log` for the tone, for example:

```
Add a page for the notes file
```

Add a line under Unreleased in `CHANGELOG.md` when people will notice the change. Open the pull request against `main`. For anything visible, add screenshots, light and dark if both change.

If the change needs something new in `wrat-core`, open that pull request in the wrat repository first and link the two.

## Good issues

A good bug report lets someone else see the same thing. Please give:

- the macOS version, your chip, the Wrat version, the engine and model, and how you installed it
- the steps, what you expected and what happened
- a screenshot if it is about how something looks

Do not paste API keys or private transcripts. For security problems, follow [SECURITY.md](SECURITY.md) instead of opening an issue.

A good feature request says what you are trying to do and what you do today instead.
