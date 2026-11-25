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

## Commits and pull requests

Keep a change small and about one thing. Commit messages are plain lowercase sentences that describe behaviour, not files. Look at `git log` for the tone, for example:

```
the capsule and the display move anywhere on any display and resize from an edge or corner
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
