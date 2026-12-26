# Files that Spyglass writes for other programs

Spyglass can write what it read, described or heard as Markdown, JSON or XML. Text from `invoice.pdf` comes in `invoice.pdf.md`, `invoice.pdf.json` or `invoice.pdf.xml`: beside the file, or in the output folder of the folder rules. Transcripts can also be saved as text (`txt`) or subtitles (`srt`, `vtt`).

- Spyglass replaces only files that it wrote itself and that nobody changed since then. Otherwise the new one is called `invoice.pdf (2).md`.
- Every file has `made_by: Spyglass Capture` near its start. Spyglass skips such files when it looks for new ones.
- All files are UTF-8. Names in the JSON and XML are never changed, only added.

## JSON

| Name | Meaning |
|---|---|
| `made_by`, `version` | `Spyglass Capture` and the version of this shape, now 1 |
| `file`, `sha256` | Name and fingerprint of the original |
| `made_at` | Time in UTC |
| `engines` | What read it, such as `Text in the file`, `Windows text recognition`, `Qwen3-VL 4B`. An online service has `(online)` in its name |
| `reviewed` | `true` when a person said that it is right |
| `checks` | Why somebody should look at it. Empty when nothing is strange |
| `title`, `category`, `application`, `description`, `language` | Only when they are known. The language is a code of two letters |
| `tags` | List of words |
| `fields` | The values that the folder rules asked for, by name. `null` when a value was not found |
| `pages` | For each page: `number`, `source` (`file`, `quick` or `careful`), `blocks` and `text` with all words |
| `transcript` | List of `from_ms`, `to_ms`, `speaker` and `text`. `speaker` is the name of who speaks, `Speaker 1`, or the source of the sound. It is empty when only one voice was heard |

A block has a `kind`:

| `kind` | Other names |
|---|---|
| `heading` | `level` (1 to 6), `text` |
| `text` | `text` |
| `list` | `items` |
| `table` | `head` (whether the first row is the head), `rows` (every row has the same number of cells) |

The result file that Spyglass keeps for itself (`ai/results/<id>.json`) also has `kept` when the user deleted the audio and kept the transcript: the capture that is left. It is not in the exported files.

Corrections of the user are in the file; what the machine first found stays in Spyglass. Voice prints also stay in Spyglass and are in none of these files.

## Markdown

The facts are in a head between two lines with `---` (YAML), with the same names as in the JSON. Then follow the pages as normal Markdown with headings, lists and tables. With more than one page, `<!-- page 2 -->` is before each page. A transcript has a line for each sentence: `**[1:02]** *Speaker:* text`.

## XML

The same names as elements inside `<document made_by="Spyglass Capture" version="1">`: `<tags><tag>`, `<fields><field name="…"><value>`, `<page number="1">` with `<heading level="1">`, `<text>`, `<list><item>` and `<table head="true"><row><cell>`, and `<transcript><said from_ms="…" to_ms="…" speaker="…">`. A list in a field has several `<value>` elements, and a table in a field has `<row><cell name="…">`.

## Folder rules

The file `spyglass-rules.toml` in a folder says how its files are read. Spyglass makes it for you under **Folder rules**; you can also write it by hand.

```toml
version = 1
output = "json"                 # md, json or xml
text = "careful"                # quick or careful
describe = false                # also title, category, description and tags
files = ["*.pdf", "*.png"]      # which files, by name
instructions = "Delivery notes of ships. Dates are day-month-year."
output_folder = "done"          # inside this folder; empty: beside each file

[[fields]]
name = "ship"
description = "Name of the ship, usually at the top right"
type = "text"                   # text, number, date, yes-no, list or table
required = true                 # without it the file is marked to check

[[fields]]
name = "articles"
type = "table"
columns = ["article", "amount"]

[[examples]]                    # at most five, corrected by you
file = "spyglass-examples/note-1.pdf"
result = "spyglass-examples/note-1.json"
```

The model learns from the instructions, the descriptions of the fields and the examples, which go along with every file. The model itself is not changed. A value that is not in the file stays empty and is never made up on purpose, but a model can make mistakes, so look at the files that are marked.

A file with rules starts nothing by itself. New files are converted only in folders that you added in Spyglass.

## Commands for scripts

```text
spyglass-ai add text --beside=json "C:\Notes\a.pdf"     text of pictures and PDF files
spyglass-ai add describe FILE                           title, category, description and tags
spyglass-ai add transcribe --beside FILE                sound and video
spyglass-ai add all --beside FILE                       everything that fits the file
spyglass-ai scan "C:\Notes"                             look for new files in a watched folder
```

`add` prints the number of the job and returns at once. The work is done in the background, one file at a time.
