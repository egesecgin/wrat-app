# Changelog

Each release's section here is its release notes, and what the About page
shows when it is offered as an update. `scripts/release.sh <version>` turns
"Unreleased" into that version's heading.

## Unreleased

### New

- The words of a take show on the display and the capsule while you talk. They are made out by Whistle on this Mac. Off under `live_words`.
- "New line", "new paragraph" and "scratch that" do what they say. A take that ends in "press enter" presses Return once it is pasted.
- A shortcut that adds a take to a notes file, and one that pastes the last take again.
- Meetings: a shortcut records the microphone and system audio, and writes a Markdown file with who said what when it is finished. A small overlay has the clock and two level bars. Right-click it to pause, finish or hide it.
- Quitting in the middle of a meeting keeps the audio. It can be written up at the next launch.

### Changed

- The display's graph runs to the edges of the card. The clock, the style and small icons for hands-free, marked to be cleaned and where the take goes sit in one line at the top.
- When a take is done the display shows the end of the text, where it went and how many words it was.
- A take that fails says what happened and what to do about it in two lines.
- The capsule has the same icons and the same finished state.
- The display draws at 30 frames a second.

### Fixed

- The ridge view no longer has stepped sides or a line along its bottom.
- Two graphs side by side no longer meet in a hard line.

## 0.4.0 - 2026-12-09

### New

- Baked-in Cactus Whistle (16.9 MB, Apache 2.0) bundled in release builds for instant offline dictation out of the box.
- 1-click Prompt Presets (`Email`, `Casual`, `Bullet notes`, `Dev & code`, `AI prompt`, `Concise`, `Light grammar`) on Post-processing.
- 1-click Smart App Presets (17 macOS apps), Starter Voice Snippets, and curated fast 4-bit MLX cleanup models.
- 1-click Rewrite Style switcher on Home and in the menu bar.
- Live local dictation stats (total words, takes, estimated WPM and time saved) and instant Raw/Cleaned toggle (`u`) on Home and History.
- Terminal-style keyboard shortcuts in the main window (`v`, `t`, `d`, `c`, `u`, `⌘1`–`⌘8`, `j`/`k` + `Enter`).
- Quick visualizer and palette chips in onboarding Step 4.

### Changed

- Floating overlay auto-locks after onboarding to prevent accidental drags/resizes (unlock anytime from Look or right-click).
- Removed click-to-transcribe on the floating overlay (shortcut-only dictation).
- Lowered main window minimum size to `600×460` with persisted window dimensions across restarts.

### Fixed

- Floating pill and display card resizing now works reliably in all states, including idle and the 3-dot corner grip.
- Microphone permission now updates live on onboarding Step 1 right after granting access.

## 0.3.1 - 2026-12-04

### Changed

- First-run setup now offers a clean Local (MLX) vs. Cloud choice, defaulting to MLX Whisper on Apple Silicon instead of whisper.cpp.
- First-run setup pre-fills `Control+X` as the default dictation shortcut (still customizable in one click).

## 0.3.0 - 2026-11-25

### New

- First-run setup in the window: permissions, a recommended speech model, a
  shortcut, and a try-out.
- Speech page model library: size, languages and speed for each model,
  one-click download with progress and cancel, and disk use. Cloud engines
  take a key, with a link to get one.
- Clean takes always, only when you press a key during the take, or never,
  set at the top of the rewrite card.
- Shortcuts during a take: stop, discard, clean, next view, next colours, open
  Wrat and search history. Each is active only while a take records.
- A shortcut sheet listing every shortcut, from its own shortcut, the menu-bar
  menu, Show all on the Shortcuts page, or `?` in the window.
- Move the capsule or the display anywhere and resize it from an edge or
  corner. Where you put it is remembered for each arrangement of displays;
  presets put it back in one click.
- Hands-free lock: while holding the shortcut, let go and tap it again to keep
  recording; the next press stops.
- Edit selection: select text, say how to change it, and the edit is pasted
  over it.
- Keep my clipboard: after an auto-paste, what was on the clipboard comes
  back, and clipboard managers skip the pasted text.
- Where a take goes (on this Mac, or which service hears the audio and
  rewrites the text) shows on the Dictate page and on the display.
- History search as you type, with highlights, date and source filters, Cmd+F
  and a global shortcut.
- Dictionary, replacements and styles per app on the Post-processing page,
  with import and export.
- Transcribe a file: drop it anywhere, pick it, or open it with Wrat; with
  progress, a queue and cancel.
- More rewrite providers (OpenRouter, Gemini, NVIDIA, xAI Grok), grouped by
  cost with live model lists, and translation.
- Nine palettes and a custom one from two to four colours; the palette paints
  the graph, capsule, display and controls.
- Updates: a check at launch and once a day; a newer version signed by the
  same developer is downloaded, its checksum and signature verified, and
  installed between takes while the window is closed. Both can be switched off.
- About page at the bottom of the sidebar: version, updates, links to the
  source and licence, and the licences of the open-source libraries inside.
- "Check for updates…" in the menu-bar menu.
- Open at login, start and stop sounds, and hide from screen sharing.

### Changed

- A new icon and logo.
- Mic and system audio share one graph unless side by side is switched on.
- A permissions page that asks properly and opens when something is missing.
- With Reduce Motion on, the preview is a still picture and no finishing
  effect plays.
- Every control has a name VoiceOver can read, and switches say whether they
  are on.
- whisper.cpp keeps its model loaded between takes, so takes start faster.

### Fixed

- Shortcuts keep working after the window is closed.
- Nothing is cut off at the smallest window size.
- Leaving the setup's model step uses the model you just picked.
- The display's status line stays inside it with every label showing.

## 0.2.0

- First version published.
