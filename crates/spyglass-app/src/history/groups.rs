//! The history grouped by day, month or type: the names of the groups, and where each tile and
//! heading is. The list is read in parts, so the groups are counted on their own, before it.
use super::{
    dates,
    grid::{GAP, TILE},
};
use spyglass_core::history::Kind;
use std::ops::Range;

/// The room of a heading above its group.
const HEADING: f32 = 30.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupBy {
    #[default]
    Nothing,
    Day,
    Month,
    Type,
}

impl GroupBy {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Nothing, "No groups"),
        (Self::Day, "By day"),
        (Self::Month, "By month"),
        (Self::Type, "By type"),
    ];
}

/// One group, in the order of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// Empty: no heading.
    pub name: String,
    pub count: usize,
}

/// `outline` is the kind and time of every capture, in the order of the list.
pub fn sections(
    outline: &[(Kind, i64)],
    by: GroupBy,
    now_ms: i64,
    local_minutes: fn(i64) -> i32,
) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    // A name is made for each new day, not for each capture.
    let mut day = None;
    let mut name = String::new();
    for &(kind, time) in outline {
        match by {
            GroupBy::Nothing => {}
            GroupBy::Type => name = type_name(kind).into(),
            GroupBy::Day | GroupBy::Month => {
                let this = dates::day_of(time, local_minutes);
                if day.replace(this) != Some(this) {
                    name = match by {
                        GroupBy::Day => dates::day_name(time, now_ms, local_minutes),
                        _ => dates::month_name(time, local_minutes),
                    };
                }
            }
        }
        match sections.last_mut() {
            Some(last) if last.name == name => last.count += 1,
            _ => sections.push(Section {
                name: name.clone(),
                count: 1,
            }),
        }
    }
    sections
}

fn type_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Image => "Pictures",
        Kind::Video => "Videos",
        Kind::Animation => "Animations",
        Kind::Audio => "Audio",
        Kind::Document => "Documents",
        Kind::Transcript => "Transcripts",
    }
}

struct Block<'a> {
    name: &'a str,
    /// Place of its first capture in the list.
    start: usize,
    count: usize,
    /// Of the heading, and of the first row of tiles.
    top: f32,
    tiles: f32,
}

pub struct Layout<'a> {
    columns: usize,
    blocks: Vec<Block<'a>>,
    height: f32,
}

pub struct Row {
    pub places: Range<usize>,
    pub y: f32,
}

/// What is in view.
pub struct Shown<'a> {
    pub headings: Vec<(&'a str, f32)>,
    pub rows: Vec<Row>,
}

const ROW: f32 = TILE.y + GAP;

impl<'a> Layout<'a> {
    pub fn new(sections: &'a [Section], columns: usize) -> Self {
        let columns = columns.max(1);
        let (mut start, mut top) = (0, 0.0);
        let blocks = sections
            .iter()
            .filter(|s| s.count > 0)
            .map(|section| {
                let heading = if section.name.is_empty() {
                    0.0
                } else {
                    HEADING
                };
                let block = Block {
                    name: &section.name,
                    start,
                    count: section.count,
                    top,
                    tiles: top + heading,
                };
                start += section.count;
                top = block.tiles + section.count.div_ceil(columns) as f32 * ROW;
                block
            })
            .collect();
        Self {
            columns,
            blocks,
            height: (top - GAP).max(0.0),
        }
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn total(&self) -> usize {
        self.blocks.last().map_or(0, |b| b.start + b.count)
    }

    fn block_of(&self, index: usize) -> usize {
        let after = self.blocks.partition_point(|b| b.start <= index);
        after.saturating_sub(1)
    }

    /// The top of this tile, and the top of what belongs in view with it: in the first row of a
    /// group, that is its heading.
    pub fn place_of(&self, index: usize) -> (f32, f32) {
        let Some(block) = self.blocks.get(self.block_of(index)) else {
            return (0.0, 0.0);
        };
        let row = (index - block.start) / self.columns;
        let top = block.tiles + row as f32 * ROW;
        let with = if row == 0 { block.top } else { top };
        (with, top)
    }

    /// One row up in the same column, also into the group above.
    pub fn up(&self, index: usize) -> usize {
        let at = self.block_of(index);
        let Some(block) = self.blocks.get(at) else {
            return index;
        };
        let local = index - block.start;
        if local >= self.columns {
            return index - self.columns;
        }
        let Some(above) = at.checked_sub(1).map(|at| &self.blocks[at]) else {
            return index;
        };
        let last_row = (above.count - 1) / self.columns * self.columns;
        above.start + (last_row + local).min(above.count - 1)
    }

    pub fn down(&self, index: usize) -> usize {
        let at = self.block_of(index);
        let Some(block) = self.blocks.get(at) else {
            return index;
        };
        let local = index - block.start;
        if local / self.columns < (block.count - 1) / self.columns {
            return block.start + (local + self.columns).min(block.count - 1);
        }
        match self.blocks.get(at + 1) {
            Some(below) => below.start + (local % self.columns).min(below.count - 1),
            None => block.start + block.count - 1,
        }
    }

    /// What lies between these two heights.
    pub fn shown(&self, from: f32, to: f32) -> Shown<'a> {
        let mut shown = Shown {
            headings: Vec::new(),
            rows: Vec::new(),
        };
        let first = self.blocks.partition_point(|b| b.top <= from);
        for block in &self.blocks[first.saturating_sub(1)..] {
            if block.top > to {
                break;
            }
            if !block.name.is_empty() && block.tiles > from {
                shown.headings.push((block.name, block.top));
            }
            let rows = block.count.div_ceil(self.columns);
            let start = ((from - block.tiles) / ROW).floor().max(0.0) as usize;
            let end = ((to - block.tiles) / ROW).ceil().max(0.0) as usize;
            for row in start..end.min(rows) {
                let place = block.start + row * self.columns;
                let end = (place + self.columns).min(block.start + block.count);
                shown.rows.push(Row {
                    places: place..end,
                    y: block.tiles + row as f32 * ROW,
                });
            }
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 24 December 2026, 10:14 in a place one hour east of Greenwich.
    const NOW: i64 = 1_798_103_640_000;
    const DAY: i64 = 86_400_000;
    fn east(_: i64) -> i32 {
        60
    }

    fn named(sections: &[Section]) -> Vec<(&str, usize)> {
        sections
            .iter()
            .map(|s| (s.name.as_str(), s.count))
            .collect()
    }

    #[test]
    fn captures_are_grouped_by_day_month_and_type() {
        use Kind::{Audio, Image};
        let outline = [
            (Image, NOW),
            (Audio, NOW - 3_600_000),
            (Image, NOW - DAY),
            (Image, NOW - 30 * DAY),
        ];
        let by = |by| sections(&outline, by, NOW, east);
        assert_eq!(
            named(&by(GroupBy::Day)),
            [("Today", 2), ("Yesterday", 1), ("24 November 2026", 1)]
        );
        assert_eq!(
            named(&by(GroupBy::Month)),
            [("December 2026", 3), ("November 2026", 1)]
        );
        let sorted = [(Image, NOW), (Image, NOW - DAY), (Audio, NOW)];
        let types = sections(&sorted, GroupBy::Type, NOW, east);
        assert_eq!(named(&types), [("Pictures", 2), ("Audio", 1)]);
    }

    #[test]
    fn the_arrows_cross_groups_in_the_same_column() {
        let section = |name: &str, count| Section {
            name: name.into(),
            count,
        };
        // Three columns: 0 1 2 / 3 4, then 5 / then 6 7 8.
        let all = [section("a", 5), section("b", 1), section("c", 3)];
        let layout = Layout::new(&all, 3);
        assert_eq!(layout.total(), 9);
        assert_eq!([1, 2, 4].map(|i| layout.down(i)), [4, 4, 5]);
        assert_eq!([5, 6, 8].map(|i| layout.down(i)), [6, 8, 8]);
        assert_eq!([0, 3, 5, 8].map(|i| layout.up(i)), [0, 0, 3, 5]);
        assert_eq!(layout.place_of(0), (0.0, HEADING));
        assert_eq!(layout.place_of(3), (HEADING + ROW, HEADING + ROW));
        let shown = layout.shown(0.0, 1.0);
        assert_eq!(shown.headings, [("a", 0.0)]);
        assert_eq!(shown.rows.len(), 0);
        let rows = layout.shown(0.0, layout.height()).rows;
        assert_eq!(rows.iter().map(|r| r.places.len()).sum::<usize>(), 9);
    }
}
