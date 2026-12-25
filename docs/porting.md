# Porting to Linux and macOS

Windows is the only supported system. This page says what a port needs, so that nothing we build now blocks it. Links were read on 24 December 2026. **Nothing here was run on a real Linux or macOS computer**: the code is only type-checked for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`, and the limits of both systems are tested with fakes (`spyglass-ui-model/src/fakes/systems.rs`).

## What is ready

| Part | How |
|---|---|
| One place for the backend | `spyglass-platform/src/unsupported.rs` compiles on both systems and lists every function to write. Copy it to `linux/` or `macos/`. |
| Capture that waits, asks or is refused | It runs on a background thread. `ScreenCapture::access` says whether the system asks, and `CaptureStop` tells a closed question from a refusal. |
| A system that shows only its own picker | `ScreenCapture::only_picks` and `pick`. There is no overlay then, and the menus hide the commands that need the whole desktop. |
| A system that gives out the keys | `Hotkeys::system_decides`, `offer` and `assigned`. The interface shows the key that the user chose there. |
| Explanations | `ui-model/src/advice.rs`: one text and one next step per limit |
| Names and keys | `spyglass_platform::NAMES` and `spyglass_core::keyboard::Keyboard`. Mac keyboards have no Print Screen, so a Mac starts with Control + Shift + 3 to 6. |

## Linux

Wayland and X11 differ so much that they are two backends. Choose at the start: Wayland when `WAYLAND_DISPLAY` is set.

| Need | Wayland | X11 |
|---|---|---|
| Still picture | [Screenshot portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Screenshot.html) through [`ashpd`](https://docs.rs/ashpd/latest/ashpd/desktop/screenshot/index.html) 0.14. It returns the address of a file: decode it, then delete it. | `x11rb`, `GetImage` and RandR |
| Keys | [GlobalShortcuts portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html). Shortcuts can be bound only once per session. Version 2 adds `ConfigureShortcuts` for later changes. | [`global-hotkey`](https://github.com/tauri-apps/global-hotkey), X11 only |
| Window list | None. `list_windows` stays false. | `x11rb`, `_NET_CLIENT_LIST_STACKING` |
| Overlay | See below | As on Windows |
| Clipboard | [`arboard`](https://github.com/1Password/arboard) with `wayland-data-control`. GNOME [does not support that protocol](https://wayland.app/protocols/ext-data-control-v1), so it needs XWayland there. | `arboard` |
| Tray | [`tray-icon`](https://github.com/tauri-apps/tray-icon) with only the `ksni` feature, so without GTK 3. GNOME needs an extension to show it. | The same |
| Passwords | [`keyring`](https://github.com/open-source-cooperative/keyring-rs) with the Secret Service | The same |
| File dialogs | [`rfd`](https://docs.rs/rfd/latest/rfd/) through the portal | The same |
| Trash | [Trash portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Trash.html) through `ashpd` | The same |
| Start at login | A `.desktop` file in `~/.config/autostart`. In Flatpak the [Background portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Background.html). | The same |
| Text recognition | `ocrs` or Tesseract, see [stack.md](research/stack.md) | The same |

Do not use the `trash` crate: its authors [ended the maintenance](https://github.com/Byron/trash-rs).

### Known traps

- **Overlay on Wayland.** winit cannot place a window, hide it, give it the keyboard or keep it on top there ([window](https://docs.rs/winit/0.30.13/winit/window/struct.Window.html), [level](https://docs.rs/winit/0.30.13/winit/window/enum.WindowLevel.html)). Open one full-screen window per monitor and show the frozen picture in it. `attributes` in `spyglass-resident/src/screen.rs` uses positions and needs that second way. Layer-shell is better but [missing on GNOME](https://wayland.app/protocols/wlr-layer-shell-unstable-v1), and winit does not offer it.
- **Panel and pins on Wayland.** The compositor chooses their place. Pin is hidden there, because the window could not stay on top (`Capabilities::stay_on_top`).
- **Identity.** The portals remember permissions per application. A program outside Flatpak must first call the [host registry](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.host.portal.Registry.html), before any other portal call, with an ID that matches its `.desktop` file. [One report](https://discourse.nixos.org/t/looking-for-a-gnome-compatible-screenshot-annotation-tool/75964) says that GNOME also refuses the question when the program has no focused window, which is the normal case after a key. Test this first.
- **Places of monitors.** With mixed scaling the size of the portal picture may not equal the sum of the monitors. `work::freeze` refuses a picture that is too small for the monitor list.
- **Clipboard of the studio.** On Linux the program that copied must stay alive to answer. The resident does, the studio does not, so the studio must hand its copy to the resident.
- **Files of other users.** A new file is readable by others on many systems. The contact file with the secret of `link.rs` is written for its owner only. Check the other files in the data folder.

## macOS

| Need | API or crate |
|---|---|
| Still picture | [`SCScreenshotManager`](https://developer.apple.com/documentation/screencapturekit/scscreenshotmanager), macOS 14 or later, through [`screencapturekit`](https://docs.rs/screencapturekit/latest/screencapturekit/) 12 or `objc2-screen-capture-kit`. Its answer comes in a callback: wait for it on the capture thread. |
| Permission | [`CGPreflightScreenCaptureAccess`](https://developer.apple.com/documentation/coregraphics/cgpreflightscreencaptureaccess()) for `access`, `CGRequestScreenCaptureAccess` for `request_access`. A refusal by ScreenCaptureKit becomes `CaptureStop::NotAllowed`. |
| Window list | `SCShareableContent`, which needs the same permission |
| Keys | `global-hotkey`. The manager must be made on the main thread, as the resident already does. |
| Tray | `tray-icon`, also on the main thread |
| Clipboard, passwords | `arboard`; `keyring` with Keychain |
| File dialogs | `rfd`. A program without windows can show them [only from its main thread](https://docs.rs/rfd/latest/rfd/). The separate dialog process of `save_as.rs` does run it there. |
| Trash | [`trashItemAtURL`](https://developer.apple.com/documentation/foundation/filemanager/trashitem(at:resultingitemurl:)) through `objc2-foundation` |
| Start at login | [`SMAppService.mainApp`](https://developer.apple.com/documentation/servicemanagement/smappservice/mainapp), macOS 13 or later |
| Text recognition | `VNRecognizeTextRequest` through [`objc2-vision`](https://docs.rs/objc2-vision/latest/objc2_vision/) |
| No Dock icon for the resident | [`LSUIElement`](https://developer.apple.com/documentation/bundleresources/information-property-list/lsuielement) in its `Info.plist` |

### Known traps

- **Points and pixels.** macOS places monitors in points. Two monitors with different scales have no shared pixel desktop. The backend must lay them out side by side without overlap, see `Monitor::area`. The overlay must then place its windows by monitor `id`, because winit uses other positions. This is the largest change left in the resident.
- **Permission and restart.** macOS may need a restart of the program after the user allows it. The text says so. Newer versions ask again from time to time, see [stack.md](research/stack.md).
- **Dock.** The studio needs a Dock icon and the resident does not, so they need separate bundles, one inside the other.
- **Portable copy.** Writing inside a signed bundle breaks its signature. Offer no portable copy.

## Both

- **Plugin worker.** `spyglass-plugin-client/src/confine.rs` sets no limits outside Windows. Do not turn on WebAssembly plugins there before it does: `setrlimit` with seccomp or bubblewrap on Linux, and the App Sandbox on macOS.
- **Local time.** `utc_offset_minutes` gives 0, so file names use UTC. Use `localtime_r`.
- **Fonts.** The resident looks for common sans-serif fonts below the usual folders. Without any of them there is no text. Ship one font or ask fontconfig.
- **Proxy.** `spyglass-share/src/http/system_proxy.rs` reads the system settings only on Windows.
- **Recording and text recognition** can stay hidden in the first version.

## Packaging and signing

| | Linux | macOS |
|---|---|---|
| Package | Flatpak first, because portals know its identity. Then `.deb` and AppImage. | `.app` in a `.dmg` |
| Rules | Flathub [refuses programs that live only in the tray](https://docs.flathub.org/docs/for-app-authors/requirements), so the studio must be the main program. It wants the source of all dependencies, without network. Build an AppImage on [the oldest system](https://docs.appimage.org/introduction/concepts.html) we support. | [Notarisation](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) needs a Developer ID certificate, the hardened runtime, a secure timestamp and `notarytool`. |
| Cost | None | A paid Apple Developer account |
| Signing | Not needed by the system | A stable identity from the first test build, or the screen permission is lost after each build |

TLS uses OpenSSL on Linux and Security.framework on macOS, through `native-tls`.

## Order of work

1. Linux on X11: capture, window list, keys, tray, clipboard. The closest to Windows.
2. Local time, passwords, file dialogs and trash for Linux.
3. Wayland: portal capture with full-screen overlay windows, then the shortcuts portal. Try KDE first, then GNOME.
4. Limits for the plugin worker, then a Flatpak.
5. macOS: permission and one monitor, then mixed scaling, then bundle, signing and notarisation.

## What needs a real machine

- Every portal question, on GNOME, KDE and one wlroots desktop: focus, remembered answers and refusals.
- Full-screen overlay windows on Wayland with two monitors and fractional scaling.
- Tray and clipboard on GNOME.
- Screen permission, its renewal, and Retina with a normal monitor on macOS.
- Linking, signing and notarisation. A type check finds none of these problems.
- Speed and idle memory: the targets were measured only on Windows.
