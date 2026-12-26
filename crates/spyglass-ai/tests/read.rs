//! `spyglass-ai read` as a process, with files made here. PDF tests need pdfium: set
//! `SPYGLASS_TEST_AI` to the folder that holds `pdfium/bin`.
use spyglass_ai::read::{Ask, Said};
use spyglass_core::ai::{Block, Page, PageSource};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn run(ask: &Ask) -> Vec<Said> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_spyglass-ai"))
        .arg("read")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = serde_json::to_string(ask).unwrap();
    line.push('\n');
    child
        .stdin
        .take()
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let lines = String::from_utf8(output.stdout).unwrap();
    lines
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn pdfium() -> Option<PathBuf> {
    let Some(folder) = std::env::var_os("SPYGLASS_TEST_AI") else {
        println!("skipped: SPYGLASS_TEST_AI is not set");
        return None;
    };
    Some(Path::new(&folder).join("pdfium").join("bin"))
}

fn ask(file: &Path) -> Ask {
    Ask {
        file: file.into(),
        text: true,
        pdfium: pdfium(),
        ..Ask::default()
    }
}

/// Each page with its words and picture, after checking the order of the lines.
fn pages(said: &[Said]) -> Vec<(Page, String, Option<PathBuf>)> {
    let Some(Said::Pages { count }) = said.first() else {
        panic!("{said:?}")
    };
    assert_eq!(said.last(), Some(&Said::Done), "{said:?}");
    let pages: Vec<_> = said[1..said.len() - 1]
        .iter()
        .map(|s| match s {
            Said::Page {
                page,
                words,
                picture,
                ..
            } => (page.clone(), words.clone(), picture.clone()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(pages.len(), *count as usize);
    pages
}

/// Without a recognition language on this computer there is nothing to check.
fn no_language(said: &[Said]) -> bool {
    let missing = said.iter().any(|s| match s {
        Said::Failed { message } => message.contains("no language"),
        _ => false,
    });
    if missing {
        println!("skipped: no recognition language on this computer");
    }
    missing
}

/// A PDF from the bodies of its objects: object 1 is the catalogue.
fn assemble(objects: &[Vec<u8>], trailer: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.6\n".to_vec();
    let mut starts = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        starts.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let table = out.len();
    let count = objects.len() + 1;
    out.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").bytes());
    for start in starts {
        out.extend(format!("{start:010} 00000 n \n").bytes());
    }
    out.extend(
        format!("trailer\n<< /Size {count} /Root 1 0 R {trailer} >>\nstartxref\n{table}\n%%EOF\n")
            .bytes(),
    );
    out
}

fn stream(dictionary: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dictionary} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend(data);
    out.extend(b"\nendstream");
    out
}

struct Sheet {
    size: (u32, u32),
    turn: u32,
    content: String,
    /// An RGB picture that covers the whole page.
    picture: Option<(u32, u32, Vec<u8>)>,
}

fn a4(content: String) -> Sheet {
    Sheet {
        size: (595, 842),
        turn: 0,
        content,
        picture: None,
    }
}

fn pdf(sheets: &[Sheet]) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        Vec::new(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    let mut kids = String::new();
    for sheet in sheets {
        let (w, h) = sheet.size;
        let mut resources = "/Font << /F 3 0 R >>".to_owned();
        let mut content = sheet.content.clone();
        if let Some((width, height, pixels)) = &sheet.picture {
            objects.push(stream(
                &format!("/Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8"),
                pixels,
            ));
            resources += &format!(" /XObject << /P {} 0 R >>", objects.len());
            content = format!("q {w} 0 0 {h} 0 0 cm /P Do Q\n{content}");
        }
        objects.push(stream("", content.as_bytes()));
        let body = objects.len();
        objects.push(
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Rotate {} /Resources << {resources} >> /Contents {body} 0 R >>", sheet.turn)
                .into_bytes(),
        );
        kids += &format!("{} 0 R ", objects.len());
    }
    objects[1] = format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", sheets.len()).into_bytes();
    assemble(&objects, "")
}

fn words(x: u32, y: u32, size: u32, text: &str) -> String {
    format!("BT /F {size} Tf {x} {y} Td ({text}) Tj ET\n")
}

fn report() -> String {
    let mut page = words(60, 780, 24, "Harbour report");
    page += &words(
        60,
        740,
        11,
        "The office opens early in the summer and the tide tables hang on the",
    );
    page += &words(
        60,
        726,
        11,
        "wall next to the door for everybody who wants to read them.",
    );
    for (i, row) in [
        ["Boat", "Berth", "Fee"],
        ["Gull", "4", "120"],
        ["Tern", "12", "95"],
    ]
    .iter()
    .enumerate()
    {
        for (j, cell) in row.iter().enumerate() {
            page += &words(60 + 160 * j as u32, 680 - 18 * i as u32, 11, cell);
        }
    }
    page
}

fn write(folder: &tempfile::TempDir, name: &str, data: &[u8]) -> PathBuf {
    let path = folder.path().join(name);
    std::fs::write(&path, data).unwrap();
    path
}

fn has_report(page: &Page) {
    let plain = page.plain();
    for word in ["Harbour report", "tide tables", "Gull", "120"] {
        assert!(plain.contains(word), "{word} not in {plain}");
    }
}

#[test]
fn a_pdf_with_text_keeps_headings_paragraphs_and_tables() {
    if pdfium().is_none() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let file = write(&folder, "report.pdf", &pdf(&[a4(report())]));
    let said = run(&Ask {
        pictures: Some(folder.path().into()),
        longest: 1000,
        most_pictures: 9,
        ..ask(&file)
    });
    let (page, _, picture) = pages(&said).remove(0);
    assert_eq!(page.source, PageSource::File);
    assert_eq!(page.check, None);
    has_report(&page);
    assert!(
        matches!(&page.blocks[0], Block::Heading { level: 1, text } if text == "Harbour report"),
        "{:?}",
        page.blocks
    );
    assert!(
        matches!(&page.blocks[1], Block::Text { text } if text.contains("hang on the wall")),
        "{:?}",
        page.blocks
    );
    assert!(
        matches!(&page.blocks[2], Block::Table { head: true, rows } if rows.len() == 3 && rows[2] == ["Tern", "12", "95"]),
        "{:?}",
        page.blocks
    );
    let picture = picture.unwrap();
    assert_eq!(picture.file_name().unwrap(), "page-1.png");
    let (w, h) = image::image_dimensions(picture).unwrap();
    assert!(w.max(h) <= 1000 && w.max(h) >= 990, "{w}x{h}");
}

#[test]
fn a_scanned_pdf_and_its_picture_are_read_by_windows() {
    if pdfium().is_none() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let file = write(&folder, "report.pdf", &pdf(&[a4(report())]));
    let said = run(&Ask {
        text: false,
        pictures: Some(folder.path().into()),
        longest: 1800,
        most_pictures: 9,
        ..ask(&file)
    });
    let picture = pages(&said).remove(0).2.unwrap();

    let said = run(&ask(&picture));
    if no_language(&said) {
        return;
    }
    let (page, found, _) = pages(&said).remove(0);
    assert_eq!(page.source, PageSource::Quick);
    has_report(&page);
    assert!(found.contains("tide tables"), "{found}");

    let pixels = image::open(&picture).unwrap().into_rgb8();
    let (width, height) = pixels.dimensions();
    let sheet = Sheet {
        picture: Some((width, height, pixels.into_raw())),
        ..a4(String::new())
    };
    let scanned = write(&folder, "scan.pdf", &pdf(&[sheet]));
    let (page, _, _) = pages(&run(&ask(&scanned))).remove(0);
    assert_eq!(page.source, PageSource::Quick);
    has_report(&page);
}

/// As a sheet that went into the scanner sideways, or upside down.
#[test]
fn a_scan_that_lies_the_wrong_way_is_turned() {
    if pdfium().is_none() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let file = write(&folder, "report.pdf", &pdf(&[a4(report())]));
    let said = run(&Ask {
        text: false,
        pictures: Some(folder.path().into()),
        longest: 1800,
        most_pictures: 9,
        ..ask(&file)
    });
    let picture = pages(&said).remove(0).2.unwrap();
    let upright = image::open(&picture).unwrap().into_rgb8();
    let lies: Vec<Sheet> = [
        image::imageops::rotate90(&upright),
        image::imageops::rotate180(&upright),
        image::imageops::rotate270(&upright),
        upright,
    ]
    .into_iter()
    .map(|p| Sheet {
        // As the scanner makes it: a sheet on its side is wide, and the letters keep their shape.
        size: if p.width() > p.height() {
            (842, 595)
        } else {
            (595, 842)
        },
        picture: Some((p.width(), p.height(), p.into_raw())),
        ..a4(String::new())
    })
    .collect();
    let scanned = write(&folder, "scan.pdf", &pdf(&lies));
    let pictures = tempfile::tempdir().unwrap();
    let said = run(&Ask {
        pictures: Some(pictures.path().into()),
        longest: 1000,
        most_pictures: 9,
        notes: Some(pictures.path().into()),
        ..ask(&scanned)
    });
    if no_language(&said) {
        return;
    }
    for (page, _, picture) in pages(&said) {
        has_report(&page);
        assert_eq!(
            page.check, None,
            "nothing is left over on page {}",
            page.number
        );
        // The vision model gets it the right way up too.
        assert!(picture.unwrap().exists());
    }
}

#[test]
fn columns_rotation_and_empty_pages() {
    if pdfium().is_none() {
        return;
    }
    let mut columns = words(60, 790, 18, "A title over both of the columns of this page");
    for i in 0..5 {
        let y = 750 - 14 * i;
        columns += &words(60, y, 10, &format!("left{i} has some words that go on"));
        columns += &words(320, y, 10, &format!("right{i} has some words that go on"));
    }
    // Written sideways on an upright sheet that is shown turned, so it reads normally.
    let turned = Sheet {
        turn: 90,
        content: "BT /F 14 Tf 0 1 -1 0 100 100 Tm (Turned page reads well) Tj ET\n".into(),
        ..a4(String::new())
    };
    // Written from bottom to top on a page that is not turned.
    let up = a4("BT /F 14 Tf 0 1 -1 0 100 100 Tm (Sideways words stay together) Tj ET\n".into());
    let folder = tempfile::tempdir().unwrap();
    let file = write(
        &folder,
        "many.pdf",
        &pdf(&[a4(columns), turned, up, a4(String::new())]),
    );
    let found = pages(&run(&ask(&file)));
    let order: Vec<_> = found[0].1.split_whitespace().collect();
    let at = |w: &str| order.iter().position(|x| *x == w).unwrap();
    assert!(at("left4") < at("right0"), "{}", found[0].1);
    assert_eq!(found[1].1, "Turned page reads well");
    assert_eq!(found[2].1, "Sideways words stay together");
    assert!(found[3].0.blocks.is_empty() && found[3].0.check.is_none());
    assert!(found.iter().all(|p| p.0.source == PageSource::File));
}

#[test]
fn passwords_damage_and_huge_pages() {
    if pdfium().is_none() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 0 /Kids [] >>".to_vec(),
        format!(
            "<< /Filter /Standard /V 1 /R 2 /P -4 /O <{}> /U <{}> >>",
            "11".repeat(32),
            "22".repeat(32)
        )
        .into_bytes(),
    ];
    let id = "/Encrypt 3 0 R /ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]";
    let locked = write(&folder, "locked.pdf", &assemble(&objects, id));
    assert_eq!(run(&ask(&locked)), [Said::Password]);

    let broken = write(&folder, "broken.pdf", b"%PDF-1.6\nnothing of use");
    assert!(matches!(&run(&ask(&broken))[..], [Said::Failed { .. }]));

    let huge = Sheet {
        size: (200_000, 200_000),
        ..a4(words(100, 100, 12, "tiny"))
    };
    let huge = write(&folder, "huge.pdf", &pdf(&[huge]));
    let said = run(&Ask {
        pictures: Some(folder.path().into()),
        most_pictures: 1,
        ..ask(&huge)
    });
    let picture = pages(&said).remove(0).2.unwrap();
    let (w, h) = image::image_dimensions(picture).unwrap();
    assert!(u64::from(w) * u64::from(h) <= 24_000_000, "{w}x{h}");

    let without = Ask {
        pdfium: None,
        ..ask(&broken)
    };
    assert!(matches!(&run(&without)[..], [Said::Failed { message }] if message.contains("PDF")));
}

/// A BMP header that declares this size, without the pixels.
fn bmp(width: u32, height: u32) -> Vec<u8> {
    let mut out = b"BM".to_vec();
    for value in [54u32, 0, 54, 40, width, height] {
        out.extend(value.to_le_bytes());
    }
    out.extend([1, 0, 24, 0]);
    out.extend([0; 24]);
    out
}

/// Grey pages of these sizes in one TIFF file.
fn tiff(sizes: &[(u16, u16)]) -> Vec<u8> {
    let mut out = b"II*\0\0\0\0\0".to_vec();
    let mut link = 4;
    for &(w, h) in sizes {
        let pixels = out.len() as u32;
        let count = u32::from(w) * u32::from(h);
        out.extend(std::iter::repeat_n(200, count as usize));
        let start = out.len() as u32;
        out[link..link + 4].copy_from_slice(&start.to_le_bytes());
        let entries: [(u16, u32); 8] = [
            (256, w.into()),
            (257, h.into()),
            (258, 8),
            (259, 1),
            (262, 1),
            (273, pixels),
            (278, h.into()),
            (279, count),
        ];
        out.extend((entries.len() as u16).to_le_bytes());
        for (tag, value) in entries {
            out.extend(tag.to_le_bytes());
            out.extend(4u16.to_le_bytes());
            out.extend(1u32.to_le_bytes());
            out.extend(value.to_le_bytes());
        }
        link = out.len();
        out.extend([0; 4]);
    }
    out
}

#[test]
fn pictures_are_turned_paged_and_limited() {
    let folder = tempfile::tempdir().unwrap();
    let keep = |file: &Path| Ask {
        text: false,
        pictures: Some(folder.path().into()),
        ..ask(file)
    };

    let two = write(&folder, "two.tif", &tiff(&[(30, 20), (10, 40)]));
    let found = pages(&run(&keep(&two)));
    assert_eq!(found.len(), 2);
    let second = found[1].2.as_ref().unwrap();
    assert_eq!(image::image_dimensions(second).unwrap(), (10, 40));

    // A photo of 40 by 20 that says it must be shown turned a quarter.
    let mut jpeg = Vec::new();
    image::RgbImage::new(40, 20)
        .write_to(
            &mut std::io::Cursor::new(&mut jpeg),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    let mut turned = jpeg[..2].to_vec();
    turned.extend([0xff, 0xe1, 0, exif.len() as u8 + 2]);
    turned.extend(exif);
    turned.extend(&jpeg[2..]);
    let turned = write(&folder, "turned.jpg", &turned);
    let picture = pages(&run(&keep(&turned))).remove(0).2.unwrap();
    assert_eq!(image::image_dimensions(picture).unwrap(), (20, 40));

    for (name, data) in [
        ("huge.bmp", bmp(60_000, 60_000)),
        ("damaged.png", b"\x89PNG\r\n\x1a\nno more".to_vec()),
        ("text.png", b"just some text".to_vec()),
    ] {
        let file = write(&folder, name, &data);
        let said = run(&keep(&file));
        assert!(
            matches!(&said[..], [Said::Failed { .. }]),
            "{name}: {said:?}"
        );
    }
    let said = run(&keep(&folder.path().join("missing.png")));
    assert!(matches!(&said[..], [Said::Failed { .. }]));
}
