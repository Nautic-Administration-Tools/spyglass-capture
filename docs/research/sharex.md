# ShareX: feature and architecture inventory

Source: `reference/ShareX`, commit `9a806cad31da045b8d474f406a2ddc20280a86df` (30 Nov 2026, "Update FFmpeg to 9.1"). All paths below are relative to that folder.

Method: static reading and scripted counting only. Nothing was built or run. The clone is shallow (one commit), so there is no history evidence. ShareX is GPL-3.0. This document describes behaviour and structure in our own words. Do not translate its code into Spyglass unless Spyglass is also GPL-compatible.

Unmarked statements were read in source. **[Inferred]** marks a conclusion that the source does not state directly.

## 0. Headlines

- Version 22.5.0, .NET 11, x64 and ARM64. 18 projects, 1,483 C# files, about 325,000 C# lines.
- The UI is Avalonia throughout. No project uses WinForms or WPF. `ShareX/Forms/MainForm.cs` is only a hotkey and tray host, despite its name.
- Avalonia did not make it portable. The main app and most libraries target `net11.0-windows`, with 295 native import declarations.
- The "new" projects are all wired into the main app. The one exception is `ShareX.ImageEditor.App`, a thin standalone host.
- There are four overlapping image-editing surfaces, two recorders, two image-effect libraries and two rulers.
- About 737 persisted settings, 79 settings pages, 89 window definitions, 39 tools and 85 hotkey actions.
- There is no automated test project in the tree. There are only scripts that check translations and accent contrast.

## 1. Version and project map

`Directory.build.props` sets the version. `Directory.Packages.props` pins packages. Main ones: Avalonia 12.2, SkiaSharp 3.119, Vortice (Direct3D, Media Foundation) 3.8, ONNX Runtime DirectML 1.24, Microsoft.Data.Sqlite 11, FluentFTP 55, SSH.NET, ZXing.Net, Newtonsoft.Json.

Line counts are all `.cs` lines, including blanks, licence headers and generated `*.Designer.cs`. AXAML (UI markup) is separate.

| Project | Purpose | Files | C# lines | of which Designer | AXAML | Status |
|---|---|---:|---:|---:|---:|---|
| `ShareX` | Application: hotkeys, tray, main window, task pipeline, settings UI | 140 | 42,999 | 5,890 | 6,547 | Main executable |
| `ShareX.ImageEditor` | Annotation editor, 230 effects, beautifier; also embedded in region capture | 439 | 80,781 | 2,529 | 4,340 | Wired in |
| `ShareX.PhotoEditor` | Layered, Photoshop-style editor | 124 | 38,618 | 7,254 | 632 | Wired in, badged "New" |
| `ShareX.Tools` | The utility windows (OCR, pin, rulers, video tools and more) | 155 | 38,204 | 6,202 | 5,545 | Wired in |
| `ShareX.HelpersLib` | Win32 interop, settings base, name parser, input, clipboard, updater | 180 | 37,737 | 1,572 | 739 | Wired in, used almost everywhere |
| `ShareX.UploadersLib` | Upload services, OAuth, custom uploaders, destination settings | 185 | 27,145 | 1,098 | 675 | Wired in |
| `ShareX.PixelEditor` | Pixel-art and sprite animation editor | 50 | 19,295 | 3,014 | 0 | Wired in, badged "New" |
| `ShareX.ScreenCaptureLib` | Screenshots, region selector, scrolling capture, FFmpeg recorder | 36 | 11,038 | 540 | 1,184 | Wired in |
| `ShareX.HistoryLib` | History, image history, statistics | 23 | 7,237 | 1,000 | 1,456 | Wired in |
| `ShareX.ImageEffectsLib` | Older 51-effect library, presets, `.sxie` packages | 69 | 7,132 | 727 | 219 | Wired in; used by the after-capture effects step |
| `ShareX.Avalonia` | Shared controls, theme, dialogs, screen colour picker | 20 | 4,538 | 198 | 1,894 | Shared UI base |
| `ShareX.ScreenRecordingLib` | Native recorder: Windows Graphics Capture, WASAPI, Media Foundation | 31 | 4,228 | 0 | 0 | Wired in and the default |
| `ShareX.Icons` | Modern and Legacy icon packs | 15 | 2,074 | 0 | 0 | Shared |
| `ShareX.OCR` | Offline PaddleOCR through ONNX | 7 | 1,304 | 0 | 0 | Wired in through `ShareX.Tools` |
| `ShareX.Setup` | Build packaging: Inno Setup, Microsoft Store, WinGet, Steam | 1 | 426 | 0 | 0 | Build tool |
| `ShareX.Steam` | Steam launcher | 5 | 592 | 0 | 0 | Steam build only |
| `ShareX.ImageEditor.App` | Standalone host for the image editor | 2 | 169 | 0 | 19 | **Not referenced by the main app** |
| `ShareX.NativeMessagingHost` | Bridge for the browser extension | 1 | 71 | 0 | 0 | Separate executable, shipped |

### Dependencies

```
Icons (net11.0) <- Avalonia (net11.0) <- ImageEditor (net11.0)
                                      <- HelpersLib (net11.0-windows)
HelpersLib <- HistoryLib, UploadersLib, ImageEffectsLib, ScreenRecordingLib,
              NativeMessagingHost, Setup
ImageEditor + HelpersLib <- ScreenCaptureLib, PhotoEditor <- PixelEditor
OCR (net11.0) + HelpersLib <- Tools
ShareX (net11.0-windows10.0.22621.0) <- all runtime libraries above
```

Only `Icons`, `Avalonia`, `ImageEditor`, `ImageEditor.App` and `OCR` target plain `net11.0`. `ImageEditor` has Windows, Linux and macOS desktop-wallpaper services (`ShareX.ImageEditor/Integration/`). It is the only part with visible cross-platform intent. `OCR` still depends on the DirectML package, which is Windows-specific **[Inferred from the package]**.

### How complete are the newer projects?

| Project | Entry from main app | Assessment |
|---|---|---|
| ImageEditor | Hotkey, menu, after-capture task, region capture overlay | Complete. Two effects (3D rotate, 3D box) are commented out because of a SkiaSharp bug. A few UI TODOs remain. |
| PhotoEditor | Hotkey, menu, after-capture task, history menu, Explorer menu | Substantial, not a stub. 71 tool ids, all created in `Tools/ToolRegistry.cs`. |
| PixelEditor | Hotkey and menu only; no after-capture task | Substantial. 24 tools, layers, timeline, tilemaps, crash recovery. Outside a capture product's scope. |
| ScreenRecordingLib | `ShareX/ScreenRecordManager.cs` | Complete enough to be the default. Writes MP4 and GIF only. |
| OCR | `ShareX.Tools/Tools/OCR/OCRHelper.cs` | Complete. Replaces Windows OCR; no Windows OCR call remains. |

Maturity at runtime was not tested. No `NotImplementedException` was found in the PhotoEditor or PixelEditor feature code.

### Key files

| Area | Path |
|---|---|
| Startup | `ShareX/Program.cs`, `ShareX/Infrastructure/` |
| Action dispatcher | `ShareX/TaskHelpers.cs` (2,983 lines), method `ExecuteJob` |
| Pipeline worker | `ShareX/WorkerTask.cs` (1,247 lines) |
| Queue and completion | `ShareX/TaskManager.cs` |
| Task entry points | `ShareX/UploadManager.cs` |
| All task/action enums | `ShareX/Enums.cs` |
| Per-workflow settings | `ShareX/TaskSettings.cs` |
| Application settings | `ShareX/ApplicationConfig.cs`, `ShareX/SettingManager.cs` |
| Menus | `ShareX/Presentation/MainWindow/MainMenuBuilder.cs` |
| Region selector | `ShareX.ScreenCaptureLib/Presentation/RegionCapture/RegionCaptureWindow.axaml.cs` (2,644 lines) |
| Uploader discovery | `ShareX.UploadersLib/UploaderFactory.cs` |

## 2. Feature inventory

### 2.1 Capture modes

Classes are in `ShareX/CaptureHelpers/`, with pixel capture in `ShareX.ScreenCaptureLib/Screenshot.cs`.

- **Full screen**: the whole virtual desktop.
- **Active monitor**, or a chosen monitor from the menu.
- **Active window**, or a chosen window from the menu.
- **Custom window**: finds a window by a preset title.
- **Region**: freezes the screen, then lets the user select and annotate (2.2).
- **Region (transparent)**: selects over the live desktop and captures after selection.
- **Custom region**: preset coordinates.
- **Last region**: repeats the last selection, including multi-region masks.
- **Scrolling capture**: scrolls a window and stitches the frames.
- **Auto capture**: repeats a capture at an interval (default 60 seconds) and can wait for uploads.

Options: cursor, delay (menu offers 0-5 seconds, optionally for the next capture only), window transparency and shadow, client area only, hide taskbar, hide desktop icons, and HDR colour correction.

Scrolling capture has four scroll methods: wheel, down arrow, page down, and a scroll message. It stops when two frames match or the scrollbar reports the bottom. It stitches by comparing pixel rows exactly, ignoring side margins and optionally a fixed bottom edge. It reports success, partial success or failure. Animated or lazily loaded pages probably stitch badly **[Inferred]**.

### 2.2 Region selector

- Works on a frozen screenshot, either all monitors or only the active one.
- Hover detection for windows and child controls. It walks Win32 window handles. It does not use UI Automation, so controls inside browsers and modern apps are probably not detected **[Inferred]**.
- Default "quick capture": releasing the mouse completes the capture. Turned off, the selection can be moved and resized with handles first.
- Multi-region mode combines several regions. It disables quick capture.
- Shapes: rectangle (default), ellipse and freehand. The last two are hidden until enabled in toolbar customisation.
- Annotation tools are embedded in the overlay. Crop and cut-out are excluded. An advanced setting can disable annotation.
- Magnifier (circle or square), centre crosshair, optional screen-wide crosshair, coordinate and colour readout with a custom text format, and background dimming.

| Input | Effect |
|---|---|
| Drag / click | Select an area / select the hovered window or control |
| Shift while dragging | Constrain to a square |
| Ctrl while dragging | Move the selection being drawn |
| Double-click in a region, Enter | Complete |
| Space | Capture everything |
| Backquote | Capture the active monitor |
| Arrow keys (with Shift) | Move the pointer 1 px (10 px) |
| Delete | Clear the selection or the last region |
| Tab | Region tool |
| Ctrl+H | Hide or show the toolbar |
| Mouse wheel (with Ctrl) | Resize the magnifier (zoom it), or the reverse by setting |
| Right, middle, X1, X2 click | Configurable; 9 possible actions |
| Esc | Cancel |

### 2.3 Recording and GIF

`ShareX/ScreenRecordManager.cs` controls two independent recorders.

| | Native (default) | FFmpeg |
|---|---|---|
| Location | `ShareX.ScreenRecordingLib/` | `ShareX.ScreenCaptureLib/ScreenRecording/` |
| Capture | Windows Graphics Capture | `ddagrab`, `gdigrab`, DirectShow devices |
| Output | MP4 (H.264, falling back to HEVC for large or fast captures, AAC audio) and GIF | 14 video choices (x264, x265, VP8, VP9, Xvid, NVENC, AMF, Quick Sync, GIF, WebP, APNG) and 4 audio codecs |
| Audio | System sound and microphone, separate device and gain | One selected audio device |
| Webcam overlay | Yes: rectangle or circle, four corners, size and margin | No |
| Pause | In process | Records segments and joins them |
| HDR tone mapping | Optional | Not found |

Start modes: region, active window, custom region, last region. Each exists for both video and GIF. Also: pause, stop, abort, restart, countdown, fixed duration, cursor, click highlighter, timer, and a setup bar before recording. Defaults: 30 fps video, 15 fps GIF, 10 Mbit/s.

By default the native recorder requires a hardware encoder. A machine without one fails instead of using a slower encoder, unless the user turns that setting off.

Recordings enter the pipeline as file jobs. Image-only steps such as effects do not apply to them.

### 2.4 After-capture tasks

23 flags in `AfterCaptureTasks`. The default is copy image and save image. **Upload is off by default.**

1. Show quick task menu
2. Show after-capture window
3. Beautify image
4. Add image effects
5. Annotate image
6. Open in photo editor
7. Copy image to clipboard
8. Pin to screen
9. Print
10. Save image to file
11. Save image with a dialog
12. Save thumbnail
13. Perform actions (external programs)
14. Copy file to clipboard
15. Copy file path
16. Copy folder path
17. Show in Explorer
18. Analyse image (AI)
19. Scan QR code
20. OCR
21. Show before-upload window
22. Upload image
23. Delete local file

They run in a fixed order. Users cannot reorder them. Steps 14-16 are mutually exclusive in code, although the menu shows independent checkboxes.

The newer after-capture window improves this. `Presentation/AfterCapture/AfterCaptureGoals.cs` asks what should end up on the clipboard and derives the needed flags. This goal-based model is a good starting point for Spyglass.

"Actions" run an external program with `$input` and `$output` placeholders, an extension filter, and an optional replacement output file.

### 2.5 After-upload tasks

Six flags: after-upload window, shorten URL, share URL, copy URL (default), open URL, show QR code. Extra settings cover regex URL replacement, forced HTTPS, automatic shortening above a length, early URL copy for predictable hosts, and custom clipboard, notification and open-URL formats.

The completion notification has 12 possible actions, assignable to left, middle and right click and to buttons.

### 2.6 Image editor and annotation

`ShareX.ImageEditor/Core/Editor/EditorTool.cs` lists 21 tools: select, rectangle, ellipse, line, arrow, freehand, text, speech balloon, step (numbered), image, clone, emoji, cursor, highlight, smart eraser, blur, pixelate, magnify, spotlight, crop, cut-out.

Also: undo history, a customisable toolbar, canvas resize and auto-expand, recent files, favourite effects, a background "beautifier" (margin, padding, corners, shadow, gradient, wallpaper or image), and copy, save, upload, pin and print callbacks. No editable annotation project format was found in this editor; edits are flattened on export **[Inferred: no project extension found]**.

**PhotoEditor**: layers, groups, adjustment, fill, text, shape and smart-object layers, blend modes, masks, layer styles, paths, artboards, retouching and content-aware tools. Project format `.sxpe` is a ZIP with JSON and PNG layers. Reads and writes PNG, JPEG, WebP, BMP, GIF and TIFF. Reads ICO and HEIF. No PSD support.

**PixelEditor**: frames, tags, slices, palettes, tilemaps, sprite sheets. Project format `.sxpixel`.

### 2.7 Image effects

There are two separate systems.

| System | Effects | Breakdown | Used by |
|---|---:|---|---|
| `ShareX.ImageEffectsLib` | 51 | 18 filters, 15 adjustments, 10 manipulations, 8 drawings | Presets, the after-capture effects step, the Image effects tool, `.sxie` files |
| `ShareX.ImageEditor` | 230 | 149 filters, 33 manipulations, 32 adjustments, 16 drawings | Image editor and Photo editor |

The 230 are concrete classes discovered by reflection. Many are novelties, for example "Minecraft grass", "blood splash" and about 20 decorative borders. Presets can apply automatically, at random, or only to region captures. The newer effects cannot be used in after-capture presets **[Inferred from separate base types]**.

### 2.8 Upload destinations

71 built-in services plus five custom-uploader slots. `UploaderFactory` discovers services by reflection. Counts exclude "Custom" and the "File uploader" redirect.

| Category | Count | Services |
|---|---:|---|
| Image | 6 | Imgur (default), ImageShack, Flickr, Photobucket, Chevereto, vgy.me |
| Text | 10 | Pastebin (default), Paste2, Slexy, Paste.ee, GitHub Gist, uPaste, Hastebin, OneTimeSecret, Pastie, PrivateBin |
| File | 30 | Dropbox (default), FTP/FTPS/SFTP, OneDrive, Google Drive, puush, Box, MEGA, Amazon S3, Google Cloud Storage, Azure Storage, Backblaze B2, ownCloud/Nextcloud, Immich, MediaFire, Pushbullet, SendSpace, Hostr, Lambda, img.fish, Pomf, Uguu, Seafile, Streamable, s-ul, LobFile, transfer.sh, Plik, YouTube, shared folder, email |
| URL shortener | 13 | bit.ly (default), is.gd, v.gd, TinyURL, turl.ca, YOURLS, qr.net, vurl, 2.gp, Polr, Firebase Dynamic Links, Kutt, Zero Width Shortener |
| URL sharing | 12 | Email (default), Facebook, Reddit, Pinterest, Tumblr, LinkedIn, StumbleUpon, Delicious, VK, Pushbullet, Google Lens, Bing Visual Search |

- Some listed services appear to have closed, such as StumbleUpon, Delicious and Firebase Dynamic Links **[Not verified in source; check each before supporting it]**.
- 11 uploader files are present but nothing in the tree instantiates them: Copy, DropIO, FileBin, FileSonic, ShareCX, ImageBin, Img1, Immio, UploadScreenshot, Pastebin.ca and nl.cm.
- Extension filters can send file types to a specific uploader.
- Failed uploads retry once by default. Uploads warn above 100 MB and above 10 files.
- S3 supports multipart upload and S3-compatible endpoints. OAuth uses a loopback listener for some services.
- Service API keys in `APIKeys/APIKeys.cs` are blank in the repository. Official builds must supply them separately **[Inferred]**. Spyglass must register its own.

### 2.9 Custom uploader format (`.sxcu`)

A JSON file defined by `ShareX.UploadersLib/CustomUploader/CustomUploaderItem.cs`, with 15 properties:

`Version`, `Name`, `DestinationType`, `RequestMethod`, `RequestURL`, `Parameters`, `Headers`, `Body`, `Arguments`, `FileFormName`, `Data`, `URL`, `ThumbnailURL`, `DeletionURL`, `ErrorMessage`.

- `DestinationType` is a combination of image, text, file, URL shortener and URL sharing.
- Methods: GET, POST, PUT, PATCH, DELETE. The default is POST.
- Bodies: none, multipart form, URL-encoded form, JSON, XML, binary.
- Expressions look like `{name:argument|argument}`, can nest, and use a backslash to escape.
- 13 functions: `base64`, `filename`, `header`, `input`, `inputbox` (alias `prompt`), `json`, `outputbox`, `random`, `regex`, `response`, `responseurl`, `select`, `xml`.
- Request fields also accept the `%` naming tokens. Reading a random line from a file is blocked here, because the file may be untrusted.
- An empty `URL` means the whole response body is the URL.
- Files with a version of 12.3.1 or older are rejected. Versions up to 13.7.1 are migrated from the old `$...$` syntax.

This is a small, declarative format. Spyglass can write its own parser for it from this description.

### 2.10 Tools

The Tools menu has 39 entries in five groups.

- **Screen (6)**: colour picker, screen colour picker, ruler, classic ruler, mouse highlighter, pin to screen.
- **Images (15)**: background remover, icon converter, beautifier, combiner, comparer, converter, image editor, effects, resizer, splitter, thumbnailer, photo editor, pixel editor, viewer, watermark.
- **Video (6)**: GIF maker, GIF trimmer, video converter, video player, video thumbnailer, video trimmer.
- **Data (7)**: AI image analysis, hash checker, folder indexer, metadata (view and strip), OCR, QR code, remote storage browser (S3, FTP, SFTP).
- **System (5)**: borderless window, clipboard viewer, inspect window, monitor test, network monitor.

AI analysis supports OpenAI, an older OpenAI API form, Gemini and OpenRouter, with the user's own key. OpenAI accepts a custom URL. The background remover needs a model the user supplies; no model for it is in the repository.

### 2.11 OCR

Fully offline. Two PP-OCRv6 "small" ONNX models ship in the repository: detection 9.9 MB and recognition 21.2 MB. Medium models are preferred when the user adds them. The models are multilingual, so there is no language selector. This code uses default ONNX session options and does not request the GPU provider.

OCR is available as a tool, a hotkey, an after-capture task, and an optional background step that makes history searchable by text. The last one is off by default.

### 2.12 History

- SQLite file `History.db`, one `History` table with 11 columns. Tags are JSON text inside a column. No index and no schema version were found.
- An old `History.json` is migrated once. XML and mock managers remain in the code but nothing instantiates them.
- The whole table is loaded and filtered in memory. Large histories could be slow **[Inferred]**.
- Two separate windows: a list ("History") and a thumbnail grid ("Image history"), each with its own settings. There is also a statistics window.
- Search, date, type and host filters, favourites, tags, window title and process name, folder import, edit, and delete with or without the file.
- Copy formats cover URL, HTML, BBCode, Markdown and paths.

### 2.13 Hotkeys, workflows and task settings

85 assignable actions (`HotkeyType`, excluding None):

| Group | Actions |
|---|---:|
| Tools | 45 |
| Screen capture | 12 |
| Screen recording | 11 |
| Upload | 9 |
| Other | 8 |

| Default hotkey | Action |
|---|---|
| Ctrl+Print Screen | Region |
| Print Screen | Full screen |
| Alt+Print Screen | Active window |
| Shift+Print Screen | Record video |
| Ctrl+Shift+Print Screen | Record GIF |

A "workflow" is a hotkey entry with its own copy of `TaskSettings`. Each settings group either inherits the defaults or overrides them as a whole group. There are 10 such inherit switches, plus separate override switches for FTP account, custom uploader and screenshots folder. Overriding one value in a group therefore stops the group from following later changes to the defaults.

Quick tasks are a separate concept: 8 named presets, shown in a pop-up after capture. An actions toolbar (floating buttons) is another way to start the same actions.

### 2.14 Command line

Parsed in `ShareX/ShareXCLIManager.cs` and `ShareX/Infrastructure/`. A second instance forwards its arguments to the first through a named pipe.

| Argument | Effect |
|---|---|
| `<file>` or `<url>` | Upload, or download then upload |
| `-<ActionName> [file]` | Run any of the 85 actions, for example `-RectangleRegion`. Only some actions use the file. |
| `-workflow "name"` | Run a configured workflow by name |
| `-task "name"` | Use a workflow's settings for the listed files |
| `-CustomUploader file.sxcu` | Import an uploader |
| `-ImageEffect file.sxie` | Import an effect preset |
| `-NativeMessagingInput file.json` | Internal; browser extension |
| `-silent`, `-s` | Start hidden |
| `-multi`, `-m` | Allow another instance |
| `-portable`, `-p` | Store data next to the program |
| `-sandbox` | Do not load or save settings |
| `-NoHotkeys` | Hides the failed-hotkey warning. Despite the name, this path still registers hotkeys. |
| `-AutoClose` | Exit when tasks finish |
| `-uninstall` | Steam build only |

It has no output or exit-code contract for scripts **[Inferred]**.

### 2.15 Watch folders

Configured per task profile: folder, filter, include subfolders, and move to the screenshots folder. The watcher reacts to created files only, waits until the size is stable, and suppresses duplicate events for one second. Files renamed into the folder may be missed **[Inferred]**.

### 2.16 Naming patterns

37 `%` tokens in `ShareX.HelpersLib/NameParser/CodeMenuEntryFilename.cs`:

- Window: `%t` title, `%pn` process.
- Date and time: `%y %yy %mo %mon %mon2 %w %w2 %wy %d %h %mi %s %ms %pm %unix`.
- Counter: `%i %ia %iAa %ib %ix`.
- Random: `%rn %ra %rna %rx %guid %radjective %ranimal %remoji %rf`.
- Image: `%width %height`. Computer: `%un %uln %cn`. New line: `%n`.

Some accept a count, such as `%ra{10}`. The default file name is ten random characters and the default subfolder is `%y-%mo`. Random names are good for public URLs but poor for finding local files. Spyglass should default to date and application name.

### 2.17 Browser extension and native messaging

Chrome and Firefox manifests are in `ShareX/host-manifest-*.json`. The extension itself is not in this repository. The host reads one JSON message, writes it to a temporary file and starts ShareX with that path. Messages contain an action, URL and text. Actions: upload image, video, audio or text, and shorten URL.

### 2.18 Shell integration

All through per-user registry keys and shortcuts (`ShareX/IntegrationHelpers.cs`, `ShareX/StartupManager.cs`, `ShareX.Setup/InnoSetup/`):

- Explorer menu: upload file, upload folder, edit image, edit in Photo editor.
- `.sxcu` and `.sxie` file associations, repaired at each non-portable start.
- Send To shortcut, desktop shortcut, startup shortcut (a StartupTask in the Store build).
- The installer can stop Print Screen from opening the Windows Snipping Tool.
- Distribution as Inno Setup installer, portable, Microsoft Store, Steam and WinGet.

### 2.19 Settings storage

Default folder: `Documents\ShareX`. Alternatives: portable mode, `PersonalPath.cfg`, or a registry policy.

| File | Contents |
|---|---|
| `ApplicationConfig.json` | Application settings and default task settings |
| `HotkeysConfig.json` | Hotkeys and a full settings copy per customised workflow |
| `UploadersConfig.json` | Accounts and custom uploaders; can be per machine |
| `History.db` | SQLite history |
| `PhotoEditor.json`, `PixelEditor.json` | Editor preferences |
| `Backup\`, `Logs\` | Last and weekly backups; monthly logs |
| `.sxb` | Export: a ZIP of the settings and history |

Saving is careful: write to a temporary file, verify the JSON, replace, and keep backups. Loading falls back to the temporary file and then to backups. Administrators can disable uploads, updates and logging through registry values.

**Secrets**:

- Fields marked for encryption use Windows DPAPI, but only `UploadersConfig` turns this on when saving.
- AI API keys are marked for encryption but live in the other two files, so they are written as plain text.
- The proxy password is not marked and is also plain text.
- `.sxb` exports write uploader credentials as plain text. This is probably so that they can move between machines **[Inferred]**.

Spyglass should keep all secrets in the operating system's credential store.

## 3. The pipeline

```
Win32 hotkey message
  ShareX.HelpersLib/Input/WindowsHotkeyHost.cs
  -> ShareX/HotkeyManager.cs                 find the workflow
  -> ShareX/Forms/MainForm.cs                HandleHotkeys
  -> ShareX/TaskHelpers.cs                   ExecuteJob: merge defaults, switch on action
  -> ShareX/CaptureHelpers/CaptureBase.cs    delay, hide UI, capture, sound
       CaptureRegion.cs -> ScreenCaptureLib/Screenshot.cs (freeze screen)
                        -> RegionCaptureIntegration / RegionCaptureWindow
  -> ShareX/UploadManager.cs                 RunImageTask: quick menu, after-capture window
  -> ShareX/WorkerTask.cs                    CreateImageUploaderTask
  -> ShareX/TaskManager.cs                   queue; optional concurrency limit
  -> ShareX/WorkerTask.cs                    ThreadDoWork on a worker thread
       DoAfterCaptureJobs  beautify, effects, edit, copy, pin, print, encode, save
       DoFileJobs          external actions, copy file/path, Explorer, AI, QR
       DoOCR
       DoUploadJob         size warning, before-upload window, retries
         CheckUploadFilters -> UploaderFactory service -> uploader
       delete local file (if selected)
       DoAfterUploadJobs   regex, HTTPS, shorten, share, copy, open, QR
  -> ShareX/TaskManager.cs                   history, recent list, sound, notification
```

Menus, tray clicks, the actions toolbar and the command line also reach `ExecuteJob`. Some menu items call the capture class directly instead.

Other inputs join later:

- Files, clipboard, drag and drop, and watch folders: `UploadManager` creates file, text or data tasks.
- URLs and most browser messages: a download-and-upload task.
- Recordings: `ScreenRecordManager` creates a file job.

Design observations for Spyglass:

- The task types, flags and ordering are a sound feature model.
- `TaskHelpers` and `WorkerTask` mix domain logic with windows and clipboard calls. Editing windows open from inside the worker and block it.
- A capture is held in memory while an editor is open. Unless saving came first, a crash can lose it **[Inferred]**. Spyglass should save a recoverable copy immediately.
- A Rust design should model this as an explicit list of typed steps, with UI and platform code behind traits.

## 4. Windows-only APIs and porting

295 `DllImport`/`LibraryImport` declarations: HelpersLib 189, Tools 29, main app 20, ScreenCaptureLib 15, ScreenRecordingLib 14, ImageEditor 12, Avalonia 11, Steam 5. The largest libraries are user32 (155), gdi32 (37) and kernel32 (21). COM interfaces and Vortice bindings are extra.

The port columns below are design guidance, not ShareX source facts **[Inferred]**.

| Area | Windows API in ShareX | Linux | macOS |
|---|---|---|---|
| Screenshot | GDI BitBlt from the desktop | X11 direct; Wayland needs the screenshot portal | ScreenCaptureKit and screen-recording permission |
| HDR screenshot | DXGI Desktop Duplication, optional | Depends on compositor | ScreenCaptureKit |
| Transparent window | Captures over white and black backgrounds, DWM | Not generally possible on Wayland | Native per-window capture |
| Region overlay | Topmost window, Win32 pointer and DPI calls | Layer-shell or portal; global pointer control is restricted on Wayland | Overlay window; pointer moves need care |
| Window detection | EnumWindows, EnumChildWindows, DWM bounds | X11 yes; no general Wayland equivalent | Window list; accessibility permission for controls |
| Scrolling capture | SendInput, SendMessage, scroll info | Very limited on Wayland | Accessibility permission |
| Global hotkeys | RegisterHotKey | GlobalShortcuts portal; support varies | Event or hotkey API |
| Recording | Windows Graphics Capture, D3D11, Media Foundation | PipeWire portal, GStreamer or FFmpeg | ScreenCaptureKit, VideoToolbox |
| Audio | WASAPI loopback | PipeWire | ScreenCaptureKit or Core Audio |
| Webcam | Media Foundation | V4L2/PipeWire | AVFoundation |
| Clipboard | Win32 formats, PNG and DIB | Wayland/X11 MIME types | NSPasteboard |
| Tray and notifications | Win32 tray icon; own notification window | StatusNotifierItem varies by desktop | Menu bar item |
| Secrets | DPAPI | Secret Service | Keychain |
| Shell, startup, policy | Registry, shortcuts | .desktop files, file-manager plugins | Finder extension, login items |
| Click highlighter | Low-level mouse hook | Restricted on Wayland | Event tap permission |
| Printing, taskbar, video playback | Win32, Media Foundation | Separate backends | Separate backends |

Portable by nature: uploaders, custom uploader parser, naming, history, image editing, effects, OCR models, and the pipeline rules.

**Consequence**: define platform traits from the first version for capture, windows, overlay, hotkeys, recording, clipboard, secrets and shell. Each backend should report its capabilities so that the UI can hide what is unavailable. Test Wayland early. It removes or restricts several of ShareX's core features.

### External binaries and models

| Item | Use | Supply |
|---|---|---|
| FFmpeg 9.1 (GPL build) | FFmpeg recording, video tools | CI downloads a BtbN build and packages `ffmpeg.exe`. The path can be overridden. |
| PP-OCRv6 ONNX models | OCR | In the repository |
| ONNX Runtime with DirectML | OCR, background removal | NuGet |
| `screen-capture-recorder` DirectShow devices | Optional FFmpeg source | User installs |
| Background-removal model | Background remover | User supplies |

With the default native recorder, basic MP4 and GIF recording does not call FFmpeg. Spyglass can therefore make FFmpeg an optional add-on.

## 5. Usability problems visible in code

### Settings

**About 737 persisted settings.** Method: a script counted public, writable, non-ignored members in the settings classes. Container objects were replaced by their contents.

| Group | Count |
|---|---:|
| Application (including theme, history, print, proxy) | 140 |
| One task profile (including editor, recorder and tool options) | 427 |
| `UploadersConfig` top level | 170 |
| **Total** | **737** |

This includes remembered state such as window sizes, so visible choices are fewer. It excludes nested uploader accounts, such as 17 S3 fields or 16 per FTP account. The image editor alone contributes 89. Each customised workflow can hold its own version of the 427.

### Settings pages: 79

Method: counted navigation definitions in the three settings view models.

| Window | Pages |
|---|---:|
| Application settings | 12 |
| Task settings | 19 (8 top level, 11 nested); 20 for a workflow |
| Destination settings | 48 (6 image, 8 text, 28 file, 6 shortener) |
| **Total** | **79** |

Hotkey settings, Custom uploader settings and FFmpeg options are three more separate windows. All three main windows have search, which suggests that navigation alone is not enough **[Inferred]**.

Application settings contain 104 input controls (55 check boxes, 17 lists, 13 number fields, 14 text boxes, 4 sliders, 1 colour picker). The task settings builder makes about 161 calls to its five main field helpers.

### Windows: 89

Method: AXAML files with a `Window` root. At least five more windows are built only in code: Photo editor, Pixel editor, transparent region selector, click highlighter and print preview.

### Menus

- The main window has 21 navigation entries. Eight open submenus.
- The tray menu also has up to 21 entries.
- The Capture menu has 12 entries and Tools has 39.
- Worst depth is four levels: Destinations, Image uploader, File uploader, then one of 31 choices.

### Duplicated paths

| Purpose | Separate implementations or routes |
|---|---|
| Edit a screenshot | Region overlay, Image editor, Photo editor, Pixel editor |
| Image effects | 51-effect library and 230-effect library |
| Recording | Native and FFmpeg; GIF exists in both |
| Rulers | Ruler and Classic ruler |
| Browse past captures | Main window, History, Image history, recent list |
| Decide what happens after capture | Main menu flags, task settings, after-capture window, quick task menu, workflow override |
| Choose a destination | Five categories, image/text redirects to file uploaders, extension filters, FTP override, custom uploader override, workflow override |
| Settings | Application, Task, Hotkey, Destination, Custom uploader |
| Pin to screen | Five hotkey actions |

### Hidden dependencies

- **Save thumbnail** runs only when at least one of save, save with dialog, OCR, upload or AI analysis is also selected (`WorkerTask.cs`). Alone it silently does nothing.
- **After-upload window** opens only when completion notifications are enabled and not suppressed by a full-screen app (`TaskManager.cs`, line 294). Disabling notifications silently disables the window.
- **Delete local file** can run even if the upload failed, because the worker checks only the flag and the file. Data loss is possible.
- Clipboard steps overwrite one another. The menu does not show this.
- A failed or partial setup can remain silent: many steps only log their errors **[Inferred from several catch blocks]**.

### Lessons for Spyglass

1. One settings window. Start with about 20 visible settings and put the rest under Advanced.
2. Replace flag lists with named, goal-based presets, shown as an ordered list of steps.
3. Validate step combinations and say when a step cannot run.
4. Override single values in a workflow, not whole groups.
5. Ask for one destination. Show only connected accounts.
6. One editor, one history, one recorder interface.
7. Never delete a local file unless the upload is confirmed.

## 6. Suggested priorities

These are recommendations, not source facts.

| Feature group | Priority | Reason |
|---|---|---|
| Region, window, monitor, full screen, last region, delay | **Core** | The reason people install it |
| Region selector: window detection, magnifier, resize, keyboard control | **Core** | Main quality measure |
| Control-level detection, multi-region, freehand | Later | Useful to fewer people; hard to port |
| Transparent and HDR capture | Later | Windows-specific work; correct HDR matters more over time |
| Scrolling capture | Later | Valuable but fragile; needs its own project phase |
| Auto capture, custom window/region | Later | Add as workflow options, not separate modes |
| Recording to MP4 and GIF with system and microphone audio | **Core** (second milestone) | Expected feature; use native encoders |
| Webcam overlay, pause, click highlights | Later | Tutorial use |
| 14-codec FFmpeg matrix | Drop | Offer quality presets; allow FFmpeg as an add-on |
| Copy, save, annotate, pin, upload after capture | **Core** | The daily workflow |
| External actions | Later | Strong power-user extension point |
| Print, thumbnail file, quick task menu | Drop | Low value or replaced by presets |
| Notification with preview and actions | **Core** | Fast follow-up without windows |
| Annotation: arrow, box, line, pen, text, steps, highlight, blur, pixelate, crop | **Core** | Covers most needs. Make redaction irreversible. |
| Editable annotation files; beautifier | Later | Clear advantage over the flattened edits here |
| Spotlight, magnify, cut-out, smart eraser, emoji | Later | Add after the core tools work well |
| Photo editor and Pixel editor | Drop | About 58,000 lines outside the product's purpose; open an external editor |
| About 10 useful effects: resize, border, shadow, corners, watermark, colour | Later | Enough for presets |
| The other 220 effects | Drop | Novelty and maintenance cost; possible plug-in |
| Custom uploader with `.sxcu` import | **Core** | Covers many services with one module and helps migration |
| S3-compatible, SFTP/FTP, local or shared folder, Imgur | **Core** | Small set with broad coverage |
| Google Drive, OneDrive, Dropbox, Nextcloud, Immich, Azure, B2, Gist | Later | Separate modules, in order of demand |
| Remaining image, paste and file hosts | Drop | Use custom uploaders |
| URL shorteners and social sharing | Drop | Old services; use custom uploaders or the system share dialog |
| Offline OCR | **Core** | High value and portable; keep it as an optional download if size matters |
| QR scan, colour picker, ruler | Later | Small and close to capture |
| AI analysis | Later | Optional module with explicit consent and user keys |
| Video trim and GIF trim | Later | Natural follow-up to recording |
| Combine, convert, resize, metadata removal | Later | One batch tool instead of many windows |
| Folder indexer, hash checker, network monitor, monitor test, borderless window, inspect window, video player, icon converter | Drop | Unrelated to capture |
| Single searchable history with thumbnails | **Core** | Use SQLite with indexes, paging and text search |
| History statistics | Drop | Low value |
| Hotkeys and simple workflows | **Core** | Main strength of ShareX |
| Command line | **Core** | Cheap; add proper exit codes and JSON output |
| Naming patterns | **Core** (about 12 tokens) | Needed; accept ShareX tokens for migration |
| Watch folders | Later | Useful automation |
| Browser extension | Later | Separate product and store process |
| Explorer upload menu, start with system, file association | Later | Platform module; start with system can come first |
| Versioned settings, backups, export, OS secret storage | **Core** | Improves on plain-text gaps |
| ShareX settings import | Later | Start with `.sxcu`, hotkeys and naming |

Suggested module boundaries: `core` (steps, settings, naming), `platform-*`, `capture`, `selector`, `editor`, `record`, `history`, `ocr`, `upload` (one feature per provider), `cli`, `app`. No module except `platform-*` should call an operating-system API.

## 7. Not verified

- Runtime behaviour, stability, performance and visual quality.
- Which upload services still work.
- Whether PhotoEditor and PixelEditor features are correct; only their presence and wiring were checked.
- The browser extension, which is in another repository.
- Portability of `ShareX.ImageEditor` on Linux or macOS. It targets a portable framework, but this was not built.
- Licence implications of each dependency. Get a licence review before reusing any asset, model or preset.
