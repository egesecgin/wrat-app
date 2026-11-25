<p align="center">
  <img src="docs/icon.png" width="128" alt="wrat">
</p>

<h1 align="center">wrat</h1>

<p align="center">
  <b>Press a key. Talk. Your words are there.</b><br>
  Voice dictation that lives in your menu bar.<br>
  Free, open source, and it can run entirely on your own machine.
</p>

<p align="center">
  <img src="docs/shots/capsule-states.png" width="560" alt="the capsule in each state">
</p>

wrat turns your voice into text anywhere on your computer. Press your shortcut from whatever you are doing, say it, press again: the text is on your clipboard, or pasted straight into the app you were in.

While you talk, a small capsule floats above your work. It never takes focus, so the app you are dictating into stays the app you are typing in.

This is the native app. The same engine also runs in a terminal: [wrat](https://github.com/egesecgin/wrat). The two share one settings file and one history, so you can use either, or both.

## What it does

- **Global shortcuts.** Tap to start and stop, or hold to talk. Any key or combination, a pair of modifiers, or a single modifier key such as right ⌥.
- **Two shapes.** A capsule on the edge of the screen, or a display: a bigger card with the graph filling it. The display comes in when a take starts and leaves when it is done; the capsule does the same, or stays on screen between takes if you set it to.
- **Twelve views, nine palettes, or your own.** Wave, bars, aura, scope, waterfall, pixel, ridge, rings, lissa, swarm, plasma, warp. Build a palette from two to four colours of your own; it colours the graph, the capsule, the window's buttons and switches, the logo, and the menu-bar icon if you like.
- **On-device or cloud speech.** Whistle, Parakeet, MLX Whisper and whisper.cpp run locally; Groq, OpenAI, Mistral, Fireworks, ElevenLabs and Deepgram use your own API key. Models download in the app.
- **Permissions, set up properly.** A page shows what is allowed and what is not, and follows the answers live. "Allow" makes macOS ask and put wrat in the right list by itself; there is a tile to drag into a list by hand, and a reset. wrat opens on that page when something it needs is missing.
- **Post-processing.** Remove fillers instantly, or have a model rewrite the take: Groq, OpenAI, xAI Grok, Mistral or Fireworks in the cloud, or Ollama, MLX or any OpenAI-compatible server on your own machine. Pick a style, translate into another language, add your own instructions.
- **System audio.** Record what the computer is playing, on its own or together with the microphone.
- **History.** Every transcript, one click from the clipboard again.

<p align="center">
  <img src="docs/shots/display.png" width="380" alt="the display during a take">
</p>

<p align="center">
  <img src="docs/shots/window-home-dark.png" width="400" alt="the main window">
  <img src="docs/shots/window-look-dark.png" width="400" alt="the look page">
</p>

## Install

macOS, from source:

```sh
git clone https://github.com/egesecgin/wrat-app
cd wrat-app
./bundle.sh --install
```

That builds `Wrat.app` into `~/Applications`. It needs [Rust](https://rustup.rs); the right toolchain is fetched automatically. The first build takes a few minutes.

`./bundle.sh --dmg` makes `target/bundle/Wrat.dmg` instead: a disk image with the app and Applications to drag it onto.

The build signs the app ad hoc, so each new build has to be allowed again. To keep the permissions across builds, sign with your own code-signing identity: `WRAT_SIGN_ID="<name or hash>" ./bundle.sh`, or `WRAT_SIGN_ID=auto` for the first one in your keychain.

On first use macOS asks for the microphone. Pasting into other apps needs wrat enabled under System Settings > Privacy & Security > Accessibility; without it the text waits on the clipboard.

## Privacy

With an on-device engine nothing leaves your machine. There is no account, no telemetry and no server of ours. With a cloud engine, your audio or text goes only to the provider you chose, with your key.

## Under the hood

Rust, on [Rune](https://github.com/anomalyco/rune) for the windows and [wrat-core](https://github.com/egesecgin/wrat) for everything else: recording, the spectrum, engines, clean-up, hotkeys, history.

| file | what it does |
|---|---|
| `main.rs` | wiring: the app, the capsule and display, who hears the hotkeys |
| `session.rs` | the one thread that records: owns the microphone and the take |
| `viz.rs` | the views, drawn on the CPU into an image streamed to the GPU |
| `capsule.rs` | the two shapes |
| `tray.rs` | the menu-bar item |
| `studio/mod.rs` | the main window: its state, the sidebar, the page in front |
| `studio/controls.rs` | the controls every page is built from |
| `studio/home.rs`, `history_page.rs`, `look.rs`, `speech.rs`, `shortcuts.rs`, `cleanup.rs`, `permissions.rs` | one file per page |
| `studio/recorder.rs` | the shortcut recorder, and what runs between frames |
| `studio/login.rs` | open at login |
| `studio/tests.rs` | the window driven headlessly, at its real size |
| `icon.rs` | the app icon, drawn from geometry in any palette's colours |
| `studio/colors.rs` | the palettes and the custom palette editor |

The icon and logo come from the SVGs in `brand/`: `brand/make.sh` renders the README images into `docs/brand/` (the icon, the mark, the logo for light and dark backgrounds, the menu-bar template), and `bundle.sh` builds the app's `.icns` from `brand/icon.svg` with it.

`wrat-app --check 6` runs one whole take with no window and prints every step.

macOS is where the app has been run. Windows and Linux are written for but untested.

## License

MIT.
