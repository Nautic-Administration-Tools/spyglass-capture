use super::*;
use crate::ai::result::{Field, Machine, Page};
use serde_json::json;

fn blocks() -> Vec<Block> {
    let row = |cells: [&str; 2]| cells.map(String::from).to_vec();
    vec![
        Block::Heading {
            level: 2,
            text: "Cargo & crew".into(),
        },
        Block::Text {
            text: "Two lines\nof text <here>".into(),
        },
        Block::List {
            items: vec!["Ropes".into(), "Flags".into()],
        },
        Block::Table {
            head: true,
            rows: vec![row(["Berth", "Ship"]), row(["4 | 5", "Aurora"])],
        },
        Block::Table {
            head: false,
            rows: vec![row(["a", ""]), row(["b", "c"])],
        },
    ]
}

fn example() -> Result {
    let field = |name: &str, value| Field {
        name: name.into(),
        value,
    };
    Result {
        original: "C:/x/invoice.pdf".into(),
        made: Machine {
            engines: vec!["Windows".into()],
            time_ms: 1_798_260_000_000,
        },
        found: Shown {
            title: "An \"odd\" title: yes".into(),
            tags: vec!["harbour".into()],
            pages: vec![
                Page {
                    number: 1,
                    source: PageSource::File,
                    blocks: blocks(),
                    check: None,
                },
                Page {
                    number: 2,
                    check: Some("Look".into()),
                    ..Default::default()
                },
            ],
            segments: vec![Segment {
                from_ms: 3_723_004,
                to_ms: 3_725_000,
                speaker: "My microphone".into(),
                text: "Good\nmorning --> all".into(),
            }],
            fields: vec![
                field("ship", "Aurora".into()),
                field("lines", json!([{"a": 1}])),
            ],
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn markdown_reads_back_what_it_wrote() {
    assert_eq!(markdown::read(&markdown::write(&blocks())), blocks());
    let loose = "Total: | 5\n```\n  code | x\n```\n#no heading\n1. one";
    let read = markdown::read(loose);
    assert_eq!(read.len(), 3, "{read:?}");
    assert_eq!(
        read[1],
        Block::Text {
            text: "  code | x".into()
        }
    );
}

#[test]
fn every_format_holds_the_facts_and_the_mark() {
    let result = example();
    let md = Format::Md.write(&result);
    assert!(md.starts_with("---\nmade_by: Spyglass Capture\n"), "{md}");
    assert!(md.contains(r#"title: "An \"odd\" title: yes""#) && md.contains("<!-- page 2 -->"));
    assert!(md.contains("**[1:02:03]** *My microphone:* Good"));
    let json: Value = serde_json::from_str(&Format::Json.write(&result)).unwrap();
    assert_eq!(json["fields"]["ship"], "Aurora");
    assert_eq!(json["pages"][0]["blocks"][3]["rows"][1][0], "4 | 5");
    assert_eq!(json["checks"][0], "Page 2: Look");
    let xml = Format::Xml.write(&result);
    assert!(xml.contains("<heading level=\"2\">Cargo &amp; crew</heading>"));
    assert!(xml.contains("title>An &quot;odd&quot; title"));
    assert_eq!(xml.matches("<row>").count(), xml.matches("</row>").count());
}

#[test]
fn subtitles_have_the_times_of_players_and_no_broken_lines() {
    let said = example().found.segments;
    let srt = Subtitles::Srt.write(&said);
    let expected = "1\n01:02:03,004 --> 01:02:05,000\nMy microphone: Good morning → all\n\n";
    assert_eq!(srt, expected);
    assert!(Subtitles::Vtt
        .write(&said)
        .starts_with("WEBVTT\n\n01:02:03.004 --> "));
}

#[test]
fn a_file_of_somebody_else_is_never_replaced_and_an_own_file_is() {
    let folder = tempfile::tempdir().unwrap();
    let mut result = example();
    let theirs = folder.path().join("invoice.pdf.md");
    std::fs::write(&theirs, "mine").unwrap();
    let first = save(&result, Format::Md, folder.path()).unwrap();
    assert_eq!(first.file_name().unwrap(), "invoice.pdf (2).md");
    let known = |result: &mut Result, path: &Path| {
        result.outputs.push(path.into());
        let name = path.display().to_string();
        result.written.insert(name, mark(path).unwrap());
    };
    known(&mut result, &first);
    result.reviewed = true;
    assert_eq!(save(&result, Format::Md, folder.path()).unwrap(), first);
    assert!(std::fs::read_to_string(&first)
        .unwrap()
        .contains("reviewed: true"));
    assert_eq!(std::fs::read(&theirs).unwrap(), b"mine");
    assert!(is_ours(&first) && !is_ours(&theirs));
    let json = save(&result, Format::Json, folder.path()).unwrap();
    assert_eq!(json.file_name().unwrap(), "invoice.pdf.json");
    assert!(is_ours(&json));
    // What somebody corrected by hand in that file stays, and the new one comes beside it.
    known(&mut result, &json);
    let mine = std::fs::read_to_string(&json)
        .unwrap()
        .replace("example", "mine");
    std::fs::write(&json, format!("{mine} ")).unwrap();
    result.reviewed = false;
    let next = save(&result, Format::Json, folder.path()).unwrap();
    assert_eq!(next.file_name().unwrap(), "invoice.pdf (2).json");
    assert!(std::fs::read_to_string(&json).unwrap().ends_with(' '));
    known(&mut result, &next);
    result.reviewed = true;
    assert_eq!(save(&result, Format::Json, folder.path()).unwrap(), next);
}

#[test]
fn one_wide_row_does_not_make_all_others_wide() {
    let mut rows = vec![vec!["a".to_owned()]; 10_000];
    rows[0] = vec![String::new(); 100_000];
    let cells: usize = even(&rows).iter().map(Vec::len).sum();
    assert!(cells < 2_000_000, "{cells}");
    let small = even(&[vec!["a".into()], vec!["b".into(), "c".into()]]);
    assert_eq!(small[0].len(), 2);
}
