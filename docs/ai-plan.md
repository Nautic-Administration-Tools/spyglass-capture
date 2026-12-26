# Local AI: plan

Status: final, 26 December 2026. Reviewed from three sides: architecture and security, user experience and completeness, and technical feasibility. The section **Decided after the reviews** wins where it differs from the text below it. The owner's request is listed at the end with the part that answers it.

## Decided after the reviews

**Proven on the owner's computer** (Ryzen AI 7 350, Radeon 860M, busy with a build): Parakeet v3 wrote 14 seconds of speech in 1.2 seconds with about 1 GB; one piece of 170 seconds took 4 GB, so sound is always cut into pieces of at most 28 seconds, at a silence when there is one. Qwen3-VL 4B described a picture in 43 seconds and wrote its table in 22, with a peak of 5.4 GB, on Vulkan. It invented an application name and left out a toolbar.

### Programs

- The coordinator (`spyglass-ai work`) opens no document and no model. Pictures and PDF files are read in the child `spyglass-ai read`, sound in `spyglass-ai speech`, vision in `llama-server`. Every child is in a job object that ends with its parent, gets its priority, efficiency mode and number of threads set explicitly, and ends after its last job.
- Vulkan must earn its place: when the start fails, takes longer than 120 seconds, or the child dies, it is ended and tried once on the processor. What worked is remembered for this version of the driver and engine.
- `llama-server`: one slot, context 8192, `--cache-ram 0`, no web page, no slots page, offline, random port on 127.0.0.1, the key in its environment and never on the command line. The client is a few lines over a plain socket, so no proxy and no redirect is possible.
- Components live in `<data>/ai/engines/<name>-<version>/`. An archive is unpacked into a new folder with checks against paths that leave it and against its largest size, then the folder is renamed into place. The SHA-256 of each download is checked before it is unpacked, and a mark is written only when all files of a part are there. The files are not checked again at each start: a program that can change them there runs with the rights of the user already. Programs start with an absolute path and their own folder as the working folder.

### Queue without lost work

1. A producer writes the job file first and then starts `spyglass-ai work`. The worker tries a file lock and ends at once when another one has it.
2. The worker that finds the queue empty lets the lock go, looks once more, and takes the lock again when something came in. So a job is never left without a worker.
3. A job moves by renaming its file: `queue`, `running`, then `done` (a receipt, the last 200 are kept) or `failed`. The file holds the steps that are finished: `result`, `files`, `name`. After a crash the work goes on after the last finished step, at most twice.
4. `cancel/<id>` asks to stop. `status.json` says what runs, how far, and which engine is loaded. Studio and tray read these files; nobody needs a connection.
5. A result is changed only through `ResultStore`, which locks it, reads it again, changes it and raises its revision. The database holds only an index of the results and is rebuilt from them.
6. The wish for a transcript travels in the job of the recorder. The recorder itself, and the rescue of a lost recording, write the transcript job. So it survives the end of the tray program.
7. The folder `ai` is left out when a new portable version takes over the data of the last one, except for results, and the engines are moved, not copied.

### What the user sees

- All settings of this subject are advanced; there are none among the 13 basic ones. The model, language and format are asked where they are needed and remembered.
- **First use:** "Transcribing needs a speech model. Download Parakeet (671 MB)? It stays on this computer, and nothing is sent anywhere." with **Download and transcribe**, **Choose another model**, **Not now**. The request waits for the download.
- Words: text level **Quick** and **Careful (slower, check the result)**; speed **Quiet**, **Balanced**, **Full speed**; page **Background work**; action **Get the text**; **Folder rules** for recipes.
- What the user asked for by hand runs at Balanced, what comes from folders or happens by itself at Quiet. Both can be changed.
- Notices stay until they are closed: "Transcript ready", "The transcript failed. Your recording is safe.", "Text saved beside the file". Many files share one notice.
- Every state has a sentence: "Transcribing: 12 of 48 minutes, about 6 minutes left", "Waiting: not enough free memory (needs 3 GB)", "Paused: on battery", "Paused while you record a video", "No speech found in this recording", "No text found in this picture", "This PDF needs a password", "The download stopped. 310 of 671 MB are kept.", "Not enough disk space: 2.9 GB needed, 1.1 GB free", "The file was moved or deleted. The text is still here.", "Nothing is loaded".
- Language: Parakeet finds the language itself and takes no choice. The choice is shown only for Whisper.
- Only uncertain results are marked, with the filter **To check**.
- Renaming is what the owner asked for, so it is on together with the transcript. It waits while the file is open, never writes over anything, is written down before it happens so it can be finished or undone, and the notice says the new name with **Undo name**.
- Categories come from a list that the user can change. The model is given the existing tags and told to prefer them. The application is the one Spyglass saw when it made the capture; a guess of the model is used only for files from outside.
- Quick and Careful work together: Careful gets the words that Windows found, and words that are missing from its answer make the page "Check this page".
- Sound editor: works with the keyboard too (Left and Right, Shift selects, Space plays, times can be typed). It edits the mixed recording; the files of single sources stay. **Save as a new recording** is the only way to save, so the original always stays. Videos can be transcribed; cutting them comes later.
- Folder rules: one window with four steps: the folder, what should come out, **Try it on a file**, and the switch "Convert new files in this folder by themselves". It asks what to do with files that are already there. Fields need Careful.
- PDF and other files from outside get a place in the history with the type **Documents**. The original stays where it is.

### Watching folders

The tray program only hears that something changed and starts `spyglass-ai scan <folder>`. The scan looks at the files itself, so a lost notice or a full buffer costs nothing. It looks at every watched folder once when the tray program starts. A file is taken when size and time did not change for 3 seconds, it opens, and is checked again after the work. Links that lead out of the folder, online-only files, files that Spyglass wrote (they carry a mark, and are in its list), the rules file and the examples are skipped. A file is done once for each version of the rules.

### Agents

- Off by default. When it is turned on: **Look at captures and text**, **Read and transcribe files**, **Capture and record**, **Change and delete**, each a switch; only the first two start on. The page says: "What an assistant reads can go to the online service it uses."
- One table gives every command and tool its permission. The settings are read again for each call, and unreadable settings mean no. Links for deleting shares, secrets, settings of agents, programs to run and destinations are never given or changed.
- Tools that delete use the recycle bin. Files outside the capture folder and the watched folders can be read only when the user added them in Spyglass or named them in the switch list **Folders for assistants**.
- This is no wall against a program that already runs with the rights of the user, and the page says so.
- `list_commands` and `run_command` come from the command list, so new commands appear by themselves with their permission.

### Online, when the user wants it

Asked for on 26 December 2026: use a ChatGPT or Claude subscription instead of the model on this computer.

- **ChatGPT:** the user signs in with their plan in the Codex program of OpenAI. Spyglass starts that program (`codex exec`, without tools, in an empty temporary folder, nothing kept) with the picture and the question. Spyglass never sees the sign-in.
- **Claude subscription:** the rules of Anthropic do not allow other programs to send work through a Claude subscription. So it goes the other way round: **Connect Claude** gives Claude (desktop app or Claude Code) access to Spyglass through `spyglass-ai mcp`. The assistant then reads the captures that wait, inside its own app and with the subscription, and puts text, description and tags back with `save_reading`.
- **Claude with a key:** for the button inside Spyglass itself, a key of the Claude API, kept in the credential store of Windows.
- Nothing is sent before the user chose a service in a window that says what is sent and to whom. By itself the online service is used only for one file at a time by hand; **Read and describe online** makes it the usual way, and folders and new captures need their own switch. Rules in a folder can never turn it on.
- Sound is never sent. Text of a transcript is sent only for its name, and only when the online service is the usual way.
- Every result names the service that made it.

### Shared code (made before the parts)

- `spyglass_core::ai`: settings, jobs, results, rules, output, `Queue`, `ResultStore`, `Part` (downloads). `history::Entry::read`, `Query::{tag, category, to_check}`, `History::{take_in_results, tags, categories}`.
- `spyglass_platform::work`: `start_ai_work`, `start_ai_scan`, `ai_program`; with the feature `work` also process groups, priority, memory and power.
- `spyglass-ai`: `read` (child for pictures and PDF), `mcp`, and the worker.

### Not done now

- Real training of a model. AppContainer for the children. The first level of the Explorer menu on Windows 11 (needs a signed package). Cutting of videos.

## In one minute

Everything runs on this computer. Nothing is loaded, watched or downloaded until the user asks for it. One extra program, `spyglass-ai`, works through a queue and ends when the queue is empty, so no memory stays behind. The models run in child processes of that program, so ending a child frees all of its memory at once.

```text
tray program (resident) ---- watches folders, shows notices, starts recordings
studio ---------------------- shows and corrects results, edits sound, settings
Explorer right click -------- spyglass-ai add ...
AI agent (MCP client) ------- spyglass-ai mcp
        \        |        /
         queue: one small JSON file per job in <data>/ai/queue
                    |
              spyglass-ai work      (one copy, no window, low priority)
                 |-- spyglass-ai speech    Parakeet or Whisper, sherpa-onnx library
                 |-- llama-server          Qwen3-VL 4B, llama.cpp
                 `-- in itself             Windows text recognition, PDF through pdfium
```

## Programs and crates

| Piece | What | Must not |
|---|---|---|
| `spyglass-core::ai` | Types: job, result, folder recipe, model list, output formats (md, json, xml), file names. Pure, no I/O except the queue and result files. | Know a model or a window |
| `spyglass-core::history` | New tables `results`, `tags`, full-text search (FTS5). Only studio and `spyglass-ai` use SQLite. | |
| `spyglass-ai` (new, about 4 MB) | Queue runner, downloads, engines, PDF, watch scan, `mcp`, `add` for Explorer and scripts | Contain egui or a model |
| `spyglass-resident` | Watches folders (a sleeping system call per folder), starts `spyglass-ai`, shows "Transcript ready", answers agent commands | SQLite, HTTP, models |
| `spyglass-recorder` | Also: reads a sound file into peaks, plays an edit, writes an edit | |
| `spyglass-app` | Text and tags panel, transcript page, sound editor, AI activity page, Local AI settings, folder recipe window | Load a model |

## Engines and models

Nothing of this is in the installer. Each is a component with a fixed version, address, size and SHA-256 in the program. A component is used only after its hash is right. Downloading starts only after the user chose it and saw the size. A download can be paused by cancelling and goes on where it stopped. Settings shows each one with its size, licence and **Delete**.

| Component | Size | Licence | For |
|---|---|---|---|
| sherpa-onnx 2.0.4 (shared, MT, MinSizeRel, without speech synthesis) | 7 MB | Apache-2.0, onnxruntime MIT | Speech engine |
| **Parakeet TDT 0.6B v3 int8** (default) | 671 MB | CC-BY-4.0, needs attribution | 25 European languages, finds the language itself, writes punctuation |
| Whisper small int8 | 375 MB | MIT | Alternative |
| Whisper large-v3-turbo int8 | 1.04 GB | MIT | Alternative |
| Silero voice detection | 1 MB | MIT | Cuts long sound at silences |
| llama.cpp for Windows (Vulkan, with processor fallback) | 31 MB | MIT | Vision engine |
| **Qwen3-VL 4B Instruct Q4_K_M** with projector Q8 | 2.95 GB | Apache-2.0 | Describe, tag, precise text, file names |
| pdfium | 4 MB | BSD-3 / Apache-2.0 | PDF text and pages |

Text recognition has two levels:

- **Fast** (default): the engine of Windows. No download, about a second for a page. Spyglass works out paragraphs, headings (larger letters) and simple tables (aligned columns) from the places of the words.
- **Precise**: Qwen3-VL writes Markdown with headings and tables. Slower, for difficult pages. It can invent text, so the result says which engine was used, and pages where it differs strongly from Fast are marked "Check this page".

## The queue

- A job is `<time>-<random>.json` with: file, what to do (`transcribe`, `describe`, `text`, or `recipe`), choices, where the output goes, who asked, tries. Written atomically. States by folder: `queue`, `running`, `failed`. Finished jobs are removed; the result stays.
- `spyglass-ai work` is single (the lock of `link.rs`). It takes jobs in the order: asked by the user, then agents, then watched folders. Jobs for the engine that is loaded go first within the same class, so models are not swapped for each file. Two models are never loaded together.
- After the last job of an engine, that engine ends at once, or after the setting "Keep the model ready" (Off, 1, 5 minutes; Off by default). When nothing is left the program ends.
- After a crash a job in `running` is tried once more, then goes to `failed` with a sentence. A file that changed while it was read is done again.
- Priority setting: **Background** (default: idle priority, efficiency mode, a quarter of the processor threads), **Normal** (below normal, half), **Fast** (normal, all but one). The children inherit it. Extra switches: "Pause on battery" (on) and "Pause while a video is recorded" (on).
- Before loading a model the free memory is checked: with too little, the job waits with a reason instead of making the computer swap.

## Results

The canonical result is one JSON file, `<data>/ai/results/<id>.json`: original path, SHA-256, engine and model versions, time, language, pages (number, blocks: heading level, paragraph, table with cells, list; source `pdf` or `ocr`; confidence), transcript segments (start, end, text), category, description, application, tags, the machine's version and the user's corrections side by side, `reviewed`. A correction never overwrites what the machine wrote, and running again never overwrites a correction without asking.

The history database holds an index of it for search. It can be rebuilt from the JSON files. Tags are rows, so they can be renamed and counted.

Output for people and other programs, chosen by the user: `md` (default, with a YAML head), `json`, `xml`; for transcripts also `txt`, `srt`, `vtt`.

Where: for captures inside Spyglass, the data folder plus **Save as** and the setting "Also save transcripts in" a folder. For files from Explorer and watched folders, beside the original: `invoice.pdf` gives `invoice.pdf.md`. Never over a file that Spyglass did not write itself. "Everything in one folder" is an option of the recipe.

## Recording and transcripts

- The window for audio (and the video window) gets the switch **Write a transcript afterwards** with a language choice (Automatic, and the six languages). Off by default.
- The resident queues the job when the recording is saved, and the panel says "Transcribing…". When it is done: a notice "Transcript ready" with **Open** and **Copy text**. A Windows notification is not used, because the panel already does this and works without registration.
- With separate files for each source, each is transcribed and the transcript shows the speaker as the name of the source (for example "My microphone", "Teams"). That is free speaker separation for calls.
- Whisper needs pieces of at most 30 seconds, Parakeet works best under some minutes: voice detection cuts at silences.
- After the transcript a file name is suggested: `2026-12-26 04.39 Planning of berth 4.m4a`. With Qwen installed it writes the title, otherwise the most telling words of the transcript are used. **Name recordings by their content** is on when a transcript was asked for; the recording, its transcript and its folder of sources are renamed together, the history follows, and **Undo name** is in the menu. Files that were not made by Spyglass are never renamed.

## In the studio

- **Picture:** the panel at the right gets a part **Text and tags** with **Describe**, **Read text**; then category, application, description, tags as chips and the text, all editable. **Looks right** marks it reviewed. In history: search finds text, tags and descriptions, a tag filter, and a mark for results that nobody checked.
- **Recording:** the page inside the editor shows the sound as waves with zoom, play, and a playhead. Below it the transcript; a click on a sentence plays from there, text can be corrected. Buttons: **Transcribe**, **Save transcript as**, **Copy**.
- **Edit sound:** select with the mouse, then **Delete**, **Keep only this**, **Silence**, **Louder/softer**, **Fade in/out**, cut and paste, drag a piece to move it, undo and redo. The edit is a list of pieces of the original, so nothing is lost. **Save** makes a new recording and leaves the original, or replaces it with the original in the recycle bin when the user chooses that. The transcript is cut along by its times.
- **AI activity:** a list of what waits, runs, failed (with **Try again**) and is done, with **Pause** and **Cancel**. A small line at the bottom of the editor while something runs.
- **Settings, page Local AI:** download the models, default speech model, language, text level, output format, priority, where transcripts go, what is done with new captures by itself (nothing by default), Explorer menu, watched folders, agents.

## Explorer

A submenu **Spyglass** for pictures, PDF, sound and video files: **Read text**, **Describe and tag**, **Transcribe**, **Do everything**. Made for the current user in the registry (`SystemFileAssociations`), switched on in Settings and by the installer's question, removed by the uninstaller. On Windows 11 it is under **Show more options**: the first level needs a signed package, which can come with the signing of releases.

## Folder recipes

A folder with `spyglass-recipe.toml`. The window **New AI folder** makes it; a text editor works too.

```toml
version = 1
output = "json"            # md, json or xml
text = "precise"           # fast or precise
files = ["*.pdf", "*.png"]
instructions = "Delivery notes of ships. Dates are day-month-year."
output_folder = "done"     # optional, inside this folder

[[fields]]
name = "ship"
description = "Name of the ship"
type = "text"              # text, number, date, yes-no, list, table
required = true

[[examples]]
file = "examples/note-1.pdf"
result = "examples/note-1.json"
```

"Training" means: instructions, fields and up to five corrected examples that go with every request. The model itself is not changed: real fine-tuning needs hours on a strong graphics card and thousands of examples. In the app, **Use as an example** on a corrected result adds it. The fields become a JSON schema that the engine is forced to follow, so the output always has the same shape. A missing required field gives "Check this file", never an invented value.

Watching: the user adds a folder in Settings. A recipe file alone starts nothing, because it can come with a downloaded folder. The resident watches with one sleeping call per folder. A new file is taken when its size has not changed for 2 seconds and it can be opened. Files are known by path, size, time and hash in a small list, so a restart does not do them again. Outputs and the recipe itself are ignored. When the resident starts, it looks once for files that came while it was off.

## Agents

`spyglass-ai mcp` speaks the Model Context Protocol over standard input and output, so Claude, Codex, VS Code and others can use it. Settings, **Agents**, has a switch (off by default) and a button that copies the configuration. What an agent may do has four switches: **Look** (history, text, transcripts; on), **AI jobs** (on), **Capture and record** (off), **Change and delete** (off). Recording always shows the bar, and an agent cannot hide it. Every action is in AI activity. The same functions are commands (`spyglass-ai list --json`), for scripts.

Tools: `search_captures`, `get_capture` (with picture), `get_text`, `get_transcript`, `add_job`, `list_jobs`, `cancel_job`, `set_tags`, `correct_text`, `rename_capture`, `capture_screen`, `start_recording`, `stop_recording`, `recording_status`, `open_in_studio`, `annotate_capture`, `export_capture`, `list_settings`, `change_setting`, `delete_capture` (recycle bin).

Text from pictures and PDF files can hold instructions meant to mislead an agent. Results are therefore returned as data with their source, and `change_setting` cannot change the agent switches, programs to run, or destinations.

## Safety and privacy

- PDF, pictures and models are read outside the studio and the resident. `llama-server` listens on 127.0.0.1 with a random port and a random key for each start, and is in a job object that ends with its parent.
- Only the download of components uses the network, over HTTPS with a fixed hash.
- Logs hold no file names and no text.

## Build order

| Step | Part | Who |
|---|---|---|
| 0 | Proof: sherpa-onnx library called from Rust with Parakeet, llama-server with a picture and a schema, on this computer; memory after the end | main |
| 1 | `core::ai` types, queue, outputs, history tables | main |
| 2 | `spyglass-ai`: downloads, runner, speech, vision, text, PDF, recipes, names | main and one agent |
| 3 | `spyglass-ai mcp` and commands, resident side of agents | agent |
| 4 | Recorder: peaks, play, export; sound editor and transcript page | agent |
| 5 | Studio: text and tags, activity, settings, recipe window, history search | agent |
| 6 | Resident: watching, notices, transcript after recording; Explorer menu and installer | agent |
| 7 | Whole test with real models on made-up files, memory and speed, documents, package | main |

## What the owner asked, and where it is

| Asked | Part |
|---|---|
| Transcribe nl, de, fr, es, en, it with Parakeet v3, Whisper small and large-v3-turbo | Engines and models |
| Qwen3-VL 4B: category, description, application, tags | Results, studio |
| Complete text of screenshots and PDF, existing text where available, pages, headings, tables | Text recognition, results |
| Originals, text, metadata, editable tags, structured and searchable | Results |
| Background queue, local, review and correct | The queue, studio |
| Unload models and memory | The queue: every engine is a process that ends |
| Notice when the transcript is ready, asked while recording or later in the editor | Recording and transcripts |
| Sound editor with waves, cut, move | Edit sound |
| Save transcripts elsewhere | Results, recording |
| File name from the transcript with date and time | Recording and transcripts |
| Processor priority | The queue |
| Right click in Explorer, output in the same folder | Explorer |
| json, xml or md | Results |
| Settings file in a folder, taught for specific files, watched | Folder recipes |
| Agents can control the app | Agents |
