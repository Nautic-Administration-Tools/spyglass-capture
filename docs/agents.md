# AI assistants

Spyglass Capture can work with AI assistants through the Model Context Protocol (MCP). The assistant starts `spyglass-ai mcp` and talks to it over standard input and output. Nothing listens on the network.

It is off until you turn on **Let AI assistants use Spyglass** in Settings > Text and AI > Assistants.

## Connect an assistant

`spyglass-ai.exe` is beside `spyglass.exe`. Use its whole path in the examples below.

| Assistant | How |
|---|---|
| Claude Code | `spyglass-ai mcp-setup claude-code`, or `claude mcp add --scope user spyglass -- "C:\path\spyglass-ai.exe" mcp` |
| Claude desktop app | `spyglass-ai mcp-setup claude-desktop`, then close the app fully and start it again |
| Codex | `spyglass-ai mcp-setup codex`, or `codex mcp add spyglass -- "C:\path\spyglass-ai.exe" mcp` |
| Others | `spyglass-ai mcp-setup print` gives the JSON to paste |

For the Claude desktop app, Spyglass adds one entry to `claude_desktop_config.json`, keeps a backup beside it, and changes nothing when the file is not valid JSON. The entries can come out in another order.

For VS Code, add this to `.vscode/mcp.json`, or use the command **MCP: Add Server**:

```json
{ "servers": { "spyglass": { "type": "stdio", "command": "C:\\path\\spyglass-ai.exe", "args": ["mcp"] } } }
```

When you move Spyglass to another folder, add it again.

**The version from the Microsoft Store:** other programs cannot start `spyglass-ai.exe` in the folder of the app. Use the short name `spyglass-ai.exe`, which Windows adds for you, or the path that **Copy the configuration** gives. Spyglass from the Store cannot change the settings of the Claude desktop app itself, so paste the configuration there.

## What each switch allows

The switches are read again for every call, so turning one off works at once.

| Switch | The assistant may |
|---|---|
| Let AI assistants use Spyglass | Nothing without it. With only this, it may list and run allowed commands. |
| Look at captures and text | Search the history, see pictures, text and transcripts, open a capture in the editor, see settings and folder rules |
| Read and transcribe files | Add, follow and cancel jobs, retry the ones that an assistant asked for, and save what it read itself |
| Capture and record | Take screenshots, start and stop video and audio recordings, run the capture commands |
| Change and delete | Tags, corrections, names, pins, moving to the recycle bin, settings, folder rules, the clipboard |

Never, whatever the switches say: deletion links of shares, stored secrets, the settings for assistants and for online services, programs to run, destinations, the capture folder, watched folders, the sources of sound and the webcam, keys, sharing and uploading, and quitting Spyglass.

Files outside the history can be read only when they are in a watched folder or in **Folders for assistants**. Links and `..` are followed before the check. Network folders and network drives work only when you listed them.

Captures in the history go through the same check. Two cases need the folder in **Folders for assistants**: a capture folder on the network, and a capture folder that is a link to another place, for example a Pictures folder that was moved with a junction. For a link, list the folder where it ends.

Good to know:

- A search has the kinds `image`, `video`, `animation`, `audio`, `document` and `transcript`. `transcript` means that the audio file was deleted and only the transcript is left. `audio` gives both. The assistant can read such a transcript, but not transcribe, rename or delete it.
- Without **Look at captures and text**, an answer to a change or a job holds no file names, titles or earlier tags.
- Every recording shows the normal recording bar. After a screenshot, a panel says that an assistant made it.
- A video starts with the choices of last time, without the window that asks first.
- Audio can be recorded only after you have recorded audio once yourself and chosen the sources.
- What an assistant reads in a picture is saved under its name. It never replaces what you corrected or approved.
- Jobs of an assistant always use the models on this computer.

Two ready-made requests are offered: **Read and describe the captures that wait** and **Summarise recent recordings**.

## The limits

- **What an assistant reads can go to the online service it uses.** Spyglass cannot control what happens there.
- The switches are no wall against a program that already runs with your rights. Such a program can read your files without asking Spyglass.
- Pictures and documents can hold text that tries to mislead an assistant. Spyglass marks such text as data, but the assistant decides what it does with it. Leave **Change and delete** off when you let it read files from others.
- A download of a model is never agreed to by an assistant. The job waits until you agree in Spyglass.
