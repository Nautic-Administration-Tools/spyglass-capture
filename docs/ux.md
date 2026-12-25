# User experience rules

Spyglass must be easier than ShareX and lighter than Snagit. The evidence is in [research/snagit.md](research/snagit.md) and [research/sharex.md](research/sharex.md). The numbers are our targets.

## The main flow

1. Press the capture key. The screen freezes under the overlay.
2. Drag an area, or click a highlighted window. Release to finish.
3. The image is already on the clipboard and saved. A small panel offers **Copy, Edit, Save as, Share, Pin**.

That is two actions from key to paste. The panel never takes keyboard focus, so the user can paste at once.

## Rules

| # | Rule | Test | First version |
|---|---|---|---|
| 1 | The first capture needs no configuration | A new user pastes a capture within 60 seconds of first launch | Yes |
| 2 | Two actions from key to paste-ready | One key and one drag leave an image on the clipboard | Yes |
| 3 | The key works, or the app says why | A taken Print Screen key shows a message and a fix | Yes |
| 4 | One key reaches every mode | Each mode is one click or key away inside the overlay, with a text label | Yes |
| 5 | Show the next step after each capture | Panel within 300 ms, no focus change, can be reopened | Yes |
| 6 | Nothing leaves the computer without a clear action | No upload by default. The first upload names the server and asks. | Yes |
| 7 | No capture or edit is lost | After a forced stop, the capture and all but the last 5 seconds of edits remain | Yes |
| 8 | One settings window with one search | Every setting is found by its label and an everyday synonym | Yes |
| 9 | Simple first | At most 13 basic settings. The Advanced switch changes what is shown, never what happens. | Yes |
| 10 | Save what I just did | A preset takes at most 3 actions from the panel | Later |
| 11 | Icons differ by shape and colour, and main actions have text | No icon-only main action. Menus fit a 1080p screen at 150% scaling. | Yes |
| 12 | Instant and small | Overlay within 100 ms (95th percentile), idle private memory under 15 MB, installer as small as possible | Measure from the start |
| 13 | Redaction is permanent on export | No original pixels or layers remain. The solid cover is the default. | Yes |
| 14 | Scrolling capture has a manual fallback | A failed automatic scroll still gives an image | Later |
| 15 | Updates never surprise | An upgrade keeps settings and keys | Yes |

## Wording

- Name actions by their result: "Copy text from screen", not "OCR task".
- An error says what happened, that the capture is safe, and what to do next.
- Do not use "task", "workflow", "uploader" or "job" in the interface. Use "preset" and "destination".

## Look

- Teal accent, navy text and white surfaces, shared with Signalmast Terminals. Light by default, with dark and "Same as Windows".
- Compact by default. ShareX 22 was criticised for wide padding and lookalike icons.
- Every painted control has an accessible name. Text contrast is at least 4.5 to 1.
