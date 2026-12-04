<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/wrat-logo-dark.png">
    <img src="docs/brand/wrat-logo-light.png" width="260" alt="wrat">
  </picture>
</p>

<p align="center">
  <b>Your own speech models, on your own Mac, looking good doing it.</b><br>
  Press a key, talk, and the words land in whatever app you were typing in. Free and open source.
</p>

<p align="center">
  <img src="docs/shots/hero-views.gif" alt="Wrat displays reacting live to a voice in warp (synthwave) and rings (spectrum) side by side">
</p>

<p align="center">
  <img src="docs/shots/hero.png" alt="The Wrat window, a capsule recording a take, and displays in different palettes">
</p>

Wrat is voice dictation for macOS that lives in your menu bar. Pick a speech model, download it with one click, and dictate into anything: mail, chat, your editor, the terminal. It runs on your machine, so it keeps working on a plane and nobody else hears what you said.

It is an open-source alternative to Wispr Flow and superwhisper. It is also the one with twelve ways to draw your voice and nine colour schemes for drawing it, because if a thing sits on your screen all day it may as well be nice to look at.

## Install

**Homebrew:**

```sh
brew install --cask egesecgin/wrat/wrat-app
```

Update later with `brew upgrade --cask wrat-app`.

**One-line installer** (downloads the latest release, verifies its SHA-256 checksum, and installs into `/Applications`; run again to update):

```sh
curl -fsSL https://raw.githubusercontent.com/egesecgin/wrat-app/main/install.sh | sh
```

**Download.** Get `Wrat.dmg` from the [latest release](https://github.com/egesecgin/wrat-app/releases/latest), open it and drag Wrat to Applications. On first launch, macOS may ask you to allow it under **System Settings → Privacy & Security → Open Anyway** (or run `xattr -dr com.apple.quarantine /Applications/Wrat.app`).

**From source.** You need [Rust](https://rustup.rs); the right toolchain is fetched for you.

```sh
git clone https://github.com/egesecgin/wrat-app
cd wrat-app
./bundle.sh --install    # builds Wrat.app into ~/Applications
./bundle.sh --dmg        # or makes target/bundle/Wrat.dmg
```

A source build is signed ad hoc, so macOS asks for permissions again after each rebuild. Sign with your own identity to keep them: `WRAT_SIGN_ID="<name or hash>" ./bundle.sh`, or `WRAT_SIGN_ID=auto` for the first one in your keychain.

**Requirements.** macOS 12 Monterey or later. One universal app runs on Apple silicon and Intel. Parakeet and MLX Whisper need Apple silicon; recording system audio needs macOS 14.2 or later.

## The first minute

The first time Wrat opens, it walks you through four short steps, each one skippable:

1. **Permissions.** The microphone, so it can hear you, and Accessibility, so it can paste where you were typing.
2. **A speech model.** It recommends one for your Mac. One click downloads it, with progress and a cancel button.
3. **A shortcut.** Press the keys you want. Hold to talk is a switch.
4. **Try it.** Press Record, say something, and read it back.

<p align="center">
  <img src="docs/shots/setup.png" alt="The four setup steps: permissions, a speech model, a shortcut, a try">
</p>

## What it does

<p align="center">
  <img src="docs/shots/capsule.gif" width="420" alt="Three capsules drawing a voice as it talks">
</p>

**Dictate anywhere.**
- Tap the shortcut to start and again to stop, or hold it to talk and let go.
- Hands-free: while holding, let go and tap again, and it keeps recording until the next press.
- The text is pasted into the app you were in, or left on the clipboard. "Keep my clipboard" puts back what you had copied before.
- Record the microphone, what the Mac is playing, or both at once.
- A small capsule floats above your work while you talk. It never takes focus, so the app you are dictating into stays the one you are typing in.

**Your own models.**
- whisper.cpp is built in. The Speech page lists its models with size, languages and speed; one click downloads one, checked against a pinned checksum, and another deletes it.
- Parakeet MLX and MLX Whisper for Apple silicon, and Whistle, a 17 MB model for when instant matters more than perfect.
- Or a cloud engine with your own key: Groq, OpenAI, Mistral, Fireworks, ElevenLabs or Deepgram.

<p align="center">
  <img src="docs/shots/speech.png" width="560" alt="The Speech page: whisper.cpp models, one downloading">
</p>

**Clean mode.** A language model can rewrite each take: fillers out, punctuation in, the "at two, actually no, at three" sorted out.
- Clean every take, only the ones you mark with a key while recording, or none.
- Styles (clean, casual, formal, email, notes, code), translation into another language, and your own instructions.
- A style per app: email in Mail, casual in Slack, code in your editor.
- Runs on your Mac with Ollama, MLX or any OpenAI-compatible server, or hosted. Groq, Gemini, OpenRouter, NVIDIA and Mistral have free tiers (OpenRouter has a "Free models only" switch); OpenAI, xAI Grok and Fireworks are paid.

**Your words.** A personal dictionary for the names and terms the model keeps getting wrong, and replacements: say "my email", get the address. Both import and export as plain text.

<p align="center">
  <img src="docs/shots/post-processing.png" alt="The Post-processing page: where the rewrite runs, styles, instructions, style per app, dictionary and replacements">
</p>

**Edit selection.** Select some text, press the edit shortcut, say how to change it ("make this friendlier", "turn it into a list"), and the edit is pasted over it. It uses the rewrite model.

**Files.** Drop an audio or video file on the window or the capsule, pick one, or open it with Wrat. There is a queue, progress and cancel. Some formats need `ffmpeg` installed.

**History.** Every take, searchable as you type with the matches highlighted. Longer words forgive a typo, so "tusday" finds Tuesday. Filter by date or by spoken versus files, press Cmd+F in the window, or give search its own global shortcut.

<p align="center">
  <img src="docs/shots/history.png" alt="History search in dark and light, finding a take despite a typo">
</p>

**Looks.** Twelve graph styles (wave, bars, aura, scope, waterfall, pixel, ridge, rings, lissa, swarm, plasma, warp), nine palettes, and a custom one built from two to four colours of your own. The palette paints the graph, the capsule, the window's controls and the logo. Drag the capsule anywhere on any display and resize it from an edge; it remembers where it lives for each arrangement of displays. Or switch to the display, a bigger card the graph fills.

<p align="center">
  <img src="docs/shots/palettes.png" alt="The display and the capsule in every palette and many graph styles">
</p>

The capsule also tells you what is going on: the style a take will be written in, whether it is marked to be cleaned, whether hands-free is locked, and where the audio and the text are going.

<p align="center">
  <img src="docs/shots/capsule-states.png" alt="The capsule recording, styled, marked, locked, transcribing, cleaning up and pasted; displays showing where a take goes">
</p>

**Shortcuts.** Rebind everything: dictate, system audio, mic and system together, edit selection, search history, the shortcut sheet. Keys that only work during a take stop it, discard it, clean it, change the view or the colours, open Wrat or search history, and are let go the moment the take ends. Forgot them? The shortcut sheet lists every one, from its own shortcut, the menu-bar menu, or `?` in the window.

<p align="center">
  <img src="docs/shots/shortcut-sheet.png" alt="The shortcut sheet in dark and light">
</p>

**And the rest.** Open at login, start and stop sounds, hiding from screen sharing, a permissions page that shows what is allowed and follows changes live, and full VoiceOver labels. Updates are checked at launch and once a day; a new version signed by the same developer is downloaded, its checksum and signature verified, and installed between takes while the window is closed. Both can be switched off.

<p align="center">
  <img src="docs/shots/tour.png" alt="Every page of the window: Dictate, History, Look, Speech, Post-processing, Shortcuts, Permissions, About">
</p>

## Privacy

- With an on-device speech engine, your audio never leaves the Mac.
- With a cloud speech engine, the audio goes to that provider, and so does your dictionary as a hint, for providers that take one.
- With a hosted rewrite, the transcript goes to that provider, along with the style, your instructions and your dictionary, and for edit selection the selected text.
- Model lists are fetched from the provider you chose. Models download from huggingface.co when you click Download.
- The update check reads a small file from GitHub at launch and once a day. You can switch it off.
- No telemetry, no account, no server of ours. API keys live in your settings file, readable only by you.
- The Dictate page and the display show where each take goes, so you never have to guess.

## The terminal sibling

The same engine also runs in a terminal: [wrat](https://github.com/egesecgin/wrat). The two share one settings file and one history, so use either, or both.

## Development

Rust, with [Rune](https://github.com/anomalyco/rune) for the windows and [wrat-core](https://github.com/egesecgin/wrat) for everything else: recording, the spectrum, engines, rewriting, hotkeys, history.

```sh
cargo build
HOME=$(mktemp -d) WRAT_TEST_HOME=1 cargo test -- --test-threads=1   # the UI tests refuse a real home
target/debug/wrat-app --check 6   # one whole take, no window, every step printed
```

Any page or overlay can be drawn headlessly from made-up content: `WRAT_PREVIEW=studio:look:dark target/debug/wrat-app --snap look.png --scale 2` (the forms are listed above `preview` in `src/main.rs`). `scripts/shots.sh` renders every page, the capsule and the display in every view and palette, and composes the pictures in this README with `scripts/shots.py`.

| file | what it does |
|---|---|
| `main.rs` | wiring: the app, the capsule and display, who hears the hotkeys; previews |
| `session.rs` | the one thread that records: owns the microphone and the take |
| `viz.rs` | the twelve views, drawn on the CPU into an image streamed to the GPU |
| `capsule.rs` | the capsule and the display |
| `place.rs` | where they sit: presets, dragging, resizing, per arrangement of displays |
| `sheet.rs` | the shortcut sheet |
| `tray.rs` | the menu-bar item |
| `update.rs` | checking for, downloading and installing new versions |
| `icon.rs` | the app icon, drawn from geometry in any palette's colours |
| `studio/mod.rs` | the main window: its state, the sidebar, the page in front |
| `studio/controls.rs` | the controls every page is built from |
| `studio/home.rs`, `history_page.rs`, `look.rs`, `speech.rs`, `shortcuts.rs`, `cleanup.rs`, `permissions.rs`, `about.rs` | one file per page |
| `studio/setup.rs` | the first-run setup |
| `studio/models.rs` | the model library, shared by the Speech page and the setup |
| `studio/words.rs`, `apps.rs` | the dictionary and replacements; style per app |
| `studio/colors.rs` | the palettes and the custom palette editor |
| `studio/recorder.rs` | the shortcut recorder, and what runs between frames |
| `studio/login.rs` | open at login |
| `studio/tests.rs` | the window driven headlessly, at its real size |

The icon and logo come from the SVGs in `brand/`: `brand/make.sh` renders them into `docs/brand/`, and `bundle.sh` builds the app's `.icns`. Releasing, signing and notarizing are in [RELEASING.md](RELEASING.md).

## Licence

MIT; see [LICENSE](LICENSE). The licences of the open-source libraries inside are listed on the About page, from `THIRD-PARTY-LICENSES.txt` in the app bundle (made by `scripts/third-party-licenses.py`).
