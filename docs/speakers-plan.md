# Telling speakers apart: plan

Asked for on 26 December 2026: a transcript of a meeting says who speaks. "Speaker 1" and "Speaker 2" can get a real name, Spyglass remembers the voice, and writes the name by itself the next time.

## What the user sees

- A transcript with more than one voice has **Speaker 1**, **Speaker 2** and so on in front of the lines, in the order in which they start to talk. A recording with one voice stays without a label, until that voice has a name.
- Above the lines is a row with the speakers and how long each of them talks. A click on one opens a field for the name, with the known names below it, and **Remember this voice** (on).
- Two speakers with the same name become one. This is also the way to repair a voice that was split in two.
- In **Correct text** every line has a choice of speaker, for a line that has the wrong one.
- **Options** has the number of speakers. "Find out" is the usual choice. A number helps when Spyglass finds too many or too few.
- A transcript from before this version offers **Tell speakers apart**.
- Settings, under **Transcripts**: **Tell speakers apart** (on), **Remember voices** (on), and the list of known voices with **Rename**, **Forget** and **Forget all voices**.

## Privacy

A voice print is personal data that can identify somebody (biometric data under the GDPR). So:

- A print is made on this computer and stays there. It is never sent, and never written to an exported file, the log, or the answer to an assistant.
- Spyglass remembers a voice only when the user gives it a name. It never learns from its own guesses.
- Everything can be forgotten in the settings. **Remember voices** turned off means that no voice is compared or added. Names that were given stay in the transcripts.
- Deleting a capture deletes the prints in its transcript. What was remembered under a name stays until it is forgotten.
- The user guide says that the others in a meeting should know about it.

## Engine

sherpa-onnx 2.0.4 is there already and has everything that is needed. Only one new part is downloaded, "Tells speakers apart" (33 MB), with two models:

| Model | Work | Licence |
|---|---|---|
| pyannote segmentation 3.0 | Who speaks when, within ten seconds | MIT, CNRS |
| WeSpeaker ResNet34-LM, trained on VoxCeleb | A voice as 256 numbers | CC-BY-4.0, WeSpeaker |

Measured on meetings that were put together from LibriSpeech (public, 26 speakers), with short turns, overlaps, and in half of them a noisy telephone-like microphone:

| Model for voices | Same person, other microphone (lowest, middle) | Other persons (highest) | Number of speakers right in 6 meetings of 3 to 6 people |
|---|---|---|---|
| WeSpeaker ResNet34-LM | 0.44, 0.66 | 0.49 | 6, with 0 to 3 percent of the time wrong |
| WeSpeaker CAM++ | 0.50, 0.70 | 0.58 | 5 |
| NeMo TitaNet small | 0.21, 0.38 | 0.30 | not compared further |

ResNet34-LM is chosen. Voices are one person from 0.47: 0.45 and 0.5 both found the right number each time. A known voice needs 0.5 and a lead of 0.05. The person was the best match 26 out of 26 times.

**The library groups turns itself, but not well enough.** It put two people in one group now and then, and one such group pulled both together for the whole meeting: up to 37 percent of the time was wrong. So only its turns are used. Spyglass makes a print of each turn and joins them.

**With the finished worker** and the real models (release build, on a computer that was busy with other work):

| Recording | Speakers found | Words with the right speaker | Time, with loading |
|---|---|---|---|
| 3 people, 2:54 | 3 | 100 % | 35 s |
| 2 of them and a stranger, noisy microphone, 1:41 | 3. Both were recognised, the stranger was not given a name | 100 % | 19 s |
| 5 people, 9:05 | 5 | 100 % | 89 s |

These people read from books and do not interrupt each other much, so a real meeting is harder. The numbers choose a model, they promise nothing.

## How it works

1. The child `speech` goes through each track in blocks of two minutes, so a long meeting takes no more memory than a short one. Each block gives turns, and each turn a voice print. Turns that are alike enough are put together within the block.
2. The voices of all blocks and all tracks are joined while the two that are most alike are alike enough. A turn of less than 2 seconds is too short to compare and goes to the one it is most like.
3. The words are written out as before. A sentence ends where another voice goes on, but only when each part has at least two words and 0.8 seconds; otherwise the sentence stays whole and gets the voice that speaks most of it. A change near the end of a sentence moves to that end. Whisper gives no times for words, so there each sentence gets one voice.
4. The echo of the computer in the microphone is left out as before. A microphone line is also an echo when the same voice speaks at the same time in another source, so lines that were cut in another way are found too.
5. The parent gives names: first the name that the user gave to this voice in an earlier transcript of the same recording, then a known voice, then the source when it holds only this voice, then "Speaker 1".

When telling speakers apart fails, the transcript is still made, with a remark to check.

Work that was asked for by hand asks for the new part before it starts, together with the speech model. Transcripts that a setting starts never wait for it: they use it when it is there.

## Where it is kept

- `ai/results/<id>.json`: `voices`, with the name, the seconds, who gave the name and the print. Renaming a speaker changes the lines in `found` and in `corrected`, because it is no correction of the text and must survive a new transcript.
- `ai/voices.json`: the known people, each with at most eight prints and the result that each print came from. A name that is corrected takes its print along to the other person.
- A print is written as text with the name of its model, so prints of a later model are never compared with those of this one.

## Not in this version

- Two people who talk at the same time: the words go to one of them.
- Names in a transcript that is already exported.
- Voices on more than one computer.
