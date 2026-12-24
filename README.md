<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/wrat-logo-dark.png">
    <img src="docs/brand/wrat-logo-light.png" width="220" alt="wrat">
  </picture>
</p>

<p align="center">
  Press a key and talk. The words land in whatever app you were typing in.<br>
  The speech model runs on your own Mac. Free, open source, no account.
</p>

<p align="center">
  <img src="docs/shots/hero.webp" width="720" alt="A take: a graph of the voice, the words under it as they are said, then: pasted into Notes">
</p>

## Install

With [Homebrew](https://brew.sh):

```sh
brew install --cask egesecgin/wrat/wrat-app
```

or without it:

```sh
curl -fsSL https://raw.githubusercontent.com/egesecgin/wrat-app/main/install.sh | sh
```

Or download [`Wrat.dmg`](https://github.com/egesecgin/wrat-app/releases/latest). It is not notarized by Apple, so macOS refuses the first time you open it. Then go to **System Settings > Privacy & Security** and press **Open Anyway**.

It needs macOS 12, or 14.2 to record what the Mac is playing. For Windows, Linux and the terminal there is [wrat](https://github.com/egesecgin/wrat). On a Mac the two share settings and history.

Wrat tells you when there is a new version. It cannot install it yet, because the builds have no developer signature. `brew upgrade --cask wrat-app` does, or the `curl` line again. macOS may then ask for the permissions once more.

## The first minute

<p align="center">
  <img src="docs/shots/setup.png" width="600" alt="Setup: three speech models to pick from, with their size and languages">
</p>

Setup is six short steps, and you can skip it. On Apple silicon a small model comes with the app, so you can talk while the big one is still downloading.

After that Wrat sits in the menu bar. Tap the shortcut to start and to stop, or hold it while you talk.

Words show while you say them, on a small capsule or on the big display above. What gets pasted is written afterwards, from the whole recording, by the model you picked.

## Clean-up

<p align="center">
  <img src="docs/shots/post-processing.png" width="560" alt="Six styles, your own instructions, and a sample before and after">
</p>

A language model can take out the ums and settle "at two, actually no, at three". Pick a style, add instructions, or have it translate. Each app can have its own: email in Mail, casual in Messages, code in the terminal.

It runs on your Mac through Ollama, MLX or any OpenAI-compatible server, or online with your own key. For every take, only when you press a key, or never.

You can list names it should spell right, and phrases that stand for something longer: say "my email", get the address. Or select text in any app, press the edit shortcut and say what to change.

## Meetings

<p align="center">
  <img src="docs/shots/meeting.png" width="560" alt="A meeting being recorded: your level and theirs and the transcript so far">
</p>

No bot joins the call. Wrat records your microphone and the Mac's sound separately, which is how it tells you from everyone else. Everyone else is "Others". When you finish, you get a Markdown file with who said what and when.

A model on your Mac can write the summary. An online one is asked only when you press the button, or choose Always. If you quit halfway, the audio is kept and can be written up later.

Tell people you are recording. In many places you have to.

## Notes and spoken commands

Another shortcut adds what you say to a Markdown file, or to a new one each day, and pastes nothing.

Say "new line", "new paragraph" or "scratch that" with a pause around it and it happens. "Send it" at the end presses Return after the paste, if you switch that on.

## Files and subtitles

<p align="center">
  <img src="docs/shots/file.png" width="560" alt="A transcribed film, about to be saved as SRT subtitles">
</p>

Drop an audio or video file on the window or the capsule. Save the result as text, Markdown, SRT or VTT. Some formats need `ffmpeg`.

## History

<p align="center">
  <img src="docs/shots/history.png" width="560" alt="History: a misspelt search finds three takes about the plumber">
</p>

Search everything you have said, typos included. With a language model set up, any take can be rewritten in another style, or as you describe it, and put back.

## Twelve views, nine palettes

<p align="center">
  <img src="docs/shots/views.png" alt="The twelve views, each in its own colours">
</p>

Or two to four colours of your own. Drag the capsule or the display where you want it and resize it. Your transcripts will be exactly as good as before.

## Models

whisper.cpp is built in, with models from 32 MB to large-v3 and up to 99 languages. Apple silicon can also run Whistle (18 MB, 7 languages), Parakeet v3 (25 languages) and MLX Whisper. Or use Groq, OpenAI, Mistral, Fireworks, ElevenLabs or Deepgram with your own key.

## Privacy

With a speech model and clean-up on your Mac, your voice and your words stay there. What can leave it:

- To an online speech service, if you pick one: the audio, and your list of names where it takes one.
- To an online language model, if you pick one: the transcript, your instructions, your list of names, and any text you select to edit. Meetings go to it only when you ask, or choose Always.
- To the provider you picked: a request for its list of models.
- To huggingface.co, PyPI or Homebrew: a download you asked for.
- To GitHub, at launch and once a day: a check for a new version. You can switch it off.

There is no telemetry and no server of ours.

## Working on it

[CONTRIBUTING.md](CONTRIBUTING.md) says how to build it, and what is in which file. MIT licensed, see [LICENSE](LICENSE).
