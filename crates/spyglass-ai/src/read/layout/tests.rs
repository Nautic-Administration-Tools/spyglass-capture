use super::*;

/// Words of 10 points with letters 5 wide, as a PDF gives them.
fn line(x: f32, y: f32, text: &str) -> Vec<Word> {
    sized(x, y, 10.0, text)
}

fn sized(x: f32, y: f32, size: f32, text: &str) -> Vec<Word> {
    let mut at = x;
    text.split(' ')
        .map(|w| {
            let width = w.chars().count() as f32 * size * 0.5;
            let word = Word {
                text: w.into(),
                x: at,
                y,
                width,
                height: size * 1.15,
                size,
            };
            at += width + size * 0.3;
            word
        })
        .collect()
}

fn page(lines: &[Vec<Word>]) -> Layout {
    let words: Vec<Word> = lines.concat();
    let layout = lay_out(words.clone());
    // No word is ever left out.
    let blocks: Vec<_> = layout.blocks.iter().map(Block::plain).collect();
    let blocks = blocks.join(" ");
    for word in &words {
        assert!(
            layout.words.contains(&word.text),
            "{} not in words",
            word.text
        );
        let text = word.text.trim_end_matches('-').trim_start_matches('•');
        assert!(blocks.contains(text), "{text} not in {blocks}");
    }
    layout
}

fn text(text: &str) -> Block {
    Block::Text { text: text.into() }
}

fn heading(level: u8, text: &str) -> Block {
    Block::Heading {
        level,
        text: text.into(),
    }
}

#[test]
fn lines_of_a_paragraph_join_and_a_gap_starts_another() {
    let laid = page(&[
        line(
            0.0,
            0.0,
            "The harbour office opens early in the summer and the",
        ),
        line(
            0.0,
            14.0,
            "tide tables are on the wall next to the door for all",
        ),
        line(0.0, 28.0, "who want them."),
        line(0.0, 56.0, "A second paragraph."),
    ]);
    assert_eq!(
        laid.blocks,
        [
            text("The harbour office opens early in the summer and the tide tables are on the wall next to the door for all who want them."),
            text("A second paragraph."),
        ]
    );
}

#[test]
fn short_lines_keep_their_breaks_and_indentation() {
    let laid = page(&[
        line(0.0, 0.0, "fn main() {"),
        line(24.0, 14.0, "let a = 1;"),
        line(0.0, 28.0, "}"),
    ]);
    assert_eq!(laid.blocks, [text("fn main() {\n     let a = 1;\n}")]);
}

#[test]
fn two_columns_are_read_one_after_the_other_below_a_title() {
    let mut lines = vec![sized(
        0.0,
        0.0,
        20.0,
        "A title that spans both of the columns",
    )];
    for i in 0..4 {
        let y = 40.0 + 14.0 * i as f32;
        lines.push(line(0.0, y, &format!("left{i} has words that go on")));
        lines.push(line(200.0, y, &format!("right{i} has words that go on")));
    }
    let laid = page(&lines);
    assert_eq!(
        laid.blocks[0],
        heading(1, "A title that spans both of the columns")
    );
    let words: Vec<_> = laid.words.split_whitespace().collect();
    let at = |w: &str| words.iter().position(|x| *x == w).unwrap();
    assert!(at("left3") < at("right0"), "{}", laid.words);
}

#[test]
fn a_menu_beside_the_page_is_read_first() {
    let mut lines = Vec::new();
    for (i, name) in ["Overview", "Berths", "Invoices"].iter().enumerate() {
        lines.push(line(0.0, 30.0 * i as f32, name));
    }
    for i in 0..9 {
        lines.push(line(
            120.0,
            4.0 + 13.0 * i as f32,
            &format!("row{i} has words that go on"),
        ));
    }
    let laid = page(&lines);
    assert_eq!(laid.blocks[0].plain(), "Overview");
    assert!(
        laid.words.starts_with("Overview\nBerths\nInvoices\nrow0"),
        "{}",
        laid.words
    );
}

#[test]
fn headings_have_levels() {
    let laid = page(&[
        sized(0.0, 0.0, 20.0, "Annual report"),
        sized(0.0, 40.0, 15.0, "Berths"),
        sized(0.0, 70.0, 13.0, "North side"),
        line(
            0.0,
            100.0,
            "Ten boats lie there through the whole winter season",
        ),
        line(
            0.0,
            114.0,
            "and two more arrive in the spring of each year.",
        ),
    ]);
    assert_eq!(
        laid.blocks[..3],
        [
            heading(1, "Annual report"),
            heading(2, "Berths"),
            heading(3, "North side")
        ]
    );
}

#[test]
fn bullets_and_numbers_make_lists() {
    let laid = page(&[
        line(0.0, 0.0, "• rope"),
        line(0.0, 14.0, "• fenders and"),
        line(14.0, 28.0, "spare lines"),
        line(0.0, 60.0, "1. cast off"),
        line(0.0, 74.0, "2. leave"),
    ]);
    let list = |items: &[&str]| Block::List {
        items: items.iter().map(|i| (*i).into()).collect(),
    };
    assert_eq!(
        laid.blocks,
        [
            list(&["rope", "fenders and spare lines"]),
            list(&["1. cast off", "2. leave"])
        ]
    );
}

#[test]
fn aligned_cells_make_a_table() {
    let rows = [
        ["Boat", "Berth", "Fee"],
        ["Gull", "4", "120"],
        ["Tern", "12", "95"],
    ];
    let mut lines = vec![line(0.0, 0.0, "Fees of this month")];
    for (i, row) in rows.iter().enumerate() {
        for (j, cell) in row.iter().enumerate() {
            lines.push(line(j as f32 * 90.0, 30.0 + i as f32 * 16.0, cell));
        }
    }
    let laid = page(&lines);
    let rows = rows
        .iter()
        .map(|r| r.iter().map(|c| (*c).into()).collect())
        .collect();
    assert_eq!(laid.blocks[1], Block::Table { head: true, rows });
}

/// One long name takes away the space between two columns.
#[test]
fn a_cell_that_touches_the_next_column_does_not_join_the_two() {
    let names = [
        "anna.berg",
        "diederick.van.der.haven",
        "kim.ito",
        "lars.dahl",
    ];
    let mut rows = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let y = i as f32 * 16.0;
        rows.push(line(0.0, y, name));
        rows.push(line(118.0, y, "Normal"));
        rows.push(line(200.0, y, "Port Example"));
    }
    let laid = page(&rows);
    let [Block::Table { rows, .. }] = &laid.blocks[..] else {
        panic!("{:?}", laid.blocks);
    };
    for (row, name) in rows.iter().zip(names) {
        assert_eq!(row[..], [name, "Normal", "Port Example"]);
    }
}

#[test]
fn a_word_that_was_split_is_whole_again() {
    let mut words = line(0.0, 0.0, "Afri");
    words.extend(line(21.0, 0.0, "ca"));
    words.extend(line(34.5, 0.0, "coast"));
    assert_eq!(lay_out(words).words.trim(), "Africa coast");
}

#[test]
fn a_lone_number_at_the_right_of_its_column_is_no_column() {
    let mut rows = Vec::new();
    for i in 0..8 {
        let y = i as f32 * 16.0;
        rows.push(line(0.0, y, "berth"));
        rows.push(match i {
            4 => line(150.0, y, "2019"),
            _ => line(80.0, y, "Europe"),
        });
        rows.push(line(220.0, y, "Port Example"));
    }
    let laid = page(&rows);
    let [Block::Table { rows, .. }] = &laid.blocks[..] else {
        panic!("{:?}", laid.blocks);
    };
    assert_eq!(rows[4], ["berth", "2019", "Port Example"]);
    assert_eq!(rows[5], ["berth", "Europe", "Port Example"]);
}

#[test]
fn two_rows_are_not_a_table() {
    let laid = page(&[
        line(0.0, 0.0, "Total"),
        line(200.0, 0.0, "42"),
        line(0.0, 14.0, "Paid"),
        line(200.0, 14.0, "40"),
    ]);
    assert_eq!(laid.words, "Total 42\nPaid 40");
    assert!(matches!(laid.blocks[..], [Block::Text { .. }]));
}

#[test]
fn a_hyphen_goes_only_when_the_word_is_known() {
    let laid = page(&[
        line(
            0.0,
            0.0,
            "Everyone at the harbour must read the whole sched-",
        ),
        line(
            0.0,
            14.0,
            "ule before the season and keep to all of the well-",
        ),
        line(0.0, 28.0, "known rules of the schedule."),
    ]);
    let all = laid.blocks[0].plain();
    assert!(all.contains("whole schedule before"), "{all}");
    assert!(all.contains("well-known"), "{all}");
}

#[test]
fn seen_words_of_the_same_letters_have_the_same_size() {
    let small = Word::seen("some".into(), 0.0, 0.0, 20.0, 5.3);
    let full = Word::seen("Sky".into(), 0.0, 0.0, 20.0, 9.3);
    assert!((small.size - full.size).abs() < 0.1);
}

#[test]
fn doubt_only_when_justified() {
    let fine = page(&[line(
        0.0,
        0.0,
        "all of these ten words are very clear to read indeed",
    )]);
    assert_eq!(doubt(&fine), None);
    let bad = page(&[line(0.0, 0.0, "a ~|^ b }{~ c ^^| d |~} e <>| f")]);
    assert_eq!(
        doubt(&bad).unwrap(),
        "Few words were recognised with certainty"
    );
    assert_eq!(doubt(&Layout::default()), None);
}
