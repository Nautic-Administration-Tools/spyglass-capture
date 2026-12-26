# Progress

## Resume here

Version 0.4.0-alpha is the first public release, at https://github.com/Nautic-Administration-Tools/spyglass-capture. It adds a Windows installer for one user, without administrator rights, that asks about starting with Windows. `scripts/package.ps1` makes it in `dist/release`, and pushing a version tag publishes it. The shipped programs no longer need the Visual C++ runtime and no longer hold the path of the build folder.

Release 0.3.1 made recording fast: videos on the graphics card with a setting to turn that off, a start right after the countdown, and an index written in place. Release 0.3.0 added audio recording of several sources at once, keys for the recordings, starting with Windows, and finished recordings that players can skip through. Release 0.2.0 brought the editor arranged like Snagit's and video.

**Tried with real Windows parts, without recording the owner:** the packaged recorder with a program that does not exist (a silent file), its list of devices and programs (counted only), and the sound of a small test program through process loopback (3 runs; the first failed because the test did not wait for the sound).

**Tried with the installer on 25 December 2026 (Windows 11):** a first setup, updates with both answers and without one, and an uninstall. The start at sign-in, the setting, the Start menu and the program folder were right after each step, and settings stayed after the uninstall. The pages were inspected in pictures. Not tried: an update or uninstall while Spyglass runs or records (only covered by tests of the parts), a computer without developer tools, and Windows 10.

**Never tried live:** all windows, keys and the tray; recording a real screen, real speakers, a real microphone or Teams; a headset plugged in during a recording; starting with Windows; playing the files in the Windows player.

**Next steps**

1. The live run with [live-test.md](live-test.md): ask the owner first, because it uses the screen, the microphone and the Print Screen key.
2. Fix what it finds, then wave 2 of the roadmap.

**Fixed:** `the_newest_state_of_the_plugins_is_loaded_last` failed now and then, because the list of plugins was saved without a second try when another program held the file for a moment. It passed 25 times in a row after the fix.

**Changed after 0.4.0-alpha:** a capture no longer waits for the search through all fonts of the system before it shows. Text that is added during that search uses Segoe UI at once. Windows that are opened from the tray come above other programs. That last part is tested offscreen only, not on a real desktop.

**Waiting for the owner:** results of the live test, and whether the encryption built into Windows is acceptable for sharing (see the open points).

## Status

Version 0.4.1-alpha, in development. 0.4.0-alpha is released and waits for its first live run. The release workflow can sign through SignPath, but that waits for their approval of the project: see `docs/signing-setup.md`.

| Part | State |
|---|---|
| Research on ShareX, Snagit, plugins and the technology stack | Done, see `docs/research` |
| Workspace and shared contracts | Done |
| Windows platform backend | Built. 22 tests pass, plus 2 live tests for clipboard and credentials. Not tested on several monitors or mixed scaling. |
| Settings, naming, library and history | Built. 50 tests pass. SQLite is optional, and only the studio uses it. |
| Annotation renderer and effects | Built. 42 tests pass, including a proof that a solid cover leaves nothing of the original. |
| Destinations, plugin packages and `.sxcu` import | Built. Tests pass against a local server and a local proxy. Import was not tried on real public `.sxcu` files. |
| Resident: overlay, panel, tray, pins | Built. 80 tests pass with its shared model. Never run live with real keys. |
| Editor | Built and hosted by the studio. 55 tests pass. Never run in a real window. |
| Studio | Built: home, editor, settings, history, sharing, plugins. 60 tests pass offscreen. Never run in a real window. |
| Plugin worker for WebAssembly effects | Built with wasmi. 25 tests pass. Connected to the studio, but never run there with a real plugin. The Rust template was not compiled to WebAssembly. |
| Recorder for video and audio | Built as its own small program. Tested with generated pictures and sound, one small window and one quiet tone of the tests themselves. |
| Scrolling capture, presets | Not started |

## Decisions by the owner

| Date | Decision |
|---|---|
| 2026-12-24 | Windows first, Linux and macOS later. Plugins are required. |
| 2026-12-24 | Licence: GPL-3.0. |
| 2026-12-25 | Public alpha on GitHub under Nautic Administration Tools, with an installer for one user that asks about starting with Windows. |
| 2026-12-25 | Recording must be as fast as possible. The graphics card makes videos, and a setting turns that off. |
| 2026-12-25 | Audio recording of any sources at once is built in and not a plugin. Every recording can have a key. Spyglass can start with Windows, also from the tray. |
| 2026-12-25 | Functions of ShareX, editor and look of Snagit. Always build when work is done. |
| 2026-12-24 | As small as possible. This led to the split into a resident program and a studio. |

## Measurements

| Date | What | Result | Conditions |
|---|---|---|---|
| 2026-12-24 | Freeze the desktop, 2880x1800, release build | 105 to 119 ms median, 183 ms worst | Three runs of 20, PC at 100% CPU. Nearly all of it is the Windows `BitBlt` call. |
| 2026-12-24 | Draw 20 annotations at 3840x2160 | 80 to 92 ms median | Release build, busy PC |
| 2026-12-24 | Drag a shape in a 1920x1080 preview | 1 to 3 ms; corner to corner 10 to 41 ms, worst 140 ms | Same. The long drag can miss 60 frames per second. |
| 2026-12-24 | Encode 3840x2160 as fast PNG | 60 to 65 ms, 3.08 MB | Same |
| 2026-12-24 | Plugin effect on 3840x2160, 8 threads | Invert 113 ms, tint 180 ms, blur 756 ms, median | Release build, PC at 100% CPU |
| 2026-12-24 | Plugin worker | 1.48 MB file, 229 ms median to first reply, slowest 2.5 s | Same |
| 2026-12-24 | Resident, idle | 4.3 MB private memory, no measurable processor time | Release build with fake services. Real capture, clipboard and text services will add to it. |
| 2026-12-24 | Key to visible overlay | 160 to 230 ms in most runs, 543 ms at worst | Fake services, busy PC |
| 2026-12-24 | Editor frame while dragging an arrow on a 4K picture | 12 ms median, 95% within 41 ms | Without the graphics card, busy PC. Can miss 60 frames per second. |
| 2026-12-24 | Showing the finished overlay window | 96 to 184 ms before, 13 to 23 ms now | Small own window, 63 to 100% CPU. The toolkit activated the window first; now it appears first. |
| 2026-12-24 | Key to painted overlay, real screen, hidden windows | 75 to 124 ms before, 82 to 126 ms after, first capture excluded: no clear difference | Three alternated runs, 50 to 85% CPU |
| 2026-12-24 | Ways to copy the screen, 2880x1800, median | BitBlt 94 to 117 ms; DXGI 67 to 72 ms with a device kept, 195 to 419 ms without; Windows.Graphics.Capture 257 to 294 ms with a cached item | 20 each, 88 to 100% CPU |
| 2026-12-26 | First search through the system fonts, which every first picture waited for | 6.9 s cold, 0.06 to 0.09 s once Windows has read the files | Shipped build settings, 740 files in the font folder. The preview itself takes 33 to 55 ms and decoding 23 to 87 ms at 3840x2160. |
| 2026-12-24 | Private memory after the first use of Direct3D | 1.7 MB grows to 28 to 31 MB and stays, also after unloading | Same |
| 2026-12-24 | Resident with real services, idle | 4.4 to 4.7 MB private; 5 to 8 MB after five captures | Release build, no keys registered |
| 2026-12-24 | Windows file dialog | Adds 16.5 MB that stays, so it runs in a second copy of the program that ends | Debug build, private desktop |
| 2026-12-24 | `spyglass.exe` | 4.94 MB with `release`, 4.11 MB with `small` and the icon | |
| 2026-12-24 | `spyglass-studio.exe` | 15.0 MB, was 20.7 MB | Built for size, with the fonts of Windows instead of bundled ones |

Recording, measured on 25 December 2026 with a release build on a Ryzen AI 7 350 with Radeon 860M, made-up moving text at 30 pictures a second for 10 s, on a busy PC. Processor use is of one core.

| Case | Before | Graphics card | Processor only |
|---|---|---|---|
| 2880x1800, moving | 126 to 129%, 20 MB | 9%, 9 to 10 MB | 121%, 12 MB |
| 2880x1800, still | 90 to 127%, 21 MB | 5%, 6 MB | 19%, 7 MB |
| 1920x1080, moving | 43 to 54%, 8.3 MB | 7 to 14%, 4.7 MB | 39 to 59%, 6.1 MB |
| 1920x1080, still | 32 to 52%, 8.2 MB | 5%, 2.6 MB | 6%, 2.8 MB |
| End of the countdown to the first picture | 0.7 to 1.9 s | 9 ms | 24 and 56 ms (2880x1800, two runs) |
| Private memory, 2880x1800, moving | 300 MB | 220 to 250 MB | 427 MB |

| Other | Before | After |
|---|---|---|
| Making an hour of sound (60 MB) ready to jump in | 8 to 12 s, a copy | 0.5 to 0.65 s, in place |
| List of sound sources, warm | 124 to 136 ms | devices 58 to 70 ms, apps 130 to 190 ms |
| Wake-ups of an audio recording | 50 a second | about 8 a second |

Not measured: Intel and NVIDIA cards, a real screen, several monitors. Videos have a constant quality without a limit on size, so a film or game that is recorded makes a larger file.

The overlay target is 100 ms in total. The estimate is 100 to 150 ms on a busy PC, and most of it is `BitBlt`. Direct3D stays out: keeping it loaded breaks the 15 MB limit, and loading it for each capture is slower than `BitBlt`.

## Open points for the iterations

- Uploads use the encryption of Windows since iteration 5. The owner can still choose key exchange that resists quantum computers, for about 2.1 MB more. See Connections in [plugins.md](plugins.md).
- The plugin worker has a Windows job object, but no AppContainer yet, so Windows does not block files and the network for it.
- SOCKS proxies and proxies with a Windows login do not work. A real company proxy and a proxy script were not tried.
- Windows secrets are limited to 2560 bytes, which some long tokens exceed.
- Resident, never tried live: real keys and focus, the file dialog on the user's desktop, several monitors, a locked screen, a remote session.
- A capture right after another one waits 120 ms for the panel to leave the screen.
- A covered window with one single colour counts as blank and gives the frozen screen. Videos in a covered window can be black.
- Pinning a picture from the studio and "Start without plugins" in the tray do not exist.
- Not built yet, so hidden: start with Windows, run a program after a capture, and searchable text in history.
- Two plugin changes in quick succession: the error of the first one can be lost.
- Closing a minimized studio window while it shares or applies an effect waits until the window is restored.
- If Windows blocks the program itself while the overlay is open, no timer runs and the overlay stays. Then only Task Manager helps.
- A program that takes the focus in the middle of a drag cancels the capture. The live test must show whether that happens often.
- Pinned captures do not respond to touch or pen. Quitting does not wait for a "Save as" that is still writing.
- Effects create a new capture instead of being kept as an editable step.
- Windows encryption does not use quantum-resistant key exchange here, and it recognises withdrawn certificates only when Windows knows them. Going back costs about 2.1 MB.
- Proxies with a Windows login, and SOCKS proxies, do not work.

- Studio, before Linux or macOS: show the advice of `Status`, replace fixed "Ctrl", use the names in `NAMES`, add file dialogs and fonts, and hand a copied picture to the resident on Linux.

## Iterations

Each iteration takes one angle, fixes what it finds and records the evidence here. The owner asked for a test release first: it follows iterations 1, 2 and 5 and the joining of all parts. The other iterations use what the owner finds.

| # | Angle | State |
|---|---|---|
| 1 | Speed and size | Done. Key to visible overlay about 100 to 150 ms (estimate), from 160 to 230 ms. The 100 ms target is missed: most of it is the Windows screen copy. Idle memory 4.6 to 4.7 MB with real services. |
| 2 | Missing capture functions | Done. Last region, all screens, delay, covered windows, Save as, file counter. |
| 3 | First use, seen by a beginner | Done from code and pictures. One calm first screen with "Try it now". A warning that the original file still shows what was hidden. Needs real beginners. |
| 4 | Everything joined and run for real: **test release 0.1.0** | Built: 11.1 MB zip. Waiting for a live run. |
| 5 | Privacy and hostile plugins | Done. 12 problem areas fixed, each with a test. No route was found for a capture to reach a server that was not approved. Sharing now uses the encryption built into Windows (2.1 MB smaller) and follows proxy settings. |
| 6 | Crashes, full disks and lost files | Done. 12 findings fixed, 5 of them serious. In the kill test settings stayed readable, and at most 1 second of edits was lost. Added a private, size-limited log. |
| 7 | Keyboard, screen reader and contrast | Done. Everything works with the keyboard except the colour picker square. Contrast is proven by a test. Needs a real screen reader. |
| 8 | Several monitors and mixed scaling | Done in simulation: 8 findings fixed over 7 screen layouts. Needs a real second monitor, see [live-test.md](live-test.md). |
| 9 | Look and wording | Done in the studio and the user guide. The same terms follow in the tray program. |
| 10 | Linux and macOS readiness | Done as preparation. All crates type-check for both, some only with a stand-in C compiler. Nothing was run there. The work left is in [porting.md](porting.md). |
| 11 | Packaging and final size | Studio 5.7 MB smaller. The package now holds the licence texts of all libraries. Packaged as 0.1.1 after the review. |
| 12 | Independent review of the whole code | Done by two reviewers, one for each side. More than 20 defects fixed. The main ones: the overlay could stay open without the keyboard, touch and pen did nothing, a minimized studio did not open the editor, sharing went on after its plugin was turned off, a key could be lost by closing at once, and one editor could show the save problem of another. |
