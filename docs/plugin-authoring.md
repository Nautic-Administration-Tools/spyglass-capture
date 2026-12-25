# Write an image effect

This guide is for effect API **0.1**. While the number starts with 0, a later Spyglass can change the API, and you may have to rebuild your plugin.

An effect is a WebAssembly file, `plugin.wasm`, together with `plugin.toml`. It gets the pixels of one image and gives new pixels back. It cannot open files, use the internet, read the clock or see other captures. Spyglass draws the settings for you.

## Start from the template

You need Rust and its WebAssembly target:

```text
rustup target add wasm32-unknown-unknown
```

1. Copy the folder [plugins/template-effect](../plugins/template-effect).
2. In `plugin.toml`, change `id`, `name` and `publisher`. The `id` is permanent. Use a domain name that you own, in reverse, such as `com.example.warm-tint`.
3. Change the function `effect_warm` in `src/lib.rs`.
4. Build it with `cargo build --release`.
5. Copy `target/wasm32-unknown-unknown/release/template_effect.wasm` to `plugin.wasm`, next to `plugin.toml`.
6. Put `plugin.toml` and `plugin.wasm` in a zip file, not in a folder inside it. You may add `icon.png` and `LICENSE.txt`. Give the file the extension `.spyglass-plugin`.
7. Add the file in Spyglass.

The template has been checked as Rust code, but it has not yet been built for WebAssembly by the Spyglass project.

## The manifest

```toml
api = "0.1"
wasm = "plugin.wasm"

[[effect]]
id = "warm"            # the function is called effect_warm
label = "Warm tint"    # the name in the menu
parallel = true        # optional, see below
```

All effects in one plugin share its settings. The setting types are `text`, `toggle`, `choice`, `slider` and `color`. An effect cannot read a setting of type `secret`.

## What your module must contain

| Export | Type | Purpose |
|---|---|---|
| `memory` | memory | Spyglass copies pixels to and from it |
| `effect_<id>` | `(first: i32, count: i32)` | One for each `[[effect]]`. Handles `count` rows, starting at row `first`. |

Every row of the call must be written. If a row is missing, the effect fails, so that a half-finished redaction is never shared.

## What your module can call

The import module is `spyglass-0.1`. Any other import is refused at installation, including WASI. Numbers are `i32` unless the table says otherwise. Positions and lengths are in bytes and have no sign.

| Function | Purpose |
|---|---|
| `width() -> i32` | Width of the image in pixels |
| `height() -> i32` | Height of the whole image in rows |
| `read_rows(first, count, to)` | Copies rows of the original image into your memory. Any row may be read. |
| `write_rows(first, count, from)` | Stores finished rows. Only rows of the current call are allowed. |
| `progress(percent)` | Optional. Spyglass counts written rows itself. Use this if your effect writes everything at the end. |
| `setting_number(id, id_length) -> f64` | A slider, a toggle (0 or 1) or a colour (`0xRRGGBBAA`) |
| `setting_text(id, id_length, to, room) -> i32` | A text or a choice, in UTF-8. Copies at most `room` bytes and returns the full length. |
| `fail(text, length)` | Stops the effect. The text goes to the log, not to the user. |

A pixel has four bytes: red, green, blue and alpha. The colours are sRGB and are not multiplied by alpha. A row has `width * 4` bytes without padding. The result has the same size as the original.

A call with a wrong position, an unknown setting or a row that does not exist stops the effect.

## Parallel work

Without `parallel`, Spyglass calls your function once, for the whole image.

With `parallel = true`, it divides the image into parts of 64 rows and calls your function for each part. Several calls run at the same time. Each call has its own fresh memory, so nothing is remembered between them. Use it when each row can be calculated from the original image alone. A blur qualifies, because it may read rows around its own part. An effect that first needs a total over the whole image is usually faster without it.

The result must not depend on how the image is divided.

## Limits

| Limit | Value |
|---|---|
| Time | 15 seconds. The user can choose to try again with more time. |
| Memory | 256 MB for one call, or 32 MB for each call of a parallel effect. The image itself does not count. |
| Module | 16 MB |
| Image | 150 million pixels, and 65,535 pixels for the longest side |

The user can cancel at any moment. After three failures in a row, Spyglass pauses the plugin.

## Make it fast

Spyglass interprets WebAssembly. This keeps the program small, but your code runs roughly 10 to 60 times slower than native code.

- Set `parallel = true` when you can.
- Do as little as possible for each pixel. Calculate tables and constants before the loop.
- Handle a whole pixel as one 32-bit number where that is possible.
- Do not use SIMD, threads, 64-bit memory or a start function. They are refused.

## Other languages

Any language that produces a plain WebAssembly module without WASI can be used. The Rust template is the only example so far. The files in [crates/spyglass-plugin-worker/fixtures](../crates/spyglass-plugin-worker/fixtures) show the same API in WebAssembly text format.
