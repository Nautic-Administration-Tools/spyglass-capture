# Keeping only the transcript: plan

Asked for on 26 December 2026: when a transcript is ready, the audio file can go and the transcript stays. The history finds what is left, and can delete the audio of many recordings at once.

## What the user sees

- A recording with a transcript has the button **Delete audio file** in the editor, in the history and in the menu of a tile. A question says what goes: the audio file and the separate files of its sources go to the recycle bin, and the transcript, the tags and the name stay.
- The page of the recording looks the same afterwards, without the wave and the player: name, date and transcript, with copying, saving, correcting and naming speakers. What needs the sound is not offered: playing, showing the file, transcribing again, another number of speakers.
- In the filter, **Audio** shows recordings and the transcripts that are left of them. **Transcripts** shows only the transcripts that are left.
- **Clean up...** in the history has two choices: captures older than a number of months, and the audio files that have a transcript. It says how many files and how much room that is. Favourites keep their audio there. For recordings that the user marked, the question about deleting offers **Delete only the audio files** too.
- Deleting a transcript that is left deletes it for good, because there is no file for the recycle bin. The question says so.
- An audio file that comes back from the recycle bin to its old place belongs to its transcript again when the user opens it.

Videos keep their file. The request is about audio, and a video has more in it than what was said.

## How

- `Kind::Transcript` marks the capture, without a new layout of the database. The path stays the same, since the transcript is found by it. An older version shows such a capture as a picture that is missing.
- The transcript file (`ai/results/<id>.json`) gets `kept`: the capture that it is left of. The files are the truth, so a new history can list it again, and the tidy run knows that nobody should miss the file.
- The capture is marked first, then the file goes to the recycle bin. When that fails, the mark goes away again. A crash in between leaves a marked capture whose file is there, and opening it repairs that.
- It is refused when there is no line in the transcript, or when a job for the file waits or runs.
- The tidy run leaves these captures and their transcripts alone.

## Work

| Part | Where |
|---|---|
| Marking, lists, tidy, a new history | `spyglass-core/src/history/sound.rs` |
| The question, the recycle bin, many at once, filters, tiles | `spyglass-app/src/history` |
| The page of a recording, the transcript without sound | `spyglass-app/src/studio/workspace/recording.rs`, `transcript` |
| Assistants: the kind `transcript` | `spyglass-ai/src/mcp` |
| Guide, changelog, live test | `docs`, `CHANGELOG.md` |
