# Architecture

A Cargo workspace of small crates. Dependencies point downwards only.

```text
spyglass-resident       tray, hotkeys, overlay, next-step panel; always running, tiny
spyglass-app            the studio: home, editor, settings, history; starts on demand
  spyglass-editor       the annotation editor, hosted by the studio
  spyglass-ui-model     commands, selection, capture flow, theme colours; no toolkit
  spyglass-share        destinations, plugin.toml, packages, .sxcu import
  spyglass-render       draws annotations and built-in effects, encodes files
  spyglass-platform     traits for the operating system, with one folder per system
    spyglass-core       images, documents, registry, jobs, settings, naming, history
  spyglass-plugin-client  starts the worker and offers its effects to the registry
spyglass-recorder       records one video or audio file; started for it, gone afterwards
spyglass-plugin-worker  WebAssembly effects (wasmi) in a separate program, on demand
spyglass-ai             text, transcripts, descriptions and AI assistants; ends when nothing waits
```

| Crate | May depend on | Must not contain |
|---|---|---|
| `spyglass-core` | serde, SQLite | GUI, OS calls, network |
| `spyglass-render` | core, tiny-skia, image | GUI, OS calls |
| `spyglass-platform` | core, windows, later Linux and macOS crates | Product rules |
| `spyglass-share` | core, HTTP client | GUI, OS calls except the one below. Secrets arrive through a trait. |
| `spyglass-ui-model` | core, platform traits | Any GUI toolkit |
| `spyglass-resident` | ui-model, platform, winit, softbuffer, tiny-skia | egui, OpenGL, SQLite, HTTP |
| `spyglass-recorder` | core, platform with `recording` | Windows, product rules of the resident |
| `spyglass-ai` | core, platform, share (network), ui-model (questions to the resident) | Windows. Libraries of others only in a child process |
| `spyglass-app` | all of the above except `spyglass-ai`, egui | Logic that a test could cover without a window |

### Exceptions to "only `spyglass-platform` calls the operating system"

Each is one small file, so that these crates stay free of the rest of the platform crate.

| File | What it calls | Why there |
|---|---|---|
| `spyglass-plugin-client/src/confine.rs` | Windows job objects | The limits must be in place before the worker gets any data, by the code that starts it. |
| `spyglass-ai/src/speech/engine.rs`, `spyglass-ai/src/read/pdf/ffi.rs` | sherpa-onnx and pdfium, loaded from the data folder | They are not the operating system, and only the child process that does this one thing may load them. |
| `spyglass-share/src/http/system_proxy.rs` | WinHTTP, to read the proxy settings | The choice belongs to one request, and a plugin must not influence it. |

Encryption for uploads also comes from the operating system, through the `native-tls` library.

## Video and audio

`spyglass-recorder` is a program of its own, started by the resident for one recording, because Direct3D and Media Foundation would stay loaded in the resident. It captures with Windows.Graphics.Capture. On the graphics card the picture is cut, scaled, converted to NV12 and encoded without a copy in memory. The webcam (`camera.rs`) is read on a thread of its own, made small by the processor and copied over a corner of each picture before the conversion, so it works on every way. A webcam that fails never stops the video. When the card refuses, the next way is tried: conversion by the processor with the encoder of the card, then with the encoder of Windows. The setting `video_on_graphics_card` turned off allows only the last way. A picture that does not change is written twice a second instead of 15, 30 or 60 times. It takes sound with WASAPI and writes fragmented MP4 (H.264 and AAC) with the sink writer of Media Foundation. These calls are in `spyglass-platform` behind the feature `recording`, which only the recorder turns on. Pictures, sound, clock and encoder are traits, so tests use made-up ones.

The two programs talk in JSON lines over standard input and output (`spyglass_core::recording`). When the resident is gone, the end of the input makes the recorder finish the file and leave the history note. When the recorder dies or stays silent, the resident keeps what it wrote: a fragmented file plays up to its last fragment. When a recording ends, `spyglass_core::mp4::settle` adds one index for the whole file at its end and turns the fragments into empty boxes, all in place. So the file stores its length and players can jump in it, and an hour of sound takes about half a second. The resident does the same for a file that a lost recorder left. The resident starts the recorder of a video at the beginning of the countdown (`Job::wait`) and sends `Go` when it ends, so the recording begins at once.

An audio recording is a second recorder process beside the capture flow, so captures, videos and a locked screen do not stop it. Its sources are in `spyglass_core::audio`. The default devices follow Windows, lost devices are tried again every second, and an app is recorded with the process loopback of Windows, including the programs it started. Audio is not a plugin, because plugins must not reach the microphone.

The studio starts the recorder itself with `Listen` to fill the list of sources and show their levels. That writes no file.

## Text, transcripts and descriptions

`spyglass-ai` does all work with models. The studio, the resident and the Explorer menu only write jobs; they never load a model. More is in [ai-plan.md](ai-plan.md) and the formats are in [ai-files.md](ai-files.md).

```text
studio, resident, Explorer, assistant
        | one JSON file per job in <data>/ai/queue, moved by renaming
spyglass-ai work            one at a time (worker.lock); ends when nothing waits
  |- spyglass-ai speech     loads sherpa-onnx, the speech model and the voices
  |- spyglass-ai read       opens pictures and PDF files (Windows OCR, pdfium)
  |- llama-server           the vision model, on 127.0.0.1 with a random port and key
        | results/<id>.json is the truth; changed/<id> tells the history
studio: History::take_in_results puts it in the SQLite index
```

- **Memory comes back** because each engine is a process. After the last file it stays for the time in the settings (0 by default means that it ends at once), then the whole program ends. A job object ends the children with their parent, also after a crash.
- **It keeps out of the way.** The processor share, priority and Windows efficiency mode come from the settings, for work that the user asked for and for background work apart. Background work waits on battery, during a video recording, and while there is not enough free memory.
- **A crash repeats nothing.** Finished steps are noted in the job. After three tries the job is marked as failed.
- **A transcript can stay without its audio.** `Kind::Transcript` marks the capture and `kept` in its result says what it was, so tidying leaves both alone and a new history lists them again (`history/sound.rs`).
- **Deleting takes the results along.** `History::remove` deletes the results of each file that no other entry has, and the database uses `secure_delete`.
- **What people corrected is never overwritten.** A result holds what the machine found and what the user made of it apart from each other.
- **The network** is used for the download of a part that the user agreed to, and for the online service when the user chose one. Nothing else.
- `spyglass-ai mcp` serves AI assistants over standard input and output, see [agents.md](agents.md). It asks the resident for captures and recordings.

The sound editor of the studio keeps a list of pieces (`spyglass_core::sound::Edit`). The file on the disk changes only with "Overwrite"; saving writes a new recording and cuts the transcript along.

Who speaks is found by the same child before it listens for words: turns and voice prints for each block of two minutes, joined over the whole recording in `speech/voices.rs`. `steps/speakers.rs` gives the names. The voices of a recording are in its result (`Reading.voices`), the people that the user named are in `ai/voices.json` (`VoiceStore`). Neither is ever exported. See [speakers-plan.md](speakers-plan.md).

## Tidying the history

The resident has no database, so it only looks at the date in `<data>/tidy.json`. After 14 days it starts `spyglass-ai tidy` at idle priority and in Windows efficiency mode. That removes captures and results whose file is gone. A file on a drive or share that is away is not gone. The last entry looked at is kept, so a run that was stopped goes on with the next start.

## Contracts

- `Bitmap` is the only image type between crates: 8-bit RGBA, sRGB, straight alpha.
- `Rect` is in physical pixels and can be negative on a second monitor. Convert to GUI points only in the app.
- `Document` holds the annotations. The original image changes only with "Overwrite", see below. Preview and export use the same renderer, so they match.
- `Registry` holds effects and destinations, built-in or plugin. Identifiers are text.
- `Job` runs long work with cancel, progress and a time limit.
- Platform backends report `Capabilities`, so the interface can hide what a system cannot do. Wayland will not list windows, for example.
- A capture may wait for a question of the system or be refused, so it never runs on the UI thread. `advice.rs` holds the explanation and the one next step for every limit. See [porting.md](porting.md).
- Texts take the names of the system from `spyglass_platform::NAMES` and key names from `spyglass_core::keyboard`.

## Overwriting

`files::exchange` gives the old file a second name, `<name> (before editing)`, and then replaces it in one step, so the name is never without a file. The old version goes to the recycle bin, or stays beside the new one when there is no bin. The edits of a picture move to the old version (`Library::moved`). When something was covered or cut off, the text that was read is forgotten, because it could tell what is no longer visible. Nothing is overwritten while the background work reads the file.

## Reading a page

`read/turn.rs` lets Windows look at the page. When most letters are not in words, it tries the other three directions, and the next page starts with the one that worked. `read/unread.rs` looks for ink that is not in a word, a line or a picture. Only those pieces go to the vision model (`steps/notes.rs`), which is much faster than the whole page, and leaves the printed text to the engine that makes fewer mistakes in names and numbers.

## Capture path

```text
hotkey -> freeze desktop -> overlay -> selected area
  -> save the original (first, always)
  -> clipboard
  -> next-step panel -> Edit | Save as | Share | Pin
  -> history
```

Encoding and saving run off the UI thread. The panel does not wait for them.

### When something fails

- The capture folder gets 8 seconds. Then the capture goes to `rescued captures` in the data folder. When that fails too, it stays in memory and is saved together with the next capture. Quitting asks once.
- A picture that was written but not named before a forced stop gets its name at the next start (`files::rescue_leftovers`).
- A panic closes the windows of the resident, but the saving goes on. A second panic within 10 seconds ends the program with a message.
- `spyglass_core::log` takes only fixed texts, numbers and error codes, so it cannot hold anything private. Keep it that way.
- Windows of the resident keep their size in real pixels on every monitor. The overlay closes when the monitors change.
- Nobody can get stuck behind the overlay (`app/way_out.rs`). Escape, a right click and Cancel close it. It also closes by itself 0.3 seconds after it loses the keyboard, after 10 seconds without keyboard and mouse, when the screen is locked, and when it cannot be painted.

## Differences from ShareX

- One editor and one effect list, instead of four editing surfaces and two effect libraries.
- An explicit list of typed steps, instead of dialogs opened from inside a worker.
- Secrets go to the operating system's store, not to a settings file.
- A share failure never deletes the local file.

## Two programs

The owner asked for the smallest possible footprint. A GPU interface that stays loaded held about 170 MB of private memory in our test, so it must not stay loaded.

| Program | Draws with | Lifetime | Target |
|---|---|---|---|
| `spyglass` | winit, softbuffer and tiny-skia on the CPU | Always running | Under 15 MB private memory and about 0% CPU while idle |
| `spyglass-studio` | egui 0.38.1 with glow on the GPU | Starts on demand, exits with its last window | Nothing left behind |

The resident allocates the frozen picture and window buffers for a capture and frees them afterwards. The targets are not measured yet.

## Technology

Evidence and alternatives: [research/stack.md](research/stack.md).

- egui is GPU-rendered and shares the look of the sibling apps. They use 0.31, which lacks later Windows fixes.
- The overlay shows the frozen picture in an opaque window per monitor. Full-screen transparent windows turned black with glow in our test.
- GPUI is the runner-up for the studio.
