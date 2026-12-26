//! The rules of a folder: what to read in its files and how to write it down. They live in the
//! folder itself, in a file that people can read and share. A file alone starts nothing: folders
//! are watched only when the user adds them in Spyglass.
use super::{Format, TextLevel};
use crate::files;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Component, Path, PathBuf},
};

pub const FILE: &str = "spyglass-rules.toml";
/// Corrected examples, below the folder.
pub const EXAMPLES: &str = "spyglass-examples";
/// More would fill the memory of the model.
pub const MAX_EXAMPLES: usize = 5;
pub const VERSION: u32 = 1;
const MAX_BYTES: u64 = 256 * 1024;

const HEAD: &str =
    "# How Spyglass Capture reads the files in this folder. You can change this file by hand\n\
    # or in Spyglass, under Folder rules. The user guide explains every line.\n\n";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FieldKind {
    #[default]
    Text,
    Number,
    /// Written as year-month-day.
    Date,
    YesNo,
    List,
    /// Rows with the columns of `Field::columns`.
    Table,
}

impl FieldKind {
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::Number,
        Self::Date,
        Self::YesNo,
        Self::List,
        Self::Table,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Date => "Date",
            Self::YesNo => "Yes or no",
            Self::List => "List",
            Self::Table => "Table",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Field {
    pub name: String,
    /// What it means and where it is, in the words of the user.
    pub description: String,
    #[serde(rename = "type")]
    pub kind: FieldKind,
    /// A file without it is marked. The value is never made up.
    pub required: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
}

impl std::hash::Hash for FieldKind {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (*self as u8).hash(state);
    }
}

/// A file that was corrected by the user, and what should have come out. Paths are below the folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Example {
    pub file: PathBuf,
    pub result: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub version: u32,
    pub output: Format,
    pub text: TextLevel,
    /// Category, description and tags as well.
    pub describe: bool,
    /// `*` and `?`, on the name of the file.
    pub files: Vec<String>,
    /// For the model, in the words of the user.
    pub instructions: String,
    /// Below this folder. Empty: beside each file.
    pub output_folder: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<Example>,
}

impl Default for Rules {
    fn default() -> Self {
        let files = [
            "*.pdf", "*.png", "*.jpg", "*.jpeg", "*.webp", "*.bmp", "*.tif", "*.tiff",
        ];
        Self {
            version: VERSION,
            output: Format::Json,
            text: TextLevel::Quick,
            describe: false,
            files: files.map(String::from).to_vec(),
            instructions: String::new(),
            output_folder: String::new(),
            fields: Vec::new(),
            examples: Vec::new(),
        }
    }
}

/// The real place of `path` when it is inside `folder`, also after following links.
pub fn inside(folder: &Path, path: &Path) -> Option<PathBuf> {
    let (folder, path) = (folder.canonicalize().ok()?, path.canonicalize().ok()?);
    path.starts_with(folder).then_some(path)
}

impl Rules {
    pub fn exist_in(folder: &Path) -> bool {
        folder.join(FILE).is_file()
    }

    /// Fails with one sentence that names what is wrong.
    pub fn load(folder: &Path) -> Result<Self, String> {
        let path = folder.join(FILE);
        let cannot = |e: &dyn std::fmt::Display| format!("{} cannot be read: {e}", path.display());
        let size = fs::metadata(&path).map_err(|e| cannot(&e))?.len();
        if size > MAX_BYTES {
            return Err(cannot(&"it is too large"));
        }
        let text = fs::read_to_string(&path).map_err(|e| cannot(&e))?;
        let rules: Self = toml::from_str(&text).map_err(|e| {
            let line = e
                .span()
                .map(|at| text[..at.start].matches('\n').count() + 1);
            let place = line.map_or(String::new(), |l| format!("line {l}: "));
            cannot(&format!("{place}{}", e.message()))
        })?;
        rules.check().map_err(|e| cannot(&e))?;
        Ok(rules)
    }

    pub fn save(&self, folder: &Path) -> Result<(), String> {
        self.check()?;
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        files::write_atomic(&folder.join(FILE), format!("{HEAD}{text}").as_bytes())
            .map_err(|e| format!("The rules cannot be saved in {}: {e}", folder.display()))
    }

    pub fn check(&self) -> Result<(), String> {
        if self.version > VERSION {
            return Err("these rules need a newer version of Spyglass".into());
        }
        // A colon would name a hidden stream of a file.
        let inside = |path: &Path| {
            path.components()
                .all(|c| matches!(c, Component::Normal(n) if !n.to_string_lossy().contains(':')))
        };
        if !inside(Path::new(&self.output_folder)) {
            return Err("output_folder must be a folder inside this one".into());
        }
        if !self
            .examples
            .iter()
            .all(|e| inside(&e.file) && inside(&e.result))
        {
            return Err("the examples must be inside this folder".into());
        }
        if self.examples.len() > MAX_EXAMPLES {
            return Err(format!("no more than {MAX_EXAMPLES} examples can be used"));
        }
        for (i, field) in self.fields.iter().enumerate() {
            let name = field.name.trim();
            if name.is_empty() {
                return Err(format!("field {} has no name", i + 1));
            }
            if self.fields[..i].iter().any(|f| f.name.trim() == name) {
                return Err(format!("the field \"{name}\" is there twice"));
            }
            if field.kind == FieldKind::Table && field.columns.is_empty() {
                return Err(format!("the table \"{name}\" has no columns"));
            }
        }
        Ok(())
    }

    /// Fields are found by the vision model only.
    pub fn needs_vision(&self) -> bool {
        self.describe || self.text == TextLevel::Careful || !self.fields.is_empty()
    }

    /// The folder for the outcome, which is made when it is not there. The rules can come with a
    /// folder of somebody else, so a link in it must not lead out of it.
    pub fn output_ready(&self, folder: &Path) -> Result<PathBuf, String> {
        let mut path = folder.to_path_buf();
        for part in Path::new(&self.output_folder).components() {
            path.push(part);
            let made = fs::create_dir(&path);
            if inside(folder, &path).is_none() {
                return Err(match made {
                    Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                        format!("The folder {} cannot be made: {e}", path.display())
                    }
                    _ => "The folder for the outcome leads out of the folder with the rules".into(),
                });
            }
        }
        Ok(path)
    }

    /// Whether a new file with this name is read. Never the rules, the examples or what other
    /// programs are still writing.
    pub fn take(&self, name: &str) -> bool {
        let lower = name.to_lowercase();
        let busy = ["~", ".tmp", ".part", ".crdownload", ".download"];
        let hidden = lower.starts_with('.') || lower.starts_with("~$");
        !hidden
            && lower != FILE
            && !busy.iter().any(|end| lower.ends_with(end))
            && self
                .files
                .iter()
                .any(|pattern| fits(&pattern.to_lowercase(), &lower))
    }

    /// Another number when the outcome can be another one, so files are done once for each version.
    pub fn fingerprint(&self) -> String {
        let mut state = DefaultHasher::new();
        toml::to_string(self).unwrap_or_default().hash(&mut state);
        format!("{:016x}", state.finish())
    }

    /// The JSON schema that the model is forced to follow. Every value may be null, because a value
    /// that is not in the file must stay empty.
    pub fn schema(&self) -> Value {
        // A small model that wants to write 6 and may only write text makes something up.
        let text = json!({ "type": ["string", "number", "null"] });
        let one = |field: &Field| match field.kind {
            FieldKind::Text => text.clone(),
            FieldKind::Number => json!({ "type": ["number", "null"] }),
            FieldKind::Date => json!({ "anyOf": [
                { "type": "string", "pattern": "^[0-9]{4}-[0-9]{2}-[0-9]{2}$" }, { "type": "null" }
            ]}),
            FieldKind::YesNo => json!({ "type": ["boolean", "null"] }),
            FieldKind::List => json!({ "type": "array", "items": { "type": "string" } }),
            FieldKind::Table => {
                let columns: Map<_, _> = field
                    .columns
                    .iter()
                    .map(|c| (c.clone(), text.clone()))
                    .collect();
                json!({ "type": "array", "items": {
                    "type": "object", "properties": columns, "required": field.columns,
                    "additionalProperties": false
                }})
            }
        };
        let names: Vec<_> = self.fields.iter().map(|f| f.name.trim()).collect();
        let parts: Map<_, _> = self
            .fields
            .iter()
            .map(|f| (f.name.trim().to_owned(), one(f)))
            .collect();
        json!({ "type": "object", "properties": parts, "required": names,
                "additionalProperties": false })
    }

    /// One sentence for each required field that is empty.
    pub fn missing(&self, found: &[super::result::Field]) -> Vec<String> {
        let empty = |v: &Value| match v {
            Value::Null => true,
            Value::String(s) => s.trim().is_empty(),
            Value::Array(a) => a.is_empty(),
            _ => false,
        };
        let has = |name: &str| found.iter().any(|f| f.name == name && !empty(&f.value));
        let required = self
            .fields
            .iter()
            .filter(|f| f.required && !has(f.name.trim()));
        required
            .map(|f| format!("\"{}\" was not found", f.name.trim()))
            .collect()
    }
}

/// `*` is any number of signs, `?` is one. Both in the same case.
fn fits(pattern: &str, name: &str) -> bool {
    let (pattern, name): (Vec<_>, Vec<_>) = (pattern.chars().collect(), name.chars().collect());
    let (mut p, mut n, mut star) = (0, 0, None);
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(c) if *c == '?' || *c == name[n] => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some((at, from)) => {
                    star = Some((at, from + 1));
                    p = at + 1;
                    n = from + 1;
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delivery_notes() -> Rules {
        let field = |name: &str, kind| Field {
            name: name.into(),
            kind,
            ..Default::default()
        };
        let mut ship = field("ship", FieldKind::Text);
        ship.required = true;
        let mut lines = field("lines", FieldKind::Table);
        lines.columns = vec!["article".into(), "amount".into()];
        Rules {
            instructions: "Delivery notes.\nDates are day-month-year.".into(),
            text: TextLevel::Careful,
            fields: vec![ship, field("arrival", FieldKind::Date), lines],
            examples: vec![Example {
                file: "spyglass-examples/1.pdf".into(),
                result: "spyglass-examples/1.json".into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn rules_survive_saving_and_a_mistake_is_named_with_its_line() {
        let folder = tempfile::tempdir().unwrap();
        let rules = delivery_notes();
        rules.save(folder.path()).unwrap();
        assert_eq!(Rules::load(folder.path()).unwrap(), rules);
        assert_eq!(
            Rules::load(folder.path()).unwrap().fingerprint(),
            rules.fingerprint()
        );
        fs::write(folder.path().join(FILE), "version = 1\noutput = \"word\"\n").unwrap();
        let problem = Rules::load(folder.path()).unwrap_err();
        assert!(problem.contains("line 2"), "{problem}");
        fs::write(folder.path().join(FILE), "output = \"md\"\n").unwrap();
        assert_eq!(Rules::load(folder.path()).unwrap().output, Format::Md);
    }

    #[test]
    fn rules_cannot_point_outside_their_folder() {
        for place in ["..", "../x", "C:/Windows", "/x", "a/../../b"] {
            let output = Rules {
                output_folder: place.into(),
                ..Default::default()
            };
            assert!(output.check().is_err(), "{place}");
            let mut example = delivery_notes();
            example.examples[0].file = place.into();
            assert!(example.check().is_err(), "{place}");
        }
        let fine = Rules {
            output_folder: "done/json".into(),
            ..Default::default()
        };
        assert!(fine.check().is_ok());
    }

    #[test]
    fn only_finished_files_that_fit_are_taken() {
        let rules = Rules {
            files: vec!["*.pdf".into(), "scan ?.PNG".into()],
            ..Default::default()
        };
        for name in ["a.pdf", "A.PDF", "x.y.pdf", "Scan 1.png"] {
            assert!(rules.take(name), "{name}");
        }
        for name in [
            "a.pdf.md",
            "scan 12.png",
            "~$a.pdf",
            ".a.pdf",
            "a.pdf.crdownload",
            FILE,
        ] {
            assert!(!rules.take(name), "{name}");
        }
        let all = Rules {
            files: vec!["*".into()],
            ..Default::default()
        };
        assert!(!all.take(FILE) && !all.take("a.tmp") && all.take("a"));
    }

    #[test]
    fn the_outcome_stays_inside_the_folder_with_the_rules() {
        let place = tempfile::tempdir().unwrap();
        let (folder, other) = (place.path().join("notes"), place.path().join("other"));
        fs::create_dir(&folder).unwrap();
        fs::create_dir(&other).unwrap();
        let mut rules = delivery_notes();
        rules.output_folder = "done/json".into();
        assert!(rules.output_ready(&folder).unwrap().is_dir());
        rules.output_folder = "hidden:stream".into();
        assert!(rules.check().is_err());
        #[cfg(windows)]
        {
            let link = folder.join("link");
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([&link, &other])
                .output()
                .unwrap();
            assert!(made.status.success());
            rules.output_folder = "link/json".into();
            assert!(rules.output_ready(&folder).is_err());
            assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
        }
    }

    #[test]
    fn the_schema_forces_the_fields_and_missing_ones_are_named() {
        let rules = delivery_notes();
        let schema = rules.schema();
        assert_eq!(schema["required"], json!(["ship", "arrival", "lines"]));
        assert_eq!(
            schema["properties"]["lines"]["items"]["required"],
            json!(["article", "amount"])
        );
        // The model writes them in this order, and an amount means nothing before its article.
        let columns = schema["properties"]["lines"]["items"]["properties"].as_object();
        let names: Vec<_> = columns.unwrap().keys().collect();
        assert_eq!(names, ["article", "amount"]);
        let empty = super::super::result::Field {
            name: "ship".into(),
            value: Value::Null,
        };
        assert_eq!(rules.missing(&[empty]), ["\"ship\" was not found"]);
    }
}
