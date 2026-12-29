<p align="center">
  <img src="assets/spyglass-256.png" alt="Spyglass Capture" width="110">
</p>

<h1 align="center">Spyglass Capture</h1>

<p align="center">
  <b>Press a key, drag, paste. Screenshots, video and audio for Windows, with an easy editor.</b><br>
  Part of <a href="https://github.com/Nautic-Administration-Tools">Nautic Administration Tools (NAT)</a>
</p>

> [!WARNING]
> **This is beta software.** Things can break or change between releases, and it has hardly been used on real computers yet. Keep your current capture program until you trust this one. Make a short test before you record something important.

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

## Get Spyglass

You need Windows 10 or 11, 64-bit.

### Microsoft Store

Get Spyglass from the [Microsoft Store](https://apps.microsoft.com/detail/9PJJ0XS1B1SF). The ready-made app comes only from there. It is free while it is in beta. After the beta it will cost money, which pays for the work. The price is not decided yet. The Store keeps the app up to date by itself.

### Build it yourself

This page on GitHub holds the source code only, without ready-made programs. You may use, change, build and share Spyglass under its [license](#contributing-and-license).

You need Git, [Rust](https://rustup.rs) 1.99 or later with the MSVC build tools, [PowerShell 7](https://learn.microsoft.com/powershell/scripting/install/installing-powershell-on-windows) and [Python 3](https://www.python.org).

```powershell
git clone https://github.com/Nautic-Administration-Tools/spyglass-capture.git
cd spyglass-capture
cargo fetch --locked
pwsh scripts/package.ps1
```

Then start `dist\Spyglass-Capture-<version>-Windows\spyglass.exe` and press **Print Screen**. The script also makes an installer, in `dist\release`. It gets Inno Setup from the internet the first time. More is in [development](docs/development.md).

### Where your data is

Captures are in `Pictures\Spyglass`. Settings and history depend on how you got Spyglass:

- **Microsoft Store:** in the data folder of the app. An uninstall deletes them, but not your captures.
- **The folder you built:** beside the program, in `spyglass-data`.
- **The installer you built:** in `%LOCALAPPDATA%\Spyglass Capture`. An update and an uninstall leave them alone. An uninstall does remove the speech and vision models.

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

## Signing

Microsoft signs the app from the Microsoft Store. A program that you build yourself is not signed. The page on [signing and privacy](docs/code-signing.md) says more, also about how Spyglass treats your data.

## Other platforms

Spyglass is written in Rust. Everything that uses Windows itself is in one part, so Linux and macOS can follow. They do not work yet. See [what is left](docs/porting.md).

## Support

The app from the Microsoft Store is free while it is in beta, and will cost money afterwards. A tip on [Ko-fi](https://ko-fi.com/mimocode) pays for time and costs. You get nothing extra for it.

## Contributing and license

Ideas, bug reports and code are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) and [development](docs/development.md).

Spyglass Capture is free software under the [GNU General Public License, version 3](LICENSE). It comes without any warranty. The licenses of the libraries are in `library-licences.txt`, beside the program.

The idea comes from [ShareX](https://github.com/ShareX/ShareX), and the editor is arranged like that of Snagit. This project contains no code of either. ShareX, Snagit, Teams, Windows and other names belong to their owners. This project has no connection with them.
