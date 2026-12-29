<p align="center">
  <img src="assets/spyglass-256.png" alt="Spyglass Capture" width="110">
</p>

<h1 align="center">Spyglass Capture</h1>

<p align="center">
  <b>Press a key, drag, paste. Screenshots, video and audio for Windows, with an easy editor.</b><br>
  Part of <a href="https://github.com/Nautic-Administration-Tools">Nautic Administration Tools (NAT)</a>
</p>

> [!WARNING]
> **This is beta software, and free while it is in beta.** Things can break or change between releases, and it has hardly been used on real computers yet. Keep your current capture program until you trust this one. Make a short test before you record something important.

![Choosing an area of the screen](screenshots/capture.png)

## Manual

Read the [user guide](docs/user-guide.md). Spyglass has the same text as a page with a search: choose **Help** in the tray menu, the capture bar or the editor.

## What it does

- **Capture in one move.** Press Print Screen and drag an area or click a window. The picture is copied and saved, so you can paste it at once.
- **Edit without searching for buttons.** Arrows, boxes, text, numbered steps, highlights, crop and effects, with ready-made styles. Your whole history is in a bar at the bottom.
- **Hide private details for real.** Hide covers them with a solid block that nobody can remove from the picture you share.
- **Record video.** An area, a window or a whole screen, with the sound of the computer. The graphics card does the work when it can.
- **Record audio from several sources at once.** For example your microphone and Teams, in one file or in one file for each source.
- **Turn speech into text, on your own computer.** Transcripts in Dutch, German, French, Spanish, English and Italian, and recordings that get a name from what was said. It tells speakers apart, and knows a voice again after you gave it a name.
- **Edit sound.** See the waves, cut pieces out, and save the rest as a new recording.
- **Read pictures and PDF files.** Text with headings, tables and page numbers as Markdown, JSON or XML, also with a right click in Explorer, or by itself for the folders you choose.
- **Find it again.** Search the history by title, program, date, text, tag or category. Delete several captures at once, or all that are older than you choose. Delete the audio of a recording and keep its transcript.
- **Work with an AI assistant.** Claude, Codex and others can use Spyglass, when you allow it.
- **Share where you want.** A folder, or a server of your own. ShareX `.sxcu` files work, and plugins can add more.
- **Small.** One little program waits in the tray. The editor and the recorder run only when you use them.

| | |
|---|---|
| ![Editor with the history at the bottom](screenshots/editor.png) | ![History](screenshots/history.png) |
| ![Home window](screenshots/home.png) | ![Recording audio](screenshots/audio.png) |

The pictures show made-up content.

## Install

You need Windows 10 or 11, 64-bit.

1. Download `Spyglass-Capture-Setup.exe` from [Releases](https://github.com/Nautic-Administration-Tools/spyglass-capture/releases).
2. Run it. It installs for your account only and needs no administrator rights. It asks whether Spyglass should start when Windows starts.
3. Press **Print Screen**, or start **Spyglass Capture** from the Start menu, in the folder **Nautic Administration Tools**.

The programs are not signed yet, so Windows SmartScreen can warn about an unknown publisher. Compare the file with `SHA256SUMS.txt` of the release before you choose **More info → Run anyway**. On a computer of your work that choice can be missing. Then only your IT department can allow the file.

```powershell
Get-FileHash .\Spyglass-Capture-Setup.exe
```

**Portable copy:** extract `Spyglass-Capture-Portable.zip` into a folder that you can write to and start `spyglass.exe`. Settings and history stay in that folder.

**Where your data is:** captures are in `Pictures\Spyglass`. The installed program keeps settings and history in `%LOCALAPPDATA%\Spyglass Capture`. An update and an uninstall leave both alone. An uninstall does remove downloaded models.

The [user guide](docs/user-guide.md) explains the keys, the editor and recording.

## What to expect from the beta

Automated tests cover the parts, with generated pictures and sound. Not tried yet:

- recording real microphones, loudspeakers and Teams calls, and changing a headset during a recording
- several monitors, and graphics cards from Intel and NVIDIA
- a proxy that asks for a Windows login
- reading with an online service (ChatGPT or the Claude API)

Not available yet: scrolling capture, GIF, trimming of videos, and presets. The order is in the [roadmap](docs/roadmap.md).

There has been no independent security audit. Please [report a problem](https://github.com/Nautic-Administration-Tools/spyglass-capture/issues). Report a security problem [in private](SECURITY.md).

## Recording people

Teams and other programs do not tell the others that Spyglass records. Tell them, and ask whether they agree. In many places the law requires it.

## Privacy

Spyglass sends no usage data and does not look for updates. Nothing leaves your computer until you choose Share, turn on an online service or connect an AI assistant. Transcripts, text and descriptions are made on your computer. The models for that are downloaded only after you agree.

## Code signing policy

The releases are not signed yet. We are preparing an application to SignPath Foundation for that. The [code signing policy](docs/code-signing.md) says what will be signed, who approves it and how the program treats your data.

## Other platforms

Spyglass is written in Rust. Everything that uses Windows itself is in one part, so Linux and macOS can follow. They do not work yet. See [what is left](docs/porting.md).

## Support

Spyglass is free while it is in beta. A tip on [Ko-fi](https://ko-fi.com/mimocode) pays for time and costs. You get nothing extra for it.

## Contributing and license

Ideas, bug reports and code are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) and [development](docs/development.md).

Spyglass Capture is free software under the [GNU General Public License, version 3](LICENSE). It comes without any warranty. The licenses of the libraries are in `library-licences.txt`, beside the program.

The idea comes from [ShareX](https://github.com/ShareX/ShareX), and the editor is arranged like that of Snagit. This project contains no code of either. ShareX, Snagit, Teams, Windows and other names belong to their owners. This project has no connection with them.
