# Technology stack for Spyglass Capture

Research date: 24 December 2026. Plugins are out of scope here; see `plugins.md`.

How to read the claims:

- Crate versions, dates and licences come from the crates.io API on the research date. Each crate page is `https://crates.io/crates/<name>`.
- **[measured]** means a spike on one machine produced it (section 5).
- **[unverified]** means it was not confirmed from a primary source or by a test.
- Everything else has a link, or is a design judgement and worded as one.

## Decision

**Use egui/eframe 0.38.1 with the glow (OpenGL) renderer.** Keep one pre-created overlay window per monitor, and paint a frozen, opaque screenshot into it.

- **GPU acceleration is not a reason to leave egui.** egui is GPU-rendered with both glow and wgpu. On the test machine glow, wgpu and Slint all showed a 2880x1800 screenshot overlay in about 85 to 120 ms, with ranges that overlap. [measured]
- **Window strategy matters more than the toolkit.** In egui, a new overlay window per hotkey took a median of 471 ms. A warm hidden window took about 105 ms. [measured]
- **Use 0.38.1, not the 0.31 of the sibling apps.** Fixes for transparent child windows on Windows arrived in 0.36.2 (glow) and 0.38.0 (wgpu), and IME was much improved in 0.34 ([eframe changelog](https://github.com/emilk/egui/blob/main/crates/eframe/CHANGELOG.md)). Suite consistency therefore means shared look and knowledge, not shared UI code, until the siblings upgrade.
- **GPUI 0.3.0 is the strongest alternative.** It had the lowest idle memory and the only transparency that worked without a workaround. It is held back by its age as a standalone project, not by the results.

What would change this decision:

| Finding | Then |
|---|---|
| Warm overlays are misplaced or blurry on mixed-DPI monitors and a per-window fix fails | Write the overlay as a separate native window (winit or Win32), and keep egui for the editor and settings |
| Idle memory must be far below about 130 MB | Put tray, hotkeys and capture in a small process without GUI, or choose GPUI |
| The design needs animation and polish that egui cannot reach after a two-week editor prototype | Repeat the editor prototype in GPUI with gpui-component |
| Full right-to-left or complex-script editing is a v1 requirement | Test Slint and GPUI for this first |

## 1. GUI comparison

| | egui 0.38.1 | Slint 1.19.1 | GPUI 0.3.0 | iced 0.14.0 | Tauri 2.13.1 |
|---|---|---|---|---|---|
| Released | 2026-12-15 | 2026-11-24 | 2026-12-09 | 2025-12-07 | 2026-12-12 |
| Licence | MIT or Apache-2.0 | GPL-3.0, royalty-free with attribution, or commercial | Apache-2.0 | MIT | Apache-2.0 or MIT |
| GPU path | OpenGL (glow) or wgpu | FemtoVG, Skia, wgpu, software | D3D11, Metal, wgpu | wgpu, with tiny-skia fallback | System web view |
| Overlay shown, median | about 105 ms, warm [measured] | 86 to 100 ms, warm [measured] | 168 and 216 ms, new window each time [measured] | not measured | not measured |
| Private memory while hidden, before first capture | about 128 MB glow, 252 to 351 MB wgpu [measured] | about 163 MB [measured] | 31 MB, no window open [measured] | not measured | not measured |
| Full-monitor transparency | Needs a workaround [measured] | Black [measured] | Worked directly [measured] | not measured | not measured |
| Idle CPU | about 0 [measured] | about 0 [measured] | about 0 [measured] | not measured | not measured |
| Custom canvas | Direct painter API, pan/zoom `Scene` | Declarative; `Path` or own GPU texture | Custom elements | `Canvas` widget | HTML canvas |
| IME | Yes, improved in 0.34 to 0.38 | Not tested | Text input example exists; not tested | Added in 0.14 | From the web view |
| Accessibility | AccessKit | Yes | AccessKit | Open since 2020: [#552](https://github.com/iced-rs/iced/issues/552) | From the web view |
| Tray and hotkeys | External crates | Tray built in; hotkeys external | External crates | External crates | Tauri plugins |
| UI testing | egui_kittest, already used by the siblings | Testing backend | Headless tests | Headless tests since 0.14 | Web tooling |

### Assessment

**egui.** An immediate-mode painter suits a selection overlay and an annotation canvas, and the team already knows it. Default widgets look plain, so a friendly product needs its own theme, icons, spacing and motion. The API changes often: 0.34 replaced `App::update` and 0.35 removed all deprecated items. It uses `harfrust` for shaping, but full bidirectional editing is unverified. Relevant open issues:

- [#4918](https://github.com/emilk/egui/issues/4918): wrong window place and size with mixed DPI on Windows 11.
- [#7648](https://github.com/emilk/egui/issues/7648): resizing errors when dragging between monitors with different DPI.
- [#4091](https://github.com/emilk/egui/issues/4091): crash with an immediate viewport that is fullscreen, transparent and always on top.
- [#8750](https://github.com/emilk/egui/issues/8750): forced shadow breaks DX12 transparency on Windows.

**glow or wgpu.** Speed was equal. glow used about 170 MB private memory after use, against 254 to 362 MB for wgpu depending on the backend. glow is also what the siblings use. wgpu with DX12 is the fallback plan if full-monitor transparency becomes essential.

**Slint.** Mature, active and well documented. Its [royalty-free licence](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md) requires an `AboutSlint` widget or a public badge, and does not allow exposing Slint's APIs. The annotation editor would mostly be custom rendering beside its declarative model.

**GPUI.** It powers Zed, and moved to [its own repository](https://zed.dev/blog/gpui-own-repository) only this month. Its [README](https://github.com/zed-industries/gpui) says it is pre-1.0, may break its API in any release, and tracks the latest stable Rust. It did not compile on the installed Rust 1.99.1 and did on 1.100.1. [measured] Open Windows issues include monitor tracking after a resize ([#595](https://github.com/zed-industries/gpui/issues/595)) and UI Automation invoke ([#826](https://github.com/zed-industries/gpui/issues/826)). [gpui-component 1.1.0](https://github.com/longbridge/gpui-kit) offers a polished component set.

**iced.** Its README still calls it experimental, the last release is a year old, and there is no mainline accessibility support.

**Tauri.** Best route to web-style polish, and it inherits web accessibility and IME. It uses [a different engine per platform](https://v2.tauri.app/reference/webview-versions/): WebView2, WKWebView and WebKitGTK. Full-resolution images must also cross into the web view. That is a poor fit for this overlay and editor.

**Others.** Xilem 0.5.0 needs Rust 1.100 and has few users. Freya 0.5.4 and Dioxus 0.7.10 are active but were not examined. Floem's last release is from November 2024, and makepad-widgets' from May 2025.

## 2. Crates per area

### Windows v1 pin list

| Area | Crate and version | Licence | Status |
|---|---|---|---|
| GUI | `eframe` / `egui` 0.38.1, features `glow`, `accesskit`, `default_fonts`, `wayland`, `x11` | MIT or Apache-2.0 | Run in spike |
| UI tests | `egui_kittest` 0.38.1 | MIT or Apache-2.0 | Not run |
| Windows APIs: WGC, DXGI, GDI, OCR, windows | `windows` 0.62.2 | MIT or Apache-2.0 | Run in spike. Newest is 0.101.0, not tried |
| Still capture, quick start | `xcap` 0.11.0 | Apache-2.0 | Run in spike |
| Recording capture and MP4 encode | `windows-capture` 2.0.1 | MIT | Compiled only |
| Global hotkeys | `global-hotkey` 0.11.0 | Apache-2.0 or MIT | Not run |
| Tray | `tray-icon` 0.29.0 | MIT or Apache-2.0 | Not run; released one day before this research |
| Clipboard | `arboard` 3.7.0 | MIT or Apache-2.0 | Not run |
| Image encode | `image` 0.25.10, `png` 0.18.1, `jpeg-encoder` 0.7.1 | MIT or Apache-2.0; jpeg-encoder also IJG | Not run |
| OCR | `Windows.Media.Ocr` through `windows` 0.62.2 | OS component | Run in spike |

### Screen capture

| Option | Platforms | Notes |
|---|---|---|
| Windows.Graphics.Capture (WGC) | Windows | Main route for windows and recording |
| DXGI duplication | Windows | Fastest full-monitor still in the spike |
| GDI BitBlt | Windows | Slow last resort, no HDR |
| `xcap` 0.11.0 | Windows, macOS, X11; Wayland partial | [README](https://github.com/nashaofu/xcap) marks video as work in progress |
| `scap` 0.0.8 | Windows, macOS, Linux | Last stable release December 2024; avoid |
| `ashpd` 0.14.3 (MIT) with `pipewire` 0.10.1 (MIT) | Wayland | Portal request plus stream |
| `libwayshot` 0.10.0 (BSD-2-Clause) | wlroots compositors | Optional, no portal |
| `x11rb` 0.14.0 (MIT or Apache-2.0) | X11 | Direct X11 route |
| `screencapturekit` 12.0.2 (MIT or Apache-2.0) | macOS 12.3+ | Active, frequent major versions; HDR with `macos_15_0` |
| `objc2-screen-capture-kit` 0.3.2 (Zlib, Apache-2.0 or MIT) | macOS | Thin bindings |

For stills, try DXGI duplication first, then WGC, then GDI. Use WGC for single windows and for recording. **Cache the WGC `GraphicsCaptureItem` for each monitor**: creating it was the slowest step by far. [measured]

### Hotkeys, tray, clipboard and windows

- `global-hotkey` 0.11.0 covers Windows, macOS and [X11 only](https://github.com/tauri-apps/global-hotkey). Wayland needs the portal through `ashpd`.
- `tray-icon` 0.29.0 covers Windows, macOS and Linux. On Linux choose its `ksni` feature to avoid the GTK 3 dependency ([README](https://github.com/tauri-apps/tray-icon)).
- Both need an event loop on their own thread. On macOS that must be the main thread.
- `arboard` 3.7.0 handles images on all three platforms. `clipboard-win` 5.5.0 (BSL-1.0) is available if several Windows formats must be placed at once.
- Enumerate windows on Windows directly through `windows`: `EnumWindows`, DWM extended frame bounds and the cloaked state. `x-win` 5.8.1 (MIT) is a cross-platform candidate; its Wayland coverage is unverified.

### Images and annotations

- Drawing on screen: egui's painter.
- Export: `tiny-skia` 0.12.0 (BSD-3-Clause), a CPU renderer that gives repeatable output without a GPU. Text layout: `cosmic-text` 0.19.0 or `parley` 0.14.0 (both MIT or Apache-2.0).
- Keep annotations as data and never flatten them until export. On-screen and exported output come from two renderers, so compare them in tests.
- `vello` 0.12.1 and `skia-safe` 0.159.0 are heavier options that v1 does not need.
- Optional PNG optimisation: `oxipng` 10.2.1 (MIT).
- WebP: `image-webp` 0.2.5 (pure Rust) for lossless; `webp` 0.3.1 wraps libwebp for lossy.
- AVIF stills: `ravif` 0.13.0 (BSD-3-Clause).

### Video and GIF

| Option | Licence | Role |
|---|---|---|
| Media Foundation through `windows-capture` 2.0.1 | MIT, OS codec | Default MP4/H.264. The [Microsoft encoder](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder) normally gives way to a certified hardware encoder |
| FFmpeg as external program, `ffmpeg-sidecar` 2.7.1 | Crate MIT; FFmpeg LGPL or GPL by build | Optional: AV1, HEVC, WebM, conversions |
| `ffmpeg-next` 9.1.0 | WTFPL plus FFmpeg's licence | Avoid: linking makes builds and licensing harder |
| `openh264` 0.9.10 | BSD-2-Clause | Software fallback |
| `gif` 0.14.2 | MIT or Apache-2.0 | GIF writer; needs our own palette and frame-difference step |
| `gifski` 1.34.0 | **AGPL-3.0-or-later** or [commercial](https://github.com/ImageOptim/gifski) | Do not link unless the app licence allows it |

- System audio: `wasapi` 0.28.0 (MIT) on Windows. Microphone: `cpal` 0.18.2 (Apache-2.0).
- [FFmpeg's legal page](https://www.ffmpeg.org/legal.html) says a build with `--enable-gpl` falls entirely under the GPL. The FFmpeg on the test machine is such a build, so do not bundle that one.
- H.264 patent terms for shipping or calling an encoder were not established. [unverified]

### OCR, upload, storage and secrets

- **OCR on Windows:** `Windows.Media.Ocr`. Microsoft says it is [only supported with package identity](https://learn.microsoft.com/en-us/uwp/api/windows.media.ocr), that is, from an MSIX package. It did work from a plain unpackaged program. [measured] Treat that as unsupported and keep a fallback. The newer [Windows AI text recognition](https://learn.microsoft.com/en-us/windows/ai/apis/text-recognition) runs only on devices with an NPU.
- **OCR elsewhere:** `ocrs` 0.14.0 (MIT or Apache-2.0) is pure Rust, but its [README](https://github.com/robertknight/ocrs) calls it an early preview for Latin script only. Tesseract as an external program covers more languages. macOS has the Vision framework.
- **Upload:** `ureq` 3.6.0 for simple blocking HTTP, or `reqwest` 0.13.5 if async is needed. Add `rust-s3` 0.39.1 (MIT), `russh` 0.67.1 (Apache-2.0) and `suppaftp` 13.1.0 per destination only.
- **History:** `rusqlite` 0.44.0 (MIT) with bundled SQLite. Store files on disk and only metadata and thumbnails in the database.
- **Secrets:** `keyring` 4.2.0 (MIT or Apache-2.0). Stores are now [explicit features](https://github.com/open-source-cooperative/keyring-rs), and none is on by default.

## 3. Platform constraints

### Windows

- **Mixed DPI.** Use Per-Monitor V2. A window takes the DPI of the monitor it mostly sits on ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/hidpi/high-dpi-desktop-application-development-on-windows)), so use one overlay per monitor, never one across all. Store geometry in physical virtual-desktop pixels and convert only when drawing.
- **HDR.** Microsoft recommends `R16G16B16A16_FLOAT` for HDR content to avoid clipped, washed-out images, plus tone mapping for SDR output ([screen capture guide](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture)). The test display was in SDR mode, so HDR is untested.
- **Capture border.** WGC draws a yellow border. Turning it off officially requires user consent and a manifest capability ([IsBorderRequired](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.isborderrequired)). In the unpackaged spike the call returned no error, but whether the border disappeared was not checked.
- **Protected windows.** `WDA_MONITOR` windows appear without content and `WDA_EXCLUDEFROMCAPTURE` windows do not appear at all ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity)). Spyglass should explain this and not try to bypass it. Use the second flag on its own recording controls.

### Linux

- **Wayland shortcuts** go through the [GlobalShortcuts portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html). The user normally sees a dialog, and the app can only suggest a key. Support: [GNOME 48 and later](https://release.gnome.org/48/developers/), [KDE](https://invent.kde.org/plasma/xdg-desktop-portal-kde) and [Hyprland](https://github.com/hyprwm/xdg-desktop-portal-hyprland). The [wlr](https://github.com/emersion/xdg-desktop-portal-wlr) and [COSMIC](https://github.com/pop-os/xdg-desktop-portal-cosmic) portal manifests do not list it. For those, offer a command line that the user binds in the compositor.
- **Wayland capture** normally shows a consent dialog. The [ScreenCast portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html) can remember consent through `persist_mode` 2 and a single-use `restore_token`.
- **Wayland overlays.** Normal applications cannot place their own windows on the desktop. Layer-shell can on compositors that have it; egui does not offer it as far as we found. [unverified] Plan for the portal's own picker as fallback.

### macOS

- The user must allow [Screen & System Audio Recording](https://support.apple.com/guide/mac-help/control-access-screen-system-audio-recording-mchld6aa7d23/mac).
- macOS 15 added recurring approval prompts, [shown less often from 15.1](https://www.macrumors.com/2024/10/07/apple-screen-recording-popup-update/). How often newer versions ask is unverified, as are the terms of Apple's persistent-content-capture entitlement.
- Developers report permissions [resetting after each build](https://developer.apple.com/forums/thread/819406) until they used a stable signing identity.
- Distribution outside the App Store needs Developer ID signing, hardened runtime, [notarisation](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) and stapling. Those details are general knowledge, because the page could not be read. [unverified]

## 4. Platform boundary

The core crate holds documents, annotations, history, workflow and export. It has no OS types. Each platform crate implements these traits:

| Trait | Responsibility | Windows v1 | Later |
|---|---|---|---|
| `DisplayProvider` | Monitors, physical bounds, scale, HDR state, change events | Win32, DXGI | X11 RandR, Wayland, CoreGraphics |
| `StillCapture` | Monitor, region or window to `Frame` | DXGI, WGC, GDI | Screenshot portal, X11, ScreenCaptureKit |
| `CaptureStream` | Start, pause, stop, timed frames | WGC | PipeWire, ScreenCaptureKit |
| `WindowCatalog` | Windows, z-order, true bounds | Win32, DWM | X11, macOS; often absent on Wayland |
| `HotkeyService` | Register, report the key really assigned, events | `global-hotkey` | Portal, macOS |
| `OverlayHost` | Show, hide and place one overlay per monitor | egui warm windows | Layer-shell or portal picker, macOS |
| `ClipboardService` | Image, text, files | `arboard` | `arboard` |
| `TrayService` | Icon, menu, notifications | `tray-icon` | `tray-icon` |
| `VideoEncoder` | Frames and audio to file | Media Foundation | FFmpeg process, AVFoundation |
| `TextRecognizer` | Image to words with boxes | Windows OCR | `ocrs`, Vision |
| `SecretStore` | Credentials | `keyring` | `keyring` |
| `PermissionService` | State, request, explanation | Mostly granted | Essential on Wayland and macOS |

Rules that keep the later ports open:

1. Capture and hotkey registration are asynchronous and may return `NeedsConsent`, `Denied` or `Unsupported`. A Windows-style immediate call would not fit portals.
2. Each platform reports a `Capabilities` value, and the UI hides what is absent.
3. `CaptureTarget` includes `UserPicks`, because Wayland may not let the app choose.
4. `Frame` carries size, stride, pixel format, colour space, scale and origin. It may hold a GPU handle as well as CPU bytes, so recording can avoid copies.
5. Hotkey results contain the actual trigger text, not the requested one.

## 5. Spikes run

**Machine:** Windows 11 build 26200, AMD Ryzen AI 7 350 with Radeon 860M, one 2880x1800 display at 125%, SDR. Other builds were running and CPU load was mostly 80 to 100% (42 to 100% overall). Times are therefore pessimistic, and small differences mean nothing.

**Method:** Every toolkit used the same harness. It started a timer, asked the app to show a full-monitor image with a coloured marker, and read real screen pixels until the marker appeared. Capture time is excluded; each run gives 12 samples after two warm-up cycles.

### Overlay latency

| Variant | Median per run (ms) | Fastest and slowest sample (ms) |
|---|---|---|
| egui glow, warm window | 104, 106, 96, 108, 106, 102 | 52 to 738 |
| egui wgpu, warm window, default backend | 107, 117 | 76 to 420 |
| egui wgpu, warm: DX12, Vulkan, GL | 89, 101, 98 | 58 to 135 |
| Slint FemtoVG, warm window | 100, 88, 86 | 52 to 199 |
| GPUI, new window each time | 168, 216 | 114 to 451 |
| egui glow, new window each time | 471 | 403 to 636 |
| egui wgpu, new window each time | 911, only 6 valid samples | 646 to 916 |

- An earlier harness flattered Slint by giving egui a slower pixel conversion. Its warm-window comparison is excluded. The two egui "new window each time" rows still come from that harness, so they are somewhat too high; the same harness gave 107 ms (glow) and 116 ms (wgpu) for warm windows, so the gap between strategies holds.
- A first egui batch that counted overlays which had not closed yet is excluded as invalid.
- GPUI and Slint were not tested with the other window strategy.
- Hiding took about 140 to 190 ms in warm egui and 61 to 67 ms in GPUI. Vulkan and default wgpu runs each had one failed hide, over 3 seconds. The cause was not investigated.
- The first overlay after start took 179 to 565 ms in warm glow. Show it once off-screen at start-up.
- Start to first UI callback varied from 0.7 to 2.1 s for glow under load. This is why the app must stay resident.

### Transparency

Tested over a fixed-colour backdrop, except where noted.

| Variant | Smaller than monitor | Exactly monitor size |
|---|---|---|
| egui glow | Works | **Black** |
| egui wgpu, DX12 or Vulkan defaults | Black or not shown | Black or not shown |
| egui wgpu, GL | Works | Not shown |
| egui wgpu, DX12 with `WGPU_DX12_PRESENTATION_SYSTEM=Visual` and window shadow off | Works | **Works** (main window only) |
| Slint FemtoVG, live desktop behind | Not tested | Black |
| GPUI, live desktop behind | Not tested | **Works** |

A glow window two pixels shorter than the monitor was transparent. The frozen-screenshot overlay is opaque and avoids the problem. Use transparency only for the recording frame, and there keep the window slightly smaller than the monitor or use four thin windows.

### Capture, OCR and encoding

| Test, full 2880x1800 monitor | Median, run 1 / run 2 (ms) |
|---|---|
| DXGI duplication, with CPU copy | 191 / 96 |
| `xcap` 0.11.0 | 149 / 133 |
| GDI, with RGBA conversion | 302 / 167 |
| WGC, new session and item each time | 1399 / 513 |

- WGC by phase in run 2: item 298 to 397 ms, pool and session 37 to 72, start 3, first frame 59 to 80, CPU copy 26 to 39. Without the item this adds up to about 160 ms. A cached item was not itself tested.
- Adding the DXGI and warm egui medians suggests roughly 200 ms from hotkey to overlay under load. This is a sum, not an end-to-end measurement.
- Windows OCR read one synthetic line in 217 and 237 ms, with one error: `12345` became `1 2345`.
- FFmpeg 8.1.1 encoded 150 synthetic 2880x1800 frames (5 seconds of video) with `h264_mf` in 4.3 s, `h264_amf` in 2.8 s, `hevc_amf` in 3.2 s, `av1_amf` in 2.4 s and `libsvtav1` in 15.7 s. `hevc_mf` and `av1_mf` failed. Times include start-up and generating the frames.

### Not measured

Several monitors, mixed DPI, HDR, real recording, `windows-capture` encoding, hotkey, tray, clipboard, IME, screen readers, iced, Tauri, Linux, macOS, Intel or NVIDIA GPUs, and an idle machine.

## 6. Main risks and first spikes

The limits below are proposed targets.

| # | Risk | Spike | Pass | Fail |
|---|---|---|---|---|
| 1 | Overlay wrong on mixed DPI | Warm egui overlays on 100%, 150% and 200% monitors, one left of the primary | Every edge within 1 physical pixel, sharp image, 50 of 50 cycles | Any wrong monitor, size or blur |
| 2 | Hotkey to overlay too slow | End to end with DXGI and with cached WGC item, idle machine | 95th percentile at most 150 ms on one monitor, 250 ms on three | Above either limit |
| 3 | Recording drops frames or drifts | WGC to Media Foundation, 10 minutes, 1440p at 60 fps, with audio | Under 1% dropped, drift under 50 ms, stable memory | Any limit missed |
| 4 | HDR stills washed out | SDR reference patches on an HDR desktop, FP16 capture and tone mapping | Mean colour difference (Delta E 2000) at most 3 | Above 3, or clipped whites |
| 5 | Tray app too heavy | 8 hours resident, 200 captures | Under 0.1% CPU, under 150 MB private, no steady growth | Any limit missed |
| 6 | Editor not friendly enough | One egui editor screen: arrow, text, blur, undo, zoom; 5 new users | 4 of 5 finish a set task without help; 60 fps on a 4K image | Otherwise prototype in GPUI |
| 7 | IME and accessibility gaps | Japanese IME and Narrator in text annotation and settings | Correct composition; every control named and usable by keyboard | Any blocked task |
| 8 | Driver differences | Overlay and transparency on Intel and NVIDIA | Same result as AMD | Black window, flicker or failed hide |
| 9 | Wayland design does not fit | Portal shortcut, consent and one still on GNOME and KDE | Works through the traits without changing them | A trait must change |

Run 1 and 2 first, because they can overturn the GUI choice.

## 7. Licence consequences of ShareX

This is a factual summary, not legal advice.

- The local ShareX copy contains the GPL version 3 text in `LICENSE.txt`, and GitHub lists it as GPL-3.0. Its source header template says "version 2 of the License, or (at your option) any later version" under a "GPL v3" title. Anyone who plans to reuse code should clear up that difference first.
- **Porting code.** The [GPL FAQ](https://www.gnu.org/licenses/gpl-faq.html#TranslateCode) treats translation into another programming language as a kind of modification (read through a [mirror](https://www.southampton.ac.uk/~qs2g22/mirror/www.gnu.org/licenses/gpl-faq.html#TranslateCode)). A Rust port of ShareX code would therefore carry GPL terms. If distributed, Spyglass as a whole would have to be offered under the GPL with source, and could not be closed source or MIT-only. ShareX's copyright notices would have to stay.
- **Writing independently.** Copyright generally protects code and other expression, not ideas or functions. Building features from described behaviour, public API documentation and our own design leaves the licence choice open. Icons, texts, translations, presets and distinctive layouts can be protected separately, so do not copy them.
- **Practical line.** People and tools that write Spyglass code should work from behaviour descriptions, not from ShareX source. Record the source of each non-trivial algorithm. The ShareX checkout sits inside this project, so exclude `reference/` from the repository and packages. If close reading of the code has shaped an implementation, treat independence as uncertain and ask a lawyer.
- **Separate programs.** The same FAQ says pipes, sockets and command-line arguments are normally used between separate programs, although close exchange of complex internal data can change that. This is relevant to running FFmpeg as an external program. Shipping FFmpeg still brings its own licence duties.
- **Dependencies.** The Windows v1 pin list has no copyleft crate. `gifski` and `jxl-encoder` are AGPL or commercial, and Slint has the conditions in section 1.

The choice is open: GPL for Spyglass permits reuse of ShareX code, and any other licence requires independent work. The recommendation is to write independently, so that the choice stays free.
