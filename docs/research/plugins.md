# Plugin system for Spyglass Capture

Research date: 2026-12-24.

How to read this file:

- **[S]** is a sourced fact, with a link or file path. **[M]** is measured in our own spike. **[J]** is our judgement. **[U]** is unverified.
- Clean-room: ShareX (GPL-3.0) behaviour is described in our own words. Copy no ShareX code.
- Related files: `sharex.md` section 2.9 lists the `.sxcu` fields. `snagit.md` section 6 holds the UX rules, quoted here as "rule 6" and so on.

## Summary

**Recommendation: two tiers behind one set of internal interfaces.** [J]

| Tier | For | How it runs |
|---|---|---|
| 1. Declarative | HTTP destinations, including imported `.sxcu` files | A TOML file that our own code interprets. No plugin code runs. |
| 2. WebAssembly components | Image effects first; text processors and complex destinations later | Wasmtime 48 (long-term support), in a separate worker process that starts on demand |

Separately, the user can set up a "Run a program" action for tools already installed on the computer. That is a user setting, not a plugin type. A plugin package can never contain or start a native program.

Rejected for plugins: native libraries, embedded Lua or Rhai, and downloadable native executables.

Ship tier 1 first. It needs no WebAssembly engine and covers the most common request. Tier 2 follows in the same v1 cycle if its acceptance tests pass (section 6).

---

## 1. Comparison

### 1.1 What ShareX does

| Mechanism | Behaviour | Source |
|---|---|---|
| Built-in uploaders | Found by scanning ShareX's own assembly for subclasses. Each one maps to a fixed enum value. | [S] `ShareX.UploadersLib/UploaderFactory.cs`, `ShareX.HelpersLib/Helpers/Helpers.cs:623` |
| Third-party code plugins | None found. A search of the C# source for assembly loading and plugin managers returned nothing. | [S] Search of commit `9a806ca`, version 22.5.0 |
| Custom uploader (`.sxcu`) | A JSON file that describes one HTTP request and how to read the reply | [S] `CustomUploader/CustomUploaderItem.cs` |
| Importing `.sxcu` | One question: add this uploader, and make it active? The message gives the name and data types. It shows the server only when the uploader has no name of its own. | [S] `ShareX/TaskHelpers.cs:2596` |
| Actions | Start a program with input and output paths, wait for it to exit, then use the output file. The wait has **no timeout**. | [S] `ShareX.HelpersLib/ExternalProgram.cs:113-115` |
| Effect packages (`.sxie`) | A zip with a JSON preset and images. Only image files are unpacked, up to a size limit. No code. | [S] `ShareX.ImageEffectsLib/ImageEffectPackager.cs` |

Lessons [J]:

- A data-only format goes a long way: a community collected 148 `.sxcu` files.
- Fixed enums for destinations make extension awkward. Use string identifiers from the start.
- Name the server before import. Give every external call a timeout.

### 1.2 Versions and maintenance

[S] From the crates.io API and GitHub API on 2026-12-24.

| Crate | Stable version | Released | Licence | State |
|---|---|---|---|---|
| [wasmtime](https://crates.io/crates/wasmtime) | 52.0.1 (support line 48: **48.0.12**, 2026-12-17) | 2026-12-22 | Apache-2.0 with LLVM exception | Very active |
| [extism](https://crates.io/crates/extism) | 1.42.0 | 2026-12-07 | BSD-3-Clause | Active. Embeds Wasmtime 50. Its Rust plugin kit dates from 2025-05. |
| [wasmi](https://crates.io/crates/wasmi) | 2.0.6 | 2026-12-11 | MIT/Apache-2.0 | Active. An interpreter. |
| [wasmer](https://crates.io/crates/wasmer) | 7.6.0 | 2026-12-04 | MIT | Active. Not tested. |
| [abi_stable](https://crates.io/crates/abi_stable) | 0.11.3 | **2023-10-12** | MIT/Apache-2.0 | No commits since that release |
| [stabby](https://crates.io/crates/stabby) | 72.1.16 | 2026-07-20 | EPL-2.0 or Apache-2.0 | Active |
| [libloading](https://crates.io/crates/libloading) | 0.9.1 | 2026-11-13 | ISC | Active |
| [mlua](https://crates.io/crates/mlua) | 0.12.3 | 2026-11-22 | MIT | Active |
| [rhai](https://crates.io/crates/rhai) | 1.27.0 | 2026-10-21 | MIT/Apache-2.0 | Active |
| [rmcp](https://crates.io/crates/rmcp) (MCP SDK) | 3.17.0 | 2026-12-22 | Apache-2.0 | Active |

These licences are permissive. For stabby, choose the Apache-2.0 option.

**Why Wasmtime 48 and not 52.** Versions divisible by 12 are supported for 24 months, others for 2 months. ([Release policy](https://docs.wasmtime.dev/stability-release.html)) [S] Version 48.0.0 was published on 2026-08-20, so support should run to about August 2028. [J] The [Zed editor](https://github.com/zed-industries/zed/blob/main/Cargo.toml) also uses version 48 with components for its extensions. [S]

### 1.3 Options against the criteria

Ratings are [J], based on the sources above and the measurements in 1.4.

| Criterion | WASM component | External process, JSON over stdio | Native library | Lua / Rhai | Declarative |
|---|---|---|---|---|---|
| Security | Strong: no access except what we import. Engine bugs remain. | Weak: full user rights unless we add an OS sandbox | None: full access to our process | Medium: we must remove unsafe functions ourselves | Strongest: no code |
| One file for all platforms | Yes | No for compiled programs. Scripts need a runtime. | No | Yes | Yes |
| Languages | Rust, C/C++, JavaScript, Python, Go, C# and others ([list](https://component-model.bytecodealliance.org/language-support.html)) | Any | Rust or C | One | None needed |
| Ease for a beginner | Medium: needs a build step | Medium | Hard | Easy | Easiest |
| Crash isolation | Good; complete with a worker process | Complete | None | Good for script errors | Complete |
| 4K image speed | Good | Good | Best | Poor for per-pixel work in Rhai | Not applicable |
| Size cost | Highest, but outside the main program | Near zero | Near zero | Low | Near zero |
| Stable versions | Typed interface with version numbers | Good, by our own discipline | Fragile | Good, by our own discipline | Good |
| Own user interface | Declared settings, drawn by us | Same | Tied to our GUI version | Same | Same |

Points that decided it:

- **Native libraries fail on safety.** A crash takes the app down. stabby detects a mismatch between compiler versions but does not guarantee compatibility, and its loader methods are still `unsafe`. ([docs](https://docs.rs/stabby/latest/stabby/)) [S]
- **External programs cannot offer honest permissions.** We could show "no internet access", but could not enforce it without a separate sandbox on each OS. [J]
- **MCP does not fit image work.** It sends images as base64 text inside JSON ([tools specification](https://modelcontextprotocol.io/specification/2026-07-28/server/tools)). [S] That adds about a third to the size, and the protocol is designed for AI models. An MCP bridge could be a later feature.
- **Extism** has kits for many languages. It would add another layer over Wasmtime, on a version with short support. Its readme does not mention the component model. We prefer typed interfaces. [J]
- **Scripting** is the closest alternative for ease of writing. It ties authors to one language, and typed WebAssembly interfaces already allow JavaScript and Python.

### 1.4 Spike measurements

[M] Location: `scratchpad\plugin-spike` in this session's temporary folder. It is not part of the project and may be deleted.

- Image: 3840 x 2160 RGBA, 33.2 MB. Every inverted image was compared with the expected result.
- Machine: AMD Ryzen AI 7 350, 8 cores, 31 GB, Windows 11. Rust 1.99.1, release build, thin LTO, stripped.
- **Other builds were running, with CPU load between 85% and 100% when sampled.** Treat times as pessimistic and rough. Sizes are exact.

**Time, median**

| Step | Result |
|---|---|
| Invert, native code in our process | 4 to 6 ms |
| Box blur, native | 47 to 65 ms |
| Load native library / round trip | 21 ms / 4 ms |
| WASM: compile a 25 KB component | 16 to 17 ms (11 ms for the SIMD build) |
| WASM: load the precompiled version | 0.2 ms |
| WASM: create a fresh instance | under 0.1 ms |
| WASM: invert, whole image copied in and out | 37 to 42 ms (31 ms with SIMD) |
| WASM: invert, in bands of 128 rows | 42 to 44 ms (**27 ms with SIMD**) |
| WASM: box blur, in bands | 168 to 169 ms (117 ms with SIMD) |
| wasmi interpreter: invert, round trip | 116 ms |
| External process: start and first reply | 20 to 55 ms; the slowest took 1.7 s and 6.9 s |
| External process: round trip through pipes | 59 to 63 ms |
| External process: round trip through a mapped file | 29 to 31 ms |
| Loop of 8.3 million steps: Lua / Rhai | 160 ms / 2,142 ms |

**Program size added** (base program 333,824 bytes)

| Addition | Extra bytes | Extra after LZMA compression |
|---|---|---|
| Wasmtime 48 with compiler | 13,062,144 (13.1 MB) | 3.0 MB |
| Wasmtime 48, precompiled files only | 1,036,288 (1.0 MB) | 0.3 MB |
| wasmi 2.0.6 | 1,890,816 (1.9 MB) | 0.5 MB |
| Rhai | 3,142,656 (3.1 MB) | 0.7 MB |
| Lua 5.4 through mlua | 352,256 (0.35 MB) | 0.1 MB |
| libloading | 9,216 | about 0 |

**Memory:** process memory rose by about 24 to 26 MiB after compiling the test component repeatedly. With precompiled files it rose by less than 1 MiB before image work.

**Misbehaviour, all inside one host process that kept running:**

| Test plugin | Result |
|---|---|
| Writes outside its memory | Stopped with "out of bounds memory access" |
| Endless loop | Stopped after 500 ms by our timer |
| Allocates without end | Failed at our 256 MB limit |

Not measured: Extism (the build exceeded its time limit), JavaScript or Python plugins, and the full path from main program to worker to WASM and back. Adding the pipe and SIMD figures suggests about 90 ms per simple effect with the worker already running. [J]

### 1.5 Why a separate worker process

A WASM sandbox inside the main program would be simpler. Three facts argue against it.

1. **Engine bugs are real.** Wasmtime published several critical advisories in 2026, including [a Cranelift jump-offset overflow](https://github.com/bytecodealliance/wasmtime/security/advisories/GHSA-wpp4-fx5c-2pjv) (4 December), [a spill-slot overflow](https://github.com/bytecodealliance/wasmtime/security/advisories/GHSA-grwg-pjfq-cww7) (4 December) and [a stack buffer overflow in async components](https://github.com/bytecodealliance/wasmtime/security/advisories/GHSA-32h6-97mm-8q3c) (2 October). [S] Many published issues let a guest abort the host. The number also reflects active auditing. [J]
2. **Memory.** The engine's roughly 25 MiB would use much of the 60 MB idle target in rule 12. A worker that exits when unused costs nothing at idle.
3. **Start-up.** The main program does no plugin work before the overlay appears, which protects the 100 ms target.

Rules for the worker [J]:

- Ship it as a second executable, so the main program stays small. Start it on first use. Stop it after 60 seconds without work.
- Import only our own interfaces. **Do not link WASI**, the standard set for files, network and clocks. This avoids its file-sandbox bugs, such as [this Windows escape](https://github.com/bytecodealliance/wasmtime/security/advisories/GHSA-f2pq-268w-886c). [S]
- Turn off features we do not use: async components, garbage collection, threads and the Winch compiler.
- The worker needs no files and no network. On Windows, run it in an [AppContainer](https://learn.microsoft.com/en-us/windows/win32/secauthz/appcontainer-isolation), which restricts both. [S] The effort for this, and for the Linux and macOS equivalents, is [U].
- Do not cache compiled code in v1. Loading a cached file is `unsafe`, because a changed file can run arbitrary code ([docs](https://docs.rs/wasmtime/latest/wasmtime/struct.Module.html)). [S] Compiling a small plugin is fast enough.

### 1.6 What would change this recommendation

| If this happens | Then |
|---|---|
| Tier 1 covers nearly all requests after release | Delay tier 2; it is the larger cost |
| Authors find WASM tooling too hard in a trial with 3 to 5 people | Add one bundled scripting plugin type, running inside the same worker |
| A strong need appears for tools that cannot run in WASM, such as large native AI models | Add an external-process tier with a clear "full access" warning |
| The installer must shrink sharply | Ship the worker as an optional download, or test wasmi |
| Wasmtime security updates prove too frequent to follow | Reconsider wasmi inside the worker |

---

## 2. Extension points

All choices are [J].

| Extension point | Decision | Reason |
|---|---|---|
| **Destinations**, simple HTTP | **v1**, tier 1 | Highest demand, no code, and it allows `.sxcu` import |
| **Destinations**, multi-step or OAuth | **Later**, tier 2 | Needs brokered network, token storage and a sign-in flow. Our own built-in destinations should prove the interface first. |
| **Image effects** | **v1**, tier 2 | Pure image in, image out. Needs no permissions, so it is the safest first use of plugin code. |
| **After-capture actions** | **v1, limited** | A saved sequence of existing steps: effect, save, copy, share. A plugin adds steps by adding effects or destinations. Plugins cannot add a free-form action in v1. |
| **"Run a program"** | **v1**, user setting | Matches ShareX actions for expert users. Only the user can create one, never a package or an import. |
| **OCR and text processors** | **Later**. Text processors come first. | Text in, text out is simple, but built-in OCR must exist first. OCR engines need large models and hardware access that this sandbox does not offer. |
| **Editor tools** | **Later**, and only as parameterised shapes or stamps | Interactive tools need stable canvas, undo and input interfaces. Freezing those before the editor exists would block our own work. |
| **Capture sources** | **Never** for plugins | Needs low-level screen access on each OS, runs in the 100 ms path, and is the most sensitive permission possible. Built-in modules only. |
| **Custom windows or panels** | **Never** in the form of raw GUI code | It would tie plugins to one GUI toolkit version. Plugins declare settings and we draw them. |
| **Background or start-up plugins** | **Never** | Conflicts with rule 12, and users could not see what is running |

Limits that keep rule 5 (panel within 300 ms) and rule 7 (no capture lost):

- The original capture is saved before any plugin runs.
- Plugin work never delays the overlay or the after-capture panel. The panel appears with the original image, and the processed image replaces it when ready.

---

## 3. Specification

### 3.1 Package and folders

A package is a zip file with the extension `.spyglass-plugin`.

```text
com.example.warm-tint.spyglass-plugin
  plugin.toml         required
  plugin.wasm         only for tier 2
  icon.png            optional, at most 256 KB
  LICENSE.txt         recommended
```

Installed files on Windows. Linux and macOS use their usual application data folders.

```text
%LOCALAPPDATA%\SpyglassCapture\
  plugins\<id>\<version>\      unpacked package, never edited
  plugins-state.json           enabled state, granted permissions, file hashes
  plugin-settings\<id>.json    user settings, without secrets
Windows Credential Manager     secrets, one entry per plugin and field
```

Unpacking accepts only the file names above. It rejects absolute paths, `..`, links, more than 32 files, and more than 64 MB unpacked.

### 3.2 Manifest

Example of tier 1:

```toml
manifest = 1                       # format version
id = "com.example.images"          # permanent, reverse domain name
name = "Example Images"
version = "1.2.0"
api = "1.0"                        # lowest host API needed
publisher = "Example"              # shown as "not verified" in v1
description = "Uploads images to example.com"

[[destination]]
id = "upload"
accepts = ["image/png", "image/jpeg"]
visibility = "anyone-with-link"    # shown before the first upload

[destination.request]
method = "POST"
url = "https://api.example.com/upload"
body = "multipart"
file_field = "file"
headers = { Authorization = "Bearer {secret:api_key}" }

[destination.response]
link = "{json:data.url}"
delete_link = "{json:data.delete_url}"
error = "{json:error.message}"

[[setting]]
id = "api_key"
type = "secret"
label = "API key"
```

Example of tier 2:

```toml
manifest = 1
id = "com.example.warm-tint"
name = "Warm Tint"
version = "1.0.0"
api = "1.0"
publisher = "Example"
wasm = "plugin.wasm"

[[effect]]
id = "warm"
label = "Warm tint"

[[setting]]
id = "strength"
type = "slider"
label = "Strength"
min = 0
max = 100
default = 40
```

Setting types in v1: `text`, `secret`, `toggle`, `choice`, `slider`, `color`. We draw every control, so plugins follow our theme, scaling and accessibility.

Unknown fields cause a clear error. A plugin must not appear to work while a requested feature is ignored.

### 3.3 Host API sketch

This is a sketch in WIT, the interface language for WASM components. The spike used a simpler version of the same design.

```wit
package spyglass:plugin@1.0.0;

interface host {
  /// Image owned by the host. Pixels are 8-bit RGBA, sRGB, straight alpha.
  resource bitmap {
    width: func() -> u32;
    height: func() -> u32;
    read-rows: func(y: u32, count: u32) -> list<u8>;
    write-rows: func(y: u32, rgba: list<u8>) -> result<_, string>;
  }
  /// Returns false when the user has cancelled.
  progress: func(percent: u8) -> bool;
  log: func(message: string);
}

interface settings {
  variant value { text(string), number(f64), toggle(bool), color(u32) }
  get: func(id: string) -> option<value>;
}

world image-effect {
  import host;
  import settings;
  use host.{bitmap};
  record problem { user-message: string, detail: string }
  /// The host creates `output`. In v1 it has the same size as `input`.
  export apply: func(effect: string, input: borrow<bitmap>,
                     output: borrow<bitmap>) -> result<_, problem>;
}
```

Later worlds: `text-processor` and `destination`. A destination calls `host.send-request`. The main program performs the request and inserts secrets, so the plugin never sees them.

Design choices [J]:

- **Bands instead of whole images.** An 8K image is about 133 MB. Reading rows keeps plugin memory small, and in the spike it was as fast as a full copy.
- **Separate input and output.** A failed effect cannot leave a half-changed picture.
- **One fresh instance per call.** Creation took under 0.1 ms, and no data leaks between captures.
- **Moving pixels to the worker.** Start with pipes, which are simple and portable. Move to shared memory if the pipe cost matters.

### 3.4 Version rules

1. `manifest`, `api` and the plugin's own `version` are separate numbers.
2. Within API 1.x we only add. We never change the meaning of an existing item.
3. API 2 gets its own interface package. The host supports API 1 for at least 12 months after API 2 ships.
4. The first public API is labelled 0.x and may change. It becomes 1.0 only after two built-in effects, one outside author and one non-Rust plugin have used it.
5. Keep a set of old compiled plugins and run them in every build.
6. If a plugin needs a newer API, say "This plugin needs a newer version of Spyglass". Do not show version numbers first.

Zed is a precedent: it publishes a [table](https://github.com/zed-industries/zed/blob/main/crates/extension_api/README.md) of which API versions work with which editor versions, and keeps the oldest ones working. [S]

### 3.5 Permissions

The host works out permissions from the manifest. Authors cannot supply their own wording for them.

| Permission | v1 | Text shown to the user |
|---|---|---|
| None (image effect) | Yes | "Can change the images you use it on. Cannot access the internet or your files." |
| `network: <host>` | Tier 1 only | "Sends the captures you choose to **api.example.com**." |
| `secret` | Tier 1 only | "Asks for your API key and stores it in Windows Credential Manager." |
| Files, clipboard, screen, programs | Never offered | Not applicable |

Example of the install window:

```text
Add "Example Images"?
From: Example (not verified)

  Sends the captures you choose to api.example.com
  Anyone with the link can see what you upload
  Asks for an API key

Nothing is sent until you choose Share.

[ Add ]   [ Cancel ]        Show details
```

Rules:

- Installing never changes the default destination and never uploads anything. The first upload through each destination names the server and asks (rule 6).
- The server name comes from the actual URL, not from the plugin's name. Show international names in their encoded form if they could mislead.
- Every redirect must stay on an approved host. Otherwise the request stops. Secrets are never forwarded to another host.
- HTTPS is required. Plain HTTP needs a separate warning, except on the local machine.
- Block requests to private network addresses unless the user approves that exact host. This matters because imported files may be hostile.
- If an update needs more permissions, the old version stays active until the user agrees (rule 15).
- "Not verified" is the honest text in v1. File hashes detect later changes, not a dishonest author. Signing comes with a plugin catalogue.

### 3.6 Install, enable, disable, remove

| Action | Behaviour |
|---|---|
| Install | Double-click, drag onto the app, or "Add from file". Check the package, show the window above, unpack to a temporary folder, then rename into place. A failure leaves nothing behind. |
| Enable or disable | One switch per plugin, effective at once, without a restart. A disabled plugin keeps its settings. |
| Update | Manual in v1: install a newer file. Keep one older version for "Go back to previous version". |
| Remove | Deletes files and settings and offers to delete secrets, selected by default. Presets that used it show "Plugin removed" and skip nothing silently. |
| Safe mode | "Start without plugins" is available from the tray menu and as a command-line option |
| Catalogue | Later. In v1 there is no download from inside the app and no automatic update. |

### 3.7 Failures and time limits

| Situation | Behaviour |
|---|---|
| Effect takes longer than 1 second | Show progress and Cancel |
| Effect takes longer than 15 seconds | Stop it. Keep the original image. Offer "Try again with more time". |
| Upload | 15 seconds to connect, 60 seconds without progress. No fixed total limit, because files differ in size. |
| Memory | 256 MB per effect. Limit the size of each block passed between host and plugin. |
| Plugin error or crash | "Warm Tint could not finish. Your capture is safe." Details go to the log. |
| Worker crash | Restart it once for the next request. Never repeat the failed one automatically. |
| Three failures in a row | Pause the plugin and offer "Turn off" or "Keep trying" |
| Upload failure | Never retry a POST automatically: it could publish the image twice |
| Effect fails inside an automatic sequence | **Stop before any share step.** Otherwise a failed redaction could publish the original image. |
| Reply too large | Read at most 1 MB of an upload reply |

Logs never contain image data, secrets or full upload links.

---

## 4. Built-in features on the same interfaces

[J] unless marked.

PortsideDB uses a macro that turns one list into an enum, a struct and the open/show routing (`PortsideDB\src\pg_tools.rs:38-62,109`), with menu entries in a separate table (`:138`). [S] What to take from it:

- **Copy:** one registration list, a snapshot of context passed in when a tool opens (`ToolContext`), and requests returned as values (`ToolAction`) instead of tools changing the main window.
- **Do not copy:** the closed enum. Plugins are found at run time, so identifiers must be strings such as `builtin.blur` or `com.example.warm-tint/warm`. Its separate hand-written "unfinished work" list (`:66-107`) also shows how a second list can fall behind. Use one trait method instead.

Proposed core interfaces:

```rust
pub struct Descriptor { id: ItemId, label: String, icon: Icon,
                        settings: Vec<SettingSpec>, origin: Origin }

pub trait ImageEffect: Send + Sync {
    fn descriptor(&self) -> &Descriptor;
    fn apply(&self, input: &Bitmap, output: &mut Bitmap,
             settings: &Values, job: &Job) -> Result<(), PluginProblem>;
}

pub trait Destination: Send + Sync {
    fn descriptor(&self) -> &Descriptor;
    fn accepts(&self, kind: &MediaType) -> bool;
    fn send(&self, item: &Export, settings: &Values,
            job: &Job) -> Result<Shared, PluginProblem>;
}
```

- `Job` carries cancel, progress and the time limit.
- Three implementations fill one registry: native Rust, `HttpManifest` (tier 1) and `WasmPlugin` (tier 2). Menus, presets, history and settings use only the registry.
- Ship simple built-in HTTP destinations as embedded tier 1 manifests. This tests the format daily.
- Ship at least one effect in both native and WASM form in the test suite, and compare the results.
- Built-ins may be faster, because they skip the worker. They must not get extra buttons or menu positions. `Origin` is visible only on the Plugins page and in permission questions.

**Suggested module boundaries:** `core` (images, registry, traits, jobs), `capture`, `editor`, `destinations` (including the manifest interpreter), `plugin-client` (packages, permissions, worker connection), `plugin-worker` (Wasmtime, separate executable) and `app` (GUI). Only `app` may depend on the GUI toolkit. Only `plugin-worker` may depend on Wasmtime.

---

## 5. Importing `.sxcu` files

**Feasible, and worth doing in the first release.** The format is small and declarative. [J]

We analysed all 148 `.sxcu` files in the [ShareX/CustomUploaders](https://github.com/ShareX/CustomUploaders) repository. It was archived in 2022 and has no stated licence, so do not bundle or redistribute its files. [M]

| Finding | Count of 148 |
|---|---|
| Valid JSON | 148 |
| Old `$...$` syntax used | 138 |
| Version 13.7.1 or lower, so conversion rules apply | 148 |
| Body: multipart / JSON / none / binary / URL-encoded | 127 / 10 / 9 / 1 / 1 |
| Files using `json` / `input` / `regex` | 99 / 44 / 17 |
| Files using the removed `RegexList` field | 17 |
| Plain `http://` address | 34 |
| Files that ask the user for input | 1 |
| Advanced JSONPath (filters, wildcards) | 0 |
| Field names that suggest a key or token | 37 |

These files are from 2022 or earlier. Newer files may use other features, and many of the services may no longer exist.

**Import plan**

| Part | Support |
|---|---|
| Fields | All 15 current fields, plus `RegexList` from older files |
| Destination types | Image, text and file. URL shorteners and URL sharing: explain that they are not supported yet. |
| Functions, first release | `json` (simple paths), `regex`, `response`, `responseurl`, `header`, `filename`, `input`, `base64`, `random` |
| Functions, later | `xml`, `select`, `inputbox`/`prompt`, `outputbox` |
| `%` name tokens | Common date, time and random tokens. Reject others by name. |
| Older syntax | Convert `$...$`. Follow ShareX in rejecting version 12.3.1 and older. |

**Import steps:** parse, convert to our manifest, move likely secrets to the credential store, show the normal install window with the real server name, and offer "Send a test image". The test image is a built-in sample, never a user's capture.

**Risks to handle:**

- A `.sxcu` file can contain someone else's credentials, or send captures to an unexpected server. ShareX's own [blog](https://getsharex.com/blog/how-to-upload-screenshots-automatically/) advises inspecting files before import. [S, from a search summary]
- .NET and Rust regular expressions differ. The Rust `regex` crate has no look-around, which ShareX's own examples use. Use a backtracking engine with a step limit, or report the pattern as unsupported.
- If any part is unsupported, refuse the import and name the part. Do not import a file that only half works.

Export to `.sxcu` is not planned. `.sxie` effect presets are possible later, but they refer to ShareX's own effect names, so results would rarely match.

---

## 6. Smallest version worth shipping

### Step A: ship first

- The registry and both traits, used by all built-in effects and destinations.
- Tier 1 manifests, package install, the permission window, enable, disable and remove.
- `.sxcu` import.
- No WebAssembly, no catalogue, no automatic updates.

| # | Acceptance test |
|---|---|
| A1 | A user with no technical knowledge installs a sample package and shares an image within 2 minutes, without help |
| A2 | Installing a package produces no network traffic and does not change the default destination |
| A3 | A test server that redirects to another host receives the upload; the other host receives nothing |
| A4 | An imported `.sxcu` with a JSON reply gives the correct link on a local test server. At least 90% of the image, text and file uploaders in the 148-file sample convert without error. |
| A5 | A package with `../` paths, a link, or excessive unpacked size is refused and leaves no files |
| A6 | After removal, no files or settings remain. Secrets are gone if the user chose that. |
| A7 | Secrets do not appear in settings files, logs or error messages |
| A8 | With 20 packages installed, the overlay still appears within 100 ms (95th percentile). Start-up is at most 20 ms slower than with none. |
| A9 | A server that never answers can be cancelled, and the capture is still saved |

### Step B: image effects in WASM

- The worker process, the `image-effect` world, declared settings, and a Rust template project.

| # | Acceptance test |
|---|---|
| B1 | The same `.wasm` file gives the same result on Windows and Linux |
| B2 | A 4K invert finishes within 150 ms with the worker running, and within 500 ms including worker start, on an idle reference machine |
| B3 | Endless loop, memory hog, invalid access and forced worker kill: the app keeps running, the original image is intact, and a clear message appears |
| B4 | A plugin that imports anything outside our API is refused at install |
| B5 | With no plugin in use, no worker process exists and the main program's memory is unchanged |
| B6 | A failed effect in a sequence prevents the share step |
| B7 | The compressed installer grows by at most 5 MB |
| B8 | A plugin built against the first 0.x API still loads in a later host with the same API |
| B9 | A new author builds and runs the template in 30 minutes. One JavaScript or Python effect also works. |

Do not start on text processors or programmable destinations until step B has been in use for one release.

---

## 7. Risks and unverified points

### Risks

| Risk | Response |
|---|---|
| Wasmtime needs frequent updates: 48.0.0 to 48.0.12 took four months | Automate the version check and rebuild. Rule 15 already exempts security fixes from the 14-day limit. |
| Users trust a harmful destination | No sandbox prevents this: the user agreed to send the image there. Show the real server and visibility, and ask before the first upload. |
| The API is frozen too early | Keep 0.x until the conditions in 3.4 are met |
| Few people write plugins | Step A has value even without authors, through `.sxcu` import and our own destinations |
| JavaScript and Python plugins are large. The JavaScript engine alone adds [about 8 MB](https://github.com/bytecodealliance/ComponentizeJS). [S] | Measure compile time. Add a safe compile cache if needed. |
| Python and JavaScript builds normally expect WASI | Both tools document a way to leave it out: [`--stub-wasi`](https://github.com/bytecodealliance/componentize-py) and [`disableFeatures`](https://github.com/bytecodealliance/ComponentizeJS). [S] Not tested. |
| Windows on Arm: Wasmtime lists it as [tier 3](https://docs.wasmtime.dev/stability-tiers.html), its lowest support level; Windows and Linux on x86-64 are tier 1 [S] | Ship tier 1 plugins only on Arm until tested |

### Unverified

- Behaviour on Linux and macOS. The spike ran only on Windows.
- Timings on an idle machine, with HDR or 10-bit images, and with images larger than 4K.
- The worker inside an AppContainer, including pipes and shared memory. Linux and macOS sandboxing.
- Total time from the main program through the worker and back.
- Whether Wasmtime 48 accepts a plugin built for API 1.0 when the host offers 1.1. Test this before publishing 1.0.
- Virus scanner behaviour. The slow process starts in 1.4 might come from scanning, but we did not check the cause.
- How well users understand the permission texts. Only a user test can show that.
- Whether `.sxcu` files from 2023 and later match the sample.

WASI 0.3 was released on [11 June 2026](https://wasi.dev/releases/wasi-p3) and is on by default from Wasmtime 46. [S] We do not need it: our plugins use only our own interfaces.
