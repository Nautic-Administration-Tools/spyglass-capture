# Development

Needs Rust 1.99 or later with the MSVC build tools on Windows. The packaging also needs PowerShell 7 and Python 3. Run `cargo fetch --locked` once before it, because the list of licences reads every library without the internet.

```powershell
cargo run -p spyglass-resident   # tray program
cargo run -p spyglass-app        # studio
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
pwsh scripts/package.ps1         # programs in dist\, installer and zip in dist\release\
```

Tests that touch the clipboard or the credential store are marked `#[ignore]`. Run them on purpose, one at a time.

Check portability without running it:

```powershell
cargo check --workspace --target x86_64-unknown-linux-gnu
```

`SPYGLASS_DATA_DIR` moves settings and history to another folder. Use it for every manual test. `SPYGLASS_CAPTURE_DIR` moves the captures, whatever the settings say.

Build the resident for a release with `cargo build --profile small -p spyglass-resident --locked`. It is about 0.8 MB smaller.

The packaging downloads Inno Setup once, checks its checksum and keeps it in `target`. The installer asks the program itself to quit and to change the start with Windows: `spyglass --installer quit | start-on | start-off | remove`. See `crates/spyglass-resident/src/setup.rs`. Without windows: `Spyglass-Capture-Setup.exe /VERYSILENT /STARTUP=yes` or `no`.

**A new version:** change the version in `Cargo.toml` and the changelog, and push. The app is published through the Microsoft Store only, see [The Microsoft Store](store.md). GitHub holds the source code, and no tag publishes anything there. A program or installer that you build yourself is not signed.

`reference/ShareX` is a study copy of a GPL-3.0 project. It is not part of the build or the packages. See Licence and sources in [AGENTS.md](../AGENTS.md).

The Linux check of crates with C code (SQLite, TLS) needs `x86_64-linux-gnu-gcc`. Automated work must not use the owner's WSL.
