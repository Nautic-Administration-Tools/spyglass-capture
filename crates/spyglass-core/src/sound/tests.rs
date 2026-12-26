use super::*;
use crate::ai::Segment;

fn parts(edit: &Edit) -> Vec<(u64, u64)> {
    edit.pieces().iter().map(|p| (p.from_ms, p.to_ms)).collect()
}

#[test]
fn delete_keep_and_length() {
    let mut edit = Edit::new(10_000);
    edit.delete(2_000, 3_000);
    assert_eq!(parts(&edit), [(0, 2_000), (3_000, 10_000)]);
    assert_eq!(edit.length(), 9_000);
    edit.keep(1_000, 5_000);
    assert_eq!(parts(&edit), [(1_000, 2_000), (3_000, 6_000)]);
    edit.delete(0, 99_999);
    assert_eq!(edit.length(), 0);
    assert!(Edit::new(0).pieces().is_empty());
}

#[test]
fn times_go_to_the_original_and_back() {
    let mut edit = Edit::new(10_000);
    edit.delete(2_000, 3_000);
    assert_eq!(edit.original_at(1_999), Some(1_999));
    assert_eq!(edit.original_at(2_000), Some(3_000));
    assert_eq!(edit.original_at(9_000), None);
    assert_eq!(edit.edit_at(2_500), None);
    assert_eq!(edit.edit_at(5_000), Some(4_000));
}

#[test]
fn cut_paste_and_move() {
    let mut edit = Edit::new(10_000);
    let copied = edit.copy(1_000, 2_000);
    edit.delete(1_000, 2_000);
    edit.insert(5_000, &copied);
    assert_eq!(
        parts(&edit),
        [(0, 1_000), (2_000, 6_000), (1_000, 2_000), (6_000, 10_000)]
    );
    let mut moved = Edit::new(10_000);
    assert_eq!(moved.move_range(1_000, 2_000, 6_000), Some((5_000, 6_000)));
    assert_eq!(moved, edit);
    assert_eq!(moved.move_range(5_000, 6_000, 5_500), None);
    // And back, which is one piece again.
    assert_eq!(moved.move_range(5_000, 6_000, 1_000), Some((1_000, 2_000)));
    assert!(moved.is_unchanged());
}

#[test]
fn silence_louder_and_fades() {
    let mut edit = Edit::new(1_000);
    edit.gain(0, 500, 2.0);
    assert_eq!(edit.pieces()[0].gain, 2.0);
    edit.gain(0, 500, 100.0);
    assert_eq!(edit.pieces()[0].gain, MOST_GAIN);
    edit.silence(500, 1_000);
    assert_eq!(edit.pieces()[1].loudness(700.0), 0.0);
    let mut edit = Edit::new(1_000);
    edit.fade_in(0, 500);
    edit.fade_out(500, 1_000);
    let loud = |ms: u64| {
        let at = edit.original_at(ms).unwrap();
        let piece = edit.placed().find(|(s, p)| ms < s + p.length()).unwrap().1;
        piece.loudness(at as f64)
    };
    assert_eq!((loud(0), loud(250), loud(500)), (0.0, 0.5, 1.0));
    assert!(loud(999) < 0.01);
}

#[test]
fn a_fade_over_pieces_goes_on_across_the_join() {
    let mut edit = Edit::new(3_000);
    edit.delete(1_000, 2_000);
    edit.fade_in(0, 2_000);
    let pieces = edit.pieces();
    assert_eq!(pieces[0].loudness(999.0), 0.4995);
    assert_eq!(pieces[1].loudness(2_000.0), 0.5);
}

#[test]
fn undo_and_redo() {
    let mut history = History::new(Edit::new(5_000));
    history.change(|e| e.delete(0, 1_000));
    history.change(|e| e.delete(9_000, 9_000));
    assert!(history.can_undo() && !history.can_redo());
    history.undo();
    assert!(history.edit().is_unchanged() && history.can_redo());
    history.redo();
    assert_eq!(history.edit().length(), 4_000);
    history.undo();
    history.change(|e| e.keep(0, 100));
    assert!(!history.can_redo());
}

#[test]
fn the_transcript_is_cut_along() {
    let line = |from_ms, to_ms, text: &str| Segment {
        from_ms,
        to_ms,
        text: text.into(),
        ..Segment::default()
    };
    let lines = [
        line(0, 1_000, "one"),
        line(1_000, 2_000, "two"),
        line(2_000, 3_000, "three"),
    ];
    let mut edit = Edit::new(3_000);
    edit.delete(1_000, 2_000);
    let said = edit.said(&lines);
    let got: Vec<_> = said
        .iter()
        .map(|s| (s.index, s.segment.from_ms, s.segment.to_ms))
        .collect();
    assert_eq!(got, [(0, 0, 1_000), (2, 1_000, 2_000)]);
    edit.silence(0, 1_000);
    assert_eq!(edit.said(&lines).len(), 1);
}

/// Sample `n` of the original is `n`, so what comes out says where it came from.
struct Count {
    at: u64,
    end: u64,
    seeks: usize,
}

impl Original for Count {
    fn seek(&mut self, ms: u64) -> Result<(), String> {
        (self.at, self.seeks) = (ms * 8, self.seeks + 1);
        Ok(())
    }
    fn read(&mut self) -> Result<Option<Vec<f32>>, String> {
        let count = 100.min(self.end.saturating_sub(self.at));
        let out = (self.at..self.at + count).map(|n| n as f32 / 1e5).collect();
        self.at += count;
        Ok((count > 0).then_some(out))
    }
}

fn render(edit: &Edit, from_ms: u64) -> (Vec<u64>, usize) {
    let mut original = Count {
        at: 0,
        end: 8_000,
        seeks: 0,
    };
    let mut render = Render::new(edit, 8_000, 1, from_ms);
    let mut all = Vec::new();
    while let Some(more) = render.next(&mut original).unwrap() {
        all.extend(more.iter().map(|s| (s * 1e5).round() as u64));
    }
    (all, original.seeks)
}

#[test]
fn the_edit_is_rendered_from_the_original() {
    let mut edit = Edit::new(1_000);
    edit.delete(100, 200);
    edit.silence(300, 400);
    let (samples, seeks) = render(&edit, 0);
    assert_eq!(samples.len(), 900 * 8);
    assert_eq!((samples[0], samples[799], samples[800]), (0, 799, 1_600));
    assert_eq!(samples[300 * 8], 0);
    assert_eq!(samples[400 * 8], 500 * 8);
    assert_eq!(seeks, 3, "only where the original does not go on");
    let (later, _) = render(&edit, 150);
    assert_eq!((later.len(), later[0]), (750 * 8, 250 * 8));
    // A file that is shorter than it said gives silence at the end.
    let (long, _) = render(&Edit::new(1_200), 0);
    assert_eq!((long.len(), long[9_599]), (9_600, 0));
}

#[test]
fn peaks_of_every_level_agree() {
    let mut peaks = Peaks::new(1_000, 2);
    let samples: Vec<f32> = (0..2 * 100_000)
        .map(|i| if i == 2 * 54_321 { -1.0 } else { 0.25 })
        .collect();
    for chunk in samples.chunks(777 * 2) {
        peaks.push(chunk);
    }
    peaks.finish();
    assert_eq!(peaks.length_ms(), 100_000);
    let all = peaks.range(0, 100_000).unwrap();
    assert_eq!((all.low, all.high), (-32_767, 8_191));
    assert_eq!(peaks.range(54_320, 54_330).unwrap().low, -32_767);
    assert_eq!(peaks.range(54_330, 100_000).unwrap().low, 0);
    assert_eq!(peaks.range(100_000, 200_000), None);
}
