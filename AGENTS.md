# Spyglass Capture project goals

Use these goals to guide the current request. New user instructions take precedence. Preserve the goals across releases and update the status below when implementation or verification changes.

## Product direction

Build an independent, user-friendly Rust successor to ShareX: its power without its complexity. Snagit is the second reference, for how easy capture, editing and sharing should feel. Spyglass Capture belongs to the Nautic Administration Tools (NAT), with Signalmast Terminals (earlier Harbor Term) and Portside DB, and follows their modular structure.

- **Friendliness decides.** ShareX has about 737 settings and 79 settings pages. When power and simplicity conflict, choose the simple default and keep the power behind one Advanced switch. Follow the rules in [docs/ux.md](docs/ux.md).
- **Windows first.** Linux and macOS come later. Keep operating-system calls inside `spyglass-platform` and keep the other crates portable.
- **As small as possible.** A tiny resident program waits in the tray and handles capture. The GPU-rendered studio starts only when needed and leaves no memory behind. Check size and idle memory in every iteration.
- **Plugins are a first-class feature.** Built-in effects and destinations use the same registry as plugins. See [docs/plugins.md](docs/plugins.md).
- **Private by default.** Nothing leaves the computer without a clear action. No capture or edit is lost.
- **Functions of ShareX, editor of Snagit.** The owner asked for this on 25 December 2026. The order and what is left out are in [docs/roadmap.md](docs/roadmap.md).
- **Source on GitHub, app in the Store.** The owner decided this on 29 December 2026. The ready-made app comes only from the Microsoft Store, free while in beta and paid afterwards. Anybody may still build, change and share Spyglass under the GPL.

## Licence and sources

The owner chose GPL-3.0 on 24 December 2026. See [LICENSE](LICENSE).

- ShareX is also GPL-3.0, so its code may be ported. Keep its copyright notice in each ported file, say what changed, and list the file in `docs/third-party.md`. Prefer a fresh design where ShareX is hard to use or tied to Windows.
- Check the separate licence of any ShareX asset, model or preset before using it.
- Snagit is proprietary. Describe its behaviour only, and copy no TechSmith text, artwork, stamps or templates.
- Every dependency must be compatible with GPL-3.0. `reference/` is for study and is never packaged.

## Working method

1. Read [docs/architecture.md](docs/architecture.md) before adding code, and put it in the crate that owns the subject.
2. Keep files under about 600 lines. Split a feature into `x.rs` plus an `x/` folder, as Signalmast Terminals does.
3. Only `spyglass-app` and `spyglass-editor` may depend on egui. `spyglass-resident` must not pull in egui, OpenGL, SQLite or an HTTP client. Only `spyglass-platform` may call the operating system. Only `spyglass-plugin-worker` may depend on the WebAssembly engine, wasmi.
4. Long work runs as a cancellable job, never on the UI thread.
5. Every user action is one entry in the command list, so menus, hotkeys, tray and search stay in step.
6. Test the behaviour, inspect screenshots for UI changes, and record evidence in [docs/progress.md](docs/progress.md). State what was not tested.

## Working baseline

See [docs/progress.md](docs/progress.md) for what exists and what was verified. Verify current files before relying on it.

## Delivery

Every change that users notice gets a line in [CHANGELOG.md](CHANGELOG.md), under "Next release" until the version is set. The About page shows that file. Before publishing a version, name its section `## <version> beta` and bring [README.md](README.md) up to date. With each published version, draft a short post about it for https://ko-fi.com/mimocode and give it to the owner: Ko-fi has no way for programs to post.

Publish a version through Partner Center, see [docs/store.md](docs/store.md). GitHub gets only the source code: never make a release there or upload a built file. No workflow or tag publishes anything.

Finished work always ends with a build: run `pwsh scripts/package.ps1` after the checks pass, and give the owner the path of the new `spyglass.exe`.

Protect the user's captures, settings and secrets. Tests use temporary folders, never the real data folder. Write settings atomically and report unreadable files instead of resetting them. Use fictional content in screenshots. Automated runs must not upload anything to an outside service.
