use spyglass_core::registry::SettingKind;
use spyglass_share::manifest::{Manifest, Version, Visibility};

/// The example from the specification.
const EXAMPLE: &str = r#"
manifest = 1
id = "com.example.images"
name = "Example Images"
version = "1.2.0"
api = "1.0"
publisher = "Example"
description = "Uploads images to example.com"

[[destination]]
id = "upload"
accepts = ["image/png", "image/jpeg"]
visibility = "anyone-with-link"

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
"#;

fn error(source: &str) -> String {
    Manifest::parse(source).unwrap_err().message
}

#[test]
fn reads_the_example() {
    let manifest = Manifest::parse(EXAMPLE).unwrap();
    assert_eq!(manifest.version, Version(1, 2, 0));
    let destination = &manifest.destinations[0];
    assert_eq!(destination.server.host, "api.example.com");
    assert_eq!(destination.visibility, Visibility::AnyoneWithLink);
    assert!(destination.accepts("image/PNG") && !destination.accepts("image/webp"));
    assert_eq!(manifest.settings[0].kind, SettingKind::Secret);
    assert!(manifest.needs_newer_version().is_none());
}

#[test]
fn reads_every_setting_type() {
    let settings = r##"
[[setting]]
id = "a"
type = "text"
label = "A"
[[setting]]
id = "b"
type = "toggle"
label = "B"
default = true
[[setting]]
id = "c"
type = "choice"
label = "C"
options = ["x", "y"]
default = "y"
[[setting]]
id = "d"
type = "slider"
label = "D"
min = 0
max = 100
default = 40
[[setting]]
id = "e"
type = "color"
label = "E"
default = "#ff8800"
"##;
    let manifest = Manifest::parse(&format!("{EXAMPLE}{settings}")).unwrap();
    assert_eq!(manifest.settings.len(), 6);
    assert_eq!(
        manifest.settings[5].kind,
        SettingKind::Color {
            default: [255, 136, 0, 255]
        }
    );
}

#[test]
fn every_message_names_the_field() {
    let request = "destination \"upload\".request";
    for (from, to, expected) in [
        (
            "name = \"Example Images\"",
            "",
            "name is missing".to_string(),
        ),
        (
            "manifest = 1",
            "manifest = 1\ncolour = 2",
            "colour is not a known field".into(),
        ),
        (
            "method =",
            "mehtod =",
            format!("{request}.mehtod is not a known field"),
        ),
        ("\"POST\"", "\"GET\"", format!("{request}.method must be")),
        (
            "\"multipart\"",
            "\"xml\"",
            format!("{request}.body must be"),
        ),
        (
            "file_field = \"file\"",
            "",
            format!("{request} never sends the capture"),
        ),
        (
            "https://api",
            "ftp://api",
            format!("{request}.url must start with https"),
        ),
        (
            "https://api.example.com/",
            "https://{secret:api_key}/",
            format!("{request}.url must"),
        ),
        (
            "https://api.example.com/",
            "https:///x{secret:api_key}.a/",
            format!("{request}.url has"),
        ),
        (
            "https://api.",
            "https://good@",
            format!("{request}.url must not contain a user"),
        ),
        (
            "Authorization",
            "Content-Length",
            format!("{request}.headers.Content-Length is set"),
        ),
        (
            "Authorization",
            "\"A\\nb\"",
            format!("{request}.headers.A\\nb is not a correct"),
        ),
        (
            "Bearer ",
            "Bearer\\n",
            format!("{request}.headers.Authorization contains"),
        ),
        (
            "{secret:api_key}",
            "{secret:other}",
            "uses {secret:other}".into(),
        ),
        (
            "{secret:api_key}",
            "{setting:api_key}",
            "uses {setting:api_key}".into(),
        ),
        (
            "{secret:api_key}",
            "{json:a}",
            format!("{request}.headers.Authorization {{json}}"),
        ),
        (
            "{json:data.url}",
            "{secret:api_key}",
            "response.link {secret} cannot be used".into(),
        ),
        (
            "{json:data.url}",
            "{json:a[*]}",
            "response.link {json:a[*]} is not a simple".into(),
        ),
        (
            "type = \"secret\"",
            "type = \"password\"",
            "setting \"api_key\".type must be".into(),
        ),
        (
            "\"API key\"",
            "\"API\\u202Ekey\"",
            "setting \"api_key\".label contains".into(),
        ),
        (
            "com.example.images",
            "../images",
            "id must look like".into(),
        ),
        (
            "com.example.images",
            "con.example",
            "id must look like".into(),
        ),
        (
            "com.example.images",
            "builtin.folder",
            "id must not start".into(),
        ),
        ("1.2.0", "1.2", "version must be three numbers".into()),
        (
            "1.2.0",
            "1.2.0/../x",
            "version must be three numbers".into(),
        ),
        (
            "anyone-with-link",
            "nobody",
            "destination \"upload\".visibility must be".into(),
        ),
        (
            "[\"image/png\", \"image/jpeg\"]",
            "[]",
            "destination \"upload\".accepts must".into(),
        ),
        (
            "publisher = \"Example\"",
            "publisher = 3",
            "publisher must be text".into(),
        ),
        ("publisher = ", "publisher ", "line 7 cannot be read".into()),
    ] {
        assert!(EXAMPLE.contains(from), "{from}");
        let message = error(&EXAMPLE.replacen(from, to, 1));
        assert!(message.contains(&expected), "{to}: {message}");
    }
    let twice = EXAMPLE.split_once("[[setting]]").unwrap().1;
    assert!(error(&format!("{EXAMPLE}[[setting]]{twice}")).contains("\"api_key\" is there twice"));
}

#[test]
fn newer_plugins_are_recognised() {
    let newer = "This plugin needs a newer version of Spyglass";
    assert_eq!(
        error(&EXAMPLE.replace("manifest = 1", "manifest = 2\nnew = 1")),
        newer
    );
    assert_eq!(
        error(&EXAMPLE.replace("\"1.0\"", "\"1.1\"\nnew = 1")),
        newer
    );
    let effect = r#"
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
"#;
    let manifest = Manifest::parse(effect).unwrap();
    assert_eq!(manifest.effects[0].id, "warm");
    assert_eq!(manifest.needs_newer_version().unwrap().message, newer);
    assert!(error(&effect.replace("wasm = \"plugin.wasm\"", "")).contains("wasm is needed"));
    assert!(error(&effect.replace("label = \"Warm tint\"", "")).contains("effect \"warm\".label"));
}

#[test]
fn effects_use_their_own_interface_version() {
    let effect = r#"
manifest = 1
id = "com.example.warm-tint"
name = "Warm Tint"
version = "1.0.0"
api = "0.1"
publisher = "Example"
wasm = "plugin.wasm"
[[effect]]
id = "warm"
label = "Warm tint"
parallel = true
"#;
    let manifest = Manifest::parse(effect).unwrap();
    assert!(manifest.needs_newer_version().is_none());
    assert!(manifest.effects[0].parallel);
    let plain = Manifest::parse(&effect.replace("parallel = true", "")).unwrap();
    assert!(!plain.effects[0].parallel);
    let later = Manifest::parse(&effect.replace("\"0.1\"", "\"0.2\"")).unwrap();
    assert!(later.needs_newer_version().is_some());
    assert!(error(&effect.replace("= true", "= 1")).contains("parallel must be true or false"));
    assert!(error(&format!("{effect}fast = true")).contains("fast is not a known field"));
}

#[test]
fn the_effect_template_has_a_correct_manifest() {
    let source = include_str!("../../../plugins/template-effect/plugin.toml");
    let manifest = Manifest::parse(source).unwrap();
    assert!(manifest.needs_newer_version().is_none());
    assert_eq!(manifest.effects[0].id, "warm");
}
