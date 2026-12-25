# Snagit, ShareX and the UX rules for Spyglass Capture

Research date: 2026-12-24.

How to read this file:

- **[S]** is a sourced fact, with a link. **[J]** is our own judgement. **[U]** is unconfirmed, second-hand or possibly outdated.
- Web pages were read on the research date. "Undated" means the page shows no date.
- Clean-room: this describes behaviour in our own words. Do not copy TechSmith text, artwork, stamps, templates or icons. Short quotes from public user posts are attributed.

## Summary

1. **Most ShareX criticism found online predates a full rewrite.** ShareX 22 (20 October 2026) replaced every screen of the UI. Compare Spyglass with 22.5, not with old screenshots.
2. **ShareX is not slow in number of steps.** With default settings its region capture takes fewer actions than Snagit's All-in-One flow. Its difficulty lies in configuration, finding things, and results the user did not expect. [J]
3. **Snagit is easy because each capture lands somewhere visible, with the next action in view.** The editor opens, the image is already saved, and sharing is one button. [J]
4. **Snagit's weak points are price model, size and speed.** It is subscription-only and asks for 1.6 GB of disk space.
5. **The ShareX 22 backlash is a warning for us.** Users rejected single-colour icons, wide padding, lost features and slower capture. "Friendlier" must not mean emptier, bigger or slower.

---

## 1. Snagit version, price, platforms

| Item | Finding | Source and date |
|---|---|---|
| Current Windows version | 2027.0.1, released 24 November 2026. 2027.0.0 was released 11 November 2026. | [S] [Windows 2027 history](https://support.techsmith.com/hc/en-us/articles/50323066669837-Snagit-Windows-2027-Version-History), updated 2026-11-24 |
| Current Mac version | 2027.0.1, released 24 November 2026 | [S] [Mac 2027 history](https://support.techsmith.com/hc/en-us/articles/50312981707277-Snagit-Mac-2027-Version-History) |
| Naming | Since 2026.0.0 the app is called just "Snagit", without a year. Subscribers no longer need a new installer each year. | [S] [Windows 2026 history](https://support.techsmith.com/hc/en-us/articles/42674936732685-Snagit-Windows-2026-Version-History), 2026-01-14 |
| Licence | Subscription only from version 2025 onward. Older perpetual copies keep working. | [S] [Transition FAQ](https://support.techsmith.com/hc/en-us/articles/27009223314701), updated 2026-10-22 |
| Last perpetual version | Snagit 2024. Support ends 31 December 2026 without maintenance, 2 October 2027 with it. | [S] Same FAQ |
| Price, individual | EUR 39.56 per user per year, billed yearly, not transferable (price shown to a European visitor) | [S] [Pricing page](https://www.techsmith.com/Snagit-pricing.html), undated |
| Price, business | EUR 48.69 per user per year, reassignable, volume discount from 10 users | [S] [Teams store](https://www.techsmith.com/store/snagit/teams?country=US), undated |
| Price in US dollars | USD 39 individual, USD 48 business | [U] [A competitor's blog](https://www.screensnap.pro/blog/snagit-pricing), updated 2026-12-21. We could not load TechSmith's own dollar prices. |
| After a subscription ends | Access to the subscription versions stops. Captures are not deleted, but there is a limited window to export them. The app must go online at activation and then every 90 days. | [S] [Transition FAQ](https://support.techsmith.com/hc/en-us/articles/27009223314701) |
| Windows requirements | 64-bit Windows 10 22H2 or Windows 11, .NET 4.7.2, WebView2, 8 GB RAM recommended, 1.6 GB disk | [S] [System requirements](https://www.techsmith.com/snagit/system-requirements/), undated |
| macOS requirements | macOS 15, 26 or 27 | [S] Same page. The pricing page still says macOS 14 or later, so TechSmith's pages disagree. |
| Linux | Not listed as supported | [S] Same page |

Outdated claims to ignore: pages that give a one-time price of about USD 63, and pages that say Snagit 2024 support ended on 2 October 2026.

---

## 2. Snagit feature inventory

Unless a row has its own link, the source is TechSmith's [feature page](https://techsmith.com/snagit/features) (undated). All rows are [S] unless marked.

### Capture

| Feature | What it does | Source |
|---|---|---|
| All-in-One | One hotkey (Print Screen), drag an area, then choose image, video or scrolling from a small toolbar | [Capture tutorial](https://www.techsmith.com/learn/tutorials/snagit/how-to-capture-your-screen/) |
| Region, window, fullscreen | Window mode exists only on Windows | Same |
| Menu, freehand, grab text | Further selection types on the Image tab. Grab Text copies on-screen text to the clipboard. | [Image capture](https://www.techsmith.com/learn/tutorials/snagit/image-capture/) |
| Scrolling, automatic | Arrows appear on windows that Snagit can scroll. One click captures the whole area. | [Scrolling](https://www.techsmith.com/learn/tutorials/snagit/scrolling-capture/) |
| Scrolling, manual | Select an area, scroll it yourself, click Done. This is the fallback when automatic mode is not offered. | Same |
| "Panoramic" | Old name for the manual mode, renamed "Scrolling" in 2023.2.0 | [U] Search summary of the [2023 page](https://techsmith.com/learn/tutorials/snagit/whats-new-2023), page not opened |
| Multiple areas, time-lapse, printer capture | Windows only | Feature page |
| Delay, interval, schedule | Delay shows a countdown | [Image capture](https://www.techsmith.com/learn/tutorials/snagit/image-capture/) |
| Editable cursor | The cursor is stored as a separate object that can be moved or removed later | Same |
| Step Capture | Takes a screenshot at each click and builds a numbered guide. It does not record typing or shortcuts. Over 50 steps may slow it down on Windows. | [Step Capture](https://www.techsmith.com/learn/tutorials/snagit/step-capture/) |
| Quick Image Annotation | Capture, annotate and copy in one step. Marked experimental. | [2026.1.0 notes](https://support.techsmith.com/hc/en-us/articles/42674936732685-Snagit-Windows-2026-Version-History), 2026-03-13 |

### Presets

- A preset saves the current capture settings under a name, with an optional hotkey. It can add effects or save a file without opening the editor. ([Presets](https://www.techsmith.com/learn/tutorials/snagit/presets/))
- "New preset from current settings" lets users save what they have already set up, without filling in a separate form. (Same page)
- The main hotkey repeats the settings currently in the Capture window, usually those of the last capture. ([Capture tutorial](https://www.techsmith.com/learn/tutorials/snagit/how-to-capture-your-screen/))

### Video

- Region, window or fullscreen, with webcam overlay, microphone, system audio, cursor highlight, click animation and drawing on screen. ([Video tutorial](https://www.techsmith.com/learn/tutorials/snagit/how-to-capture-video/))
- Editing covers trimming, combining clips, exporting GIFs and saving single frames. TechSmith advises recordings under one hour. (Feature page, video tutorial)

### Editor

| Tool | What it does |
|---|---|
| Arrow, shape, callout, highlighter | Basic annotation. The callout has a draggable tail. ([First-image tutorial](https://www.techsmith.com/learn/tutorials/snagit/capture-edit-share-snagit-image/)) |
| Step | Each click places the next number. Double-click a number to change it. (Same) |
| Stamp | Ready-made symbols, found by category or keyword. ([Attention tools](https://www.techsmith.com/learn/tutorials/snagit/tools-to-draw-attention/)) |
| Magnify | Enlarges part of the image in place. (Same) |
| Cut Out | Removes a strip and joins the rest, with a choice of edge styles. (Same) |
| Simplify | Replaces text and detail with plain shapes. Automatic mode has a detail slider. ([Simplify](https://www.techsmith.com/learn/tutorials/snagit/simplify/)) |
| Blur, pixelate, solid cover | TechSmith warns that blur and pixelation can sometimes be reversed and advises solid shapes for secrets. ([Hide information](https://www.techsmith.com/learn/tutorials/snagit/hide-sensitive-information/)) |
| Smart Redact | Finds sensitive text and covers it. Runs locally. The user must flatten the image so covers cannot be removed. (Same) |
| Smart Move, text edit, background removal | Move detected interface parts, edit text in the image, remove a background. (Feature page) |
| Quick Styles, Favorites, Themes | Saved looks per tool, starred items in one place, and themes for a consistent team style. ([Quick Styles](https://www.techsmith.com/learn/tutorials/snagit/quick-styles-and-favorites/)) |
| Templates | Combine several captures into a comparison, process or timeline, with captions and step numbers. ([Templates](https://www.techsmith.com/learn/tutorials/snagit/image-from-template/)) |

Lesson for us: Snagit 2027.0.0 fixed a case where the Eraser did not fully remove data. ([Windows 2027 history](https://support.techsmith.com/hc/en-us/articles/50323066669837-Snagit-Windows-2027-Version-History), 2026-11-11)

### Library and tray

- The editor saves every image capture to the Library automatically. ([Library](https://www.techsmith.com/learn/tutorials/snagit/snagit-library/))
- Users can search by file name and filter by date, tag, source app or website. (Same)
- A strip of recent captures sits in the editor. Items can be pinned, and removing one from the strip does not delete the file. ([Tray](https://www.techsmith.com/learn/tutorials/snagit/recent-captures-tray/))

### Sharing

- Copy All puts the image on the clipboard. Share Link uploads it and copies the link. ([Share](https://www.techsmith.com/learn/tutorials/snagit/share/))
- Destinations include Office apps, OneDrive, SharePoint, Google Drive, Dropbox, Box, Slack, Teams, email, FTP, printer, file and any chosen program. (Same)
- Destinations that cannot take the file type are disabled. Sign-in is requested on first use. (Same)

### AI

- Video creation in the web-based Camtasia Online, with AI voice-over, needs Snagit 2027.0.0 and a Camtasia Pro trial or subscription. ([What's new](https://www.techsmith.com/learn/tutorials/snagit/whats-new/))
- Automatic captions and chapter summaries for shared videos are a paid extra. (Feature page)
- Smart Redact and text recognition are recognition features, not generative AI. [J]

---

## 3. From hotkey to shared image

No source gives a measured click count. The counts below are ours, taken from documented steps and source code. They count user actions and exclude the final paste. [J]

### Snagit, default All-in-One

Source: [capture, edit and share tutorial](https://www.techsmith.com/learn/tutorials/snagit/capture-edit-share-snagit-image/)

| # | Action | Decision |
|---|---|---|
| 1 | Press Print Screen | none |
| 2 | Drag the area | what to capture |
| 3 | Click Image Capture in the toolbar | image, video or scrolling |
| - | The editor opens and the image is saved | none |
| 4 | Click Share Link or Copy All | link or image |

**Total: 4 actions, 3 decisions.** The first shared link also needs an account sign-in. A preset can remove steps 3 and 4.

Windows 11 catch: Print Screen may open Snipping Tool instead. The documented fix is a Windows setting plus a restart. ([Hotkey page](https://www.techsmith.com/learn/tutorials/snagit/change-global-hotkey/))

### ShareX 22.5, default settings

Defaults were read from the v22.5.0 source: [hotkeys](https://github.com/ShareX/ShareX/blob/v22.5.0/ShareX/HotkeyManager.cs#L227-L231), [tasks](https://github.com/ShareX/ShareX/blob/v22.5.0/ShareX/TaskSettings.cs#L55-L59).

| # | Action | Decision |
|---|---|---|
| 1 | Press Ctrl+Print Screen. Plain Print Screen captures the full screen. | user must know which hotkey |
| 2 | Drag and release. [Quick capture is on by default](https://getsharex.com/docs/region-capture). | what to capture |
| - | The image is copied and saved, and a notification appears for about 3 seconds | none |

**Total: 2 actions, 2 decisions for a pasted image.** This beats Snagit.

A shared **link** is different. Upload is off in new installs since [19.0.1](https://getsharex.com/changelog) (2026-01-20). The user must turn on an upload task and check the destination. The after-capture list has [22 possible tasks](https://github.com/ShareX/ShareX/blob/v22.5.0/ShareX/Enums.cs). After that setup, a link needs the same 2 actions.

### What the comparison shows [J]

| | Snagit | ShareX |
|---|---|---|
| Paste an image, default settings | 4 actions | 2 actions |
| Get a link, first time | 4 actions plus sign-in | 2 actions plus setup in settings |
| Get a link, later | 4 actions | 2 actions |
| Where the user decides | After seeing the image | Before capture, in settings |
| Next action visible after capture | Yes, stays on screen | Briefly, in a notification |

Spyglass can have both: ShareX's two actions and Snagit's visible next step.

---

## 4. Complaints

### 4.1 ShareX before version 22

| Complaint | Evidence | Snagit behaviour that answers it |
|---|---|---|
| Settings are spread over many windows, each with its own search | [Issue 8846](https://github.com/ShareX/ShareX/issues/8846), 2026-09-12, open. Version 22 added search inside settings windows. We did not check whether one search now covers all of them. | Capture options sit in one window next to the Capture button |
| Settings are hard to find even for long-time users | [Hacker News comment](https://news.ycombinator.com/item?id=26125564), 2021-02-13: "config hell bloated mess"; the writer reports hunting 15 minutes for known settings | Presets save the current setup |
| Too many features for someone who needs one | [Issue 4541](https://github.com/ShareX/ShareX/issues/4541), 2019-12-26, asks for simplified modes. A [comment on 8846](https://github.com/ShareX/ShareX/issues/8846#issuecomment-5650433620) (2026-09-13) asks for an "easy mode". | All-in-One offers three choices |
| Private images uploaded by surprise | [7535](https://github.com/ShareX/ShareX/issues/7535) (2024-07-20), [6561](https://github.com/ShareX/ShareX/issues/6561) (2022-10-19, 54 reactions) | Share Link is a deliberate click |
| Edited work lost when a key closes the editor | [Issue 6707](https://github.com/ShareX/ShareX/issues/6707), 2023-01-25. Version 20 added an exit confirmation option. | Captures are saved to the Library automatically |
| Behaviour changed after an update and the user could not find the switch | [Issue 8324](https://github.com/ShareX/ShareX/issues/8324), 2026-01-13 | "Preview in Editor" is a visible toggle in the capture window |
| Scrolling capture fails on some windows | [7424](https://github.com/ShareX/ShareX/issues/7424) (2024), [8692](https://github.com/ShareX/ShareX/issues/8692) (2026-06-04). [8896](https://github.com/ShareX/ShareX/issues/8896) (2026-10-14) asks for a manual mode. | Manual scrolling as fallback |
| Print Screen opens Snipping Tool on Windows 11 | [Issue 6943](https://github.com/ShareX/ShareX/issues/6943), 2023-06-18 | Not solved: Snagit has the same problem |

**Status of the upload complaint.** Version 18.0.1 [uploaded every capture by default](https://github.com/ShareX/ShareX/blob/v18.0.1/ShareX/TaskSettings.cs#L56). Users in [issue 8420](https://github.com/ShareX/ShareX/issues/8420) disagree on how clear the first-use question was. New installs no longer upload. The issue stays open because, once upload is switched on, images go to an anonymous host without another warning.

### 4.2 ShareX 22 (October 2026 onward)

Version 22.0.0 rewrote the whole UI, and the project itself warned of lower stability. ([Changelog](https://getsharex.com/changelog), 2026-10-20) The first non-preview release was 22.2.0 on 6 November 2026. ([Releases](https://github.com/ShareX/ShareX/releases))

| Complaint | Evidence |
|---|---|
| Single-colour icons are hard to tell apart | [Issue 8952](https://github.com/ShareX/ShareX/issues/8952), 2026-11-06: 91 comments, 82 reactions. One [comment](https://github.com/ShareX/ShareX/issues/8952#issuecomment-6689084626) shows more than 40 near-identical icons. |
| Too much padding, menus fill the screen | [Comment](https://github.com/ShareX/ShareX/issues/8952#issuecomment-6688460773) in 8952, and [8957](https://github.com/ShareX/ShareX/issues/8957) |
| Slower: about half a second before the region picker appears | [Issue 8956](https://github.com/ShareX/ShareX/issues/8956), 2026-11-06. 22.5.0 made this about twice as fast. Some users still complained in December. |
| Higher memory use | One user reports [30 MB before, 200 MB after](https://github.com/ShareX/ShareX/issues/8952#issuecomment-6695704175). [U] Single report. |
| Features missing after the rewrite | [Parity list 9258](https://github.com/ShareX/ShareX/issues/9258), 2026-11-15 |
| Three updates in three days | [Issue 9044](https://github.com/ShareX/ShareX/issues/9044), 2026-11-08 |

Project response: legacy icons, a compact mode, and a separate [ShareX Classic](https://github.com/ShareX/ShareX-Classic) that keeps the version 21 interface (21.1.1, 2026-11-26).

Not everyone disliked it. One [Hacker News user](https://news.ycombinator.com/item?id=50221185) (2026-10-24) found the new UI "super easy". GitHub threads attract unhappy users, so they do not measure overall opinion. [J]

What ShareX 22 already improved, so we should not claim these as unique: a first-run screen, a recording bar shown before recording, a goal-based after-capture window, settings search, a customisable toolbar, and local text recognition. ([Changelog](https://getsharex.com/changelog)) The first-run screen covers language, theme, colour, icons, spacing and start with Windows. It does not teach capture. ([Source](https://github.com/ShareX/ShareX/blob/v22.5.0/ShareX/Presentation/StartScreen/StartScreenViewModel.cs))

### 4.3 Snagit complaints to avoid

| Complaint | Evidence |
|---|---|
| Bloated and gets in the way; the writer chose not to renew | [Hacker News](https://news.ycombinator.com/item?id=50425751), 2026-11-09. The writer is launching a competing tool. |
| Price | [Hacker News](https://news.ycombinator.com/item?id=50427138), 2026-11-09, a frequent user |
| Move from purchase to subscription | [Trustpilot page 8](https://www.trustpilot.com/review/www.techsmith.com?page=8), 2026-05-01. The review does not name the product. |
| Repeated crashes | Same Trustpilot page, 2026-07-03. The [2026 release notes](https://support.techsmith.com/hc/en-us/articles/42674936732685-Snagit-Windows-2026-Version-History) also list many crash fixes, including at start-up and during capture. |
| Licence handling and constant network connections | [SnapFiles review](https://www.snapfiles.com/userreviews/103166/snagit.html), 2022-09-26. Old. |
| Slow start of capture, start-up failures, heavy resource use | [U] Search summaries of [G2](https://www.g2.com/products/Snagit/reviews) and [Capterra](https://capterra.com/p/209649/Snagit/reviews/). Both blocked page access, so dates and wording are unchecked. |

Overall ratings are high: the same search summary gives 4.7 on G2 from about 5,900 reviews. [U] The complaints above are a minority view.

One useful signal: Snagit 2027.0.0 **removed** its in-product tours from first launch. A sample image that shows the tools opens instead. ([2027 history](https://support.techsmith.com/hc/en-us/articles/50323066669837-Snagit-Windows-2027-Version-History)) TechSmith gives no reason.

---

## 5. Ideas from other tools

| Tool | Idea worth adapting | Source |
|---|---|---|
| CleanShot X (Mac) | A small overlay after each capture with annotate, copy, save and drag-out. Users can set its position, size and auto-close, and restore a closed one. | [Features](https://cleanshot.com/features), undated |
| CleanShot X | One shortcut for all modes that remembers the last selection. Captures can be pinned above other windows. | Same |
| Flameshot | Annotate directly on the frozen screen, with one-letter tool keys. Image upload is disabled unless enabled when the program is built. | [Readme](https://github.com/flameshot-org/flameshot). Latest release 15.0.0, 2026-11-07. |
| Greenshot | Space switches between region and window during capture. Shift+Print repeats the last region. Arrow keys move the cursor by one pixel. | [Help](https://getgreenshot.org/help/). [U] Written for 1.2.10, which is old. |
| Snipping Tool (Windows 11) | Copies to the clipboard and saves automatically. Quick markup annotates before capture. Text recognition can copy a table. Quick redact hides email addresses and phone numbers. | [Microsoft support](https://support.microsoft.com/instantanswers/671b2932-1274-452a-905b-f7ed3c7d8818), undated |

Snipping Tool is the real baseline. It is free, already installed, needs no setup, and covers copy, save, basic markup and text recognition. Spyglass must be at least as easy on first use. [J]

---

## 6. UX rules for Spyglass

These rules are our judgement. The numbers are proposed targets, not measured values from other products. Each rule has a test.

| # | Rule | Test | Based on |
|---|---|---|---|
| 1 | **The first capture works with zero configuration.** No account, no wizard, no required choice. | On a clean Windows 11 machine, a new user has a pasted region capture within 60 seconds of first launch, without opening settings. | Sections 3, 5 |
| 2 | **Two actions from hotkey to paste-ready.** Press, drag, done. | Script it: one hotkey and one drag leave an image on the clipboard. | ShareX defaults |
| 3 | **The hotkey works, or the app says why.** Detect that Windows or another app holds Print Screen. Offer a one-click fix or another key. | With the Windows Print Screen option on, first launch shows the conflict. After the fix, the key works or the app states that a restart is needed. | Section 3, issue 6943 |
| 4 | **One hotkey reaches all modes.** Region, window, full screen, scrolling, text and video can be switched inside the overlay. | Every mode is reachable from the main hotkey with one key or click. Each control has a visible text label or tooltip. | All-in-One, CleanShot X |
| 5 | **Show the next step after every capture.** A small panel offers Copy, Edit, Save, Share and Pin. It does not take keyboard focus. | The panel appears within 300 ms. Typing in the previous app continues without interruption. A closed panel can be reopened. | Section 3, CleanShot X |
| 6 | **Nothing leaves the computer without a clear action.** Upload is off by default. The first upload names the destination and who can see the file. | On default settings, a network monitor shows no capture data sent. The first upload always asks. | Issues 6561, 7535, 8420 |
| 7 | **No capture or edit is ever lost.** Save each capture at once and keep edits as they are made. | Kill the process during an edit. After restart, the capture and all but the last 5 seconds of edits are there. No single key discards work. | Issue 6707, Snagit Library |
| 8 | **One settings window with one search.** Results show the setting itself and open the right page. | Every setting is found by its label and at least one everyday synonym. No second settings window exists. | Issue 8846 |
| 9 | **Simple first, power on request.** Basic settings fit on one page. Advanced options sit behind one clearly named switch. | The basic page has at most 12 settings. Turning Advanced on or off never changes behaviour. | Issues 4541, 8846 |
| 10 | **Save what I just did.** Any capture can become a preset with a name and optional hotkey. | From the panel, a preset is made in 3 actions or fewer, and it repeats mode, destination and effects. | Snagit presets |
| 11 | **Icons differ by shape and colour, and main actions have text.** Offer a compact layout from the first release. | In a user test, 9 of 10 people find a named tool within 5 seconds. Main menus fit on a 1080p screen at 150% scaling. | Issues 8952, 8957 |
| 12 | **Capture feels instant and the app stays small.** | Overlay visible within 100 ms (95th percentile) with the app running. Idle memory under 60 MB. Installer under 50 MB. Checked in every build. | Issue 8956, Snagit size |
| 13 | **Redaction is permanent on export.** Default to solid cover. Label blur as not safe for secrets. | Exported and copied images contain no original pixels, layers or metadata from the covered area. | Snagit redaction advice and Eraser fix |
| 14 | **Scrolling capture has a manual fallback.** If automatic scrolling fails, keep what was captured and offer to continue by hand. | On a window that does not scroll automatically, the user still gets an image without starting over. | Issues 7424, 8896 |
| 15 | **Updates never surprise.** Do not change defaults, layout or hotkeys silently. Keep stable updates infrequent. | After an upgrade, all settings and hotkeys match the previous version. At most one stable update prompt per 14 days, except security fixes. | Issues 8324, 8952, 9044 |

Priority for the first version: rules 1, 2, 3, 5, 6 and 7. They decide the first five minutes. Rules 11 and 12 must be set early because they are costly to add later.

Open design choice: Snagit opens a full editor after capture, while ShareX shows only a brief notification. Rule 5 takes the middle route with a panel. Test this with users before building it in full.

---

## 7. Gaps and limits

- **Reddit** refused access and gave no usable search results. No Reddit thread is cited.
- **G2 and Capterra** blocked page access. Points from them come from search summaries.
- **No hands-on test** was done. Neither program was installed. Click counts come from documentation and source code.
- **US dollar prices** come from a competitor's site, not from TechSmith.
- **No performance figures** for Snagit were found, only user impressions.
- **Dates are missing** on most TechSmith tutorial and feature pages. They may lag behind version 2027.
- **Complaint sources are biased.** GitHub issues over-represent experienced and unhappy users. We found little direct evidence from beginners, so rules 1, 9 and 11 most need user testing.
- **ShareX 22 changes quickly.** Check section 4.2 again before using it in public comparisons.
