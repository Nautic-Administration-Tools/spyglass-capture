# Plugins

Decision and evidence: [research/plugins.md](research/plugins.md). That file holds the full manifest format, permission texts, failure table and acceptance tests. This page is the summary to build from. Where the two differ, this page is right: the engine and the effect API changed after the research.

## Two tiers, one registry

| Tier | Adds | How it runs |
|---|---|---|
| 1. Manifest | Web destinations, including imported `.sxcu` files | A `plugin.toml` that Spyglass interprets. No plugin code runs. |
| 2. WebAssembly | Image effects | A plain WebAssembly module in `spyglass-plugin-worker`, a separate program started on demand, without file or network access |

Built-in effects and destinations are registered through the same traits and appear in the same menus. A plugin can never add native programs, capture sources or its own windows. "Run a program" is a setting that only the user can create.

## Rules that must not be weakened

1. The original capture is saved before a plugin sees it.
2. Installing a plugin sends nothing and changes no default.
3. The permission window shows the real server from the address, not the plugin's own claim.
4. Requests stop when redirected to a server that was not approved. Secrets go to no other server.
5. If an effect fails in an automatic sequence, stop before any share step. A failed redaction must not publish the original.
6. A POST is never retried automatically.
7. Unknown manifest fields are an error.

## Connections

- Encryption and certificate checks are those of Windows, with TLS 1.2 or later. A certificate that a company installed in Windows works. Until 24 December 2026 this was aws-lc-rs, which made a test program 6.19 MB instead of 4.05 MB. Two properties changed: key exchange that resists quantum computers now depends on the Windows settings, and was not used in our test on Windows 11. A withdrawn certificate is recognised only when Windows already knows about it.
- A proxy comes from `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY`, or else from the Windows settings, including a script. A plugin cannot choose one. Every upload asks the proxy for a direct line (`CONNECT`), so it sees the server name but not the content of an encrypted upload. Many proxies refuse that for `http://` addresses. Supported: HTTP proxies without a login, or with a name and password in the environment. Not supported: SOCKS and Windows logins.
- When a proxy refuses, sharing stops. Nothing goes around it.
- **Private addresses with a proxy.** Without a proxy, Spyglass checks the address that it really connects to. With one, the proxy looks up the name, so that is impossible. What remains: addresses written as a private number need approval, names that this computer finds at a private address need approval, and this computer itself never goes through the proxy. A name that only the proxy can find may lead to a server inside the company network without a question.
- After the last byte of the capture, a server has 3 minutes for its whole reply, and patterns in a manifest have 10 seconds to find the link.

## Engine for effects

Decided on 24 December 2026: **wasmi 2.0.6**, an interpreter, instead of Wasmtime. The owner wants the app as small as possible, and simple effects are fast enough. Effects are plain WebAssembly modules with eight host functions, not components. Authors read [plugin-authoring.md](plugin-authoring.md).

| | wasmi | Wasmtime 48 |
|---|---|---|
| Size | 1.48 MB for the whole worker program | 13.1 MB added to a program |
| Compiler that generates machine code | None. This removes the kind of bug behind the critical 2026 advisories. | Cranelift |
| Component model and WASI | No | Yes |
| 4K invert | 113 ms | 42 to 44 ms |
| 4K box blur | 756 ms | 168 to 169 ms |

The figures are not an exact comparison. For wasmi they are medians of the whole path from client to worker and back, on 24 December 2026. For Wasmtime they come from the research, run inside one process with another blur. The processor (Ryzen AI 7 350) was at 85 to 100% load from other builds in both cases.

More wasmi figures, for a 3840 x 2160 image:

| Measurement | One call | Parallel parts |
|---|---|---|
| Invert | 160 ms | 113 ms |
| Tint | 654 ms | 180 ms |
| Box blur, radius 8 | 2,843 ms | 756 ms |

- Start to first reply: 229 ms (156 to 2,466 ms). Start and 4K invert: 269 ms.
- Worker memory: about 1 MB private while it waits, and at most 74 MB while it works. The two copies of the image take 66 MB of that.
- Reconsider the engine if real effects regularly need more than a few seconds, or if authors need the component model.

Repeat the measurement with `cargo run --release -p spyglass-plugin-worker --example measure`.

## How effects run

- `spyglass-plugin-client` starts the worker with the first request and offers each effect as an `ImageEffect`. It does not contain the engine.
- The worker ends after 60 seconds without work, and at once when Spyglass stops. It gets no environment variables, and it does not use files or the network. On Windows a job object limits its memory for each request, forbids other programs, the clipboard and other windows, and ends it with Spyglass, also after a crash. The operating system does not block files and the network yet: an AppContainer is still to do.
- Each call gets a fresh instance. An effect with `parallel = true` gets parts of 64 rows, on up to 8 threads.
- Limits: 15 seconds, 256 MB, blocks of at most 1 MB, and modules of at most 16 MB. The worker obeys the limits and Cancel itself. If it does not react within 1 second, the client ends it.
- A failed request is never repeated. The next request starts a new worker if necessary. After three failures in a row, the plugin is paused.
- `Candidate::check_effects` asks the worker to inspect a module before installation. `Plugins::install` refuses effects that were not checked. `register_effects` adds the installed ones to the registry, and the file hash is compared at each use.
- A plugin with effects needs `api = "0.1"`. An `[[effect]]` has `id`, `label` and the optional `parallel`.

## Order of work

- **Step A:** registry, manifests, packages, permission window, `.sxcu` import.
- **Step B:** worker and WebAssembly effects. The worker, client, installation and tests are built. The app does not use them yet, and the Rust template has not been built for WebAssembly. The API stays at 0.x until an outside author has used it.
