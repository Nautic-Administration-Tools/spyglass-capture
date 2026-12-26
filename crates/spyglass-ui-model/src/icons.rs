//! Icons as shapes on a 16 x 16 grid. Each has its own shape and its own colour. Both programs
//! paint the same shapes with their own drawing library.
use crate::palette::{Palette, Rgb};

/// Positions and sizes are grid units.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Line {
        points: Vec<(f32, f32)>,
        width: f32,
        closed: bool,
    },
    /// Convex.
    Fill {
        points: Vec<(f32, f32)>,
    },
    /// A filled rectangle: x, y, width, height.
    Block {
        area: [f32; 4],
        radius: f32,
    },
    /// An outlined rectangle.
    Frame {
        area: [f32; 4],
        radius: f32,
        width: f32,
    },
    Dot {
        at: (f32, f32),
        radius: f32,
    },
    Ring {
        at: (f32, f32),
        radius: f32,
        width: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    CaptureRegion,
    CaptureWindow,
    CaptureFullScreen,
    CaptureText,
    CaptureLastRegion,
    CaptureAllScreens,
    CaptureDelayed,
    /// A film camera.
    CaptureVideo,
    /// A microphone.
    RecordAudio,
    /// A loudspeaker, for what the computer plays.
    Speakers,
    StopRecording,
    Play,
    PauseRecording,
    ShowInFolder,
    Copy,
    Edit,
    SaveAs,
    /// A diskette, for writing over the file itself.
    Save,
    Share,
    Pin,
    ShowPanel,
    OpenHome,
    /// A picture with a pencil over it.
    OpenEditor,
    OpenHistory,
    OpenSettings,
    /// A question mark in a ring.
    Help,
    /// Head and shoulders, for somebody who speaks.
    Person,
    Quit,
    Close,
    Check,
    Warning,
    Working,
    Keyboard,
    TryAgain,
    Add,
    Folder,
    Delete,
    Plugin,
    Link,
    /// A sparkle, for changes to the whole picture.
    Effects,
    /// A star with five points, for favourites.
    Star,
    /// A picture without its file.
    Missing,
    /// The spyglass itself.
    App,
}

/// Teal, blue, purple, orange, green, pink, red and grey, readable on both themes.
pub fn colour(icon: Icon, p: &Palette) -> Rgb {
    let pick = |light: Rgb, dark: Rgb| if p.dark { dark } else { light };
    match icon {
        Icon::CaptureRegion | Icon::App | Icon::OpenHome => p.accent,
        Icon::CaptureWindow | Icon::Copy => pick([32, 96, 190], [124, 182, 255]),
        Icon::CaptureFullScreen | Icon::Share | Icon::Effects => {
            pick([118, 62, 176], [200, 162, 255])
        }
        Icon::CaptureText | Icon::Edit | Icon::OpenEditor => pick([176, 82, 0], [255, 178, 102]),
        Icon::SaveAs | Icon::Save | Icon::Check | Icon::CaptureVideo => p.good,
        Icon::RecordAudio => pick([124, 78, 40], [226, 182, 142]),
        Icon::Speakers => pick([32, 96, 190], [124, 182, 255]),
        Icon::Play => p.accent,
        Icon::ShowInFolder => pick([176, 82, 0], [255, 178, 102]),
        Icon::StopRecording => p.bad,
        Icon::PauseRecording => p.muted,
        Icon::Pin | Icon::Plugin | Icon::CaptureLastRegion => pick([184, 36, 104], [255, 145, 190]),
        Icon::CaptureAllScreens => pick([112, 92, 0], [222, 204, 92]),
        Icon::Folder => pick([176, 82, 0], [255, 178, 102]),
        Icon::Link => pick([32, 96, 190], [124, 182, 255]),
        Icon::Add => p.good,
        Icon::Missing => p.muted,
        Icon::Quit | Icon::Delete | Icon::CaptureDelayed => p.bad,
        Icon::Warning | Icon::Star => p.warn,
        Icon::ShowPanel | Icon::OpenHistory | Icon::OpenSettings => p.muted,
        Icon::Person => p.accent,
        Icon::Help => pick([32, 96, 190], [124, 182, 255]),
        Icon::Close | Icon::Working | Icon::Keyboard | Icon::TryAgain => p.muted,
    }
}

struct Pen(Vec<Shape>);

impl Pen {
    fn line(&mut self, points: &[(f32, f32)], width: f32) {
        self.0.push(Shape::Line {
            points: points.to_vec(),
            width,
            closed: false,
        });
    }
    fn outline(&mut self, points: &[(f32, f32)], width: f32) {
        self.0.push(Shape::Line {
            points: points.to_vec(),
            width,
            closed: true,
        });
    }
    fn fill(&mut self, points: &[(f32, f32)]) {
        self.0.push(Shape::Fill {
            points: points.to_vec(),
        });
    }
    fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        self.0.push(Shape::Frame {
            area: [x, y, w, h],
            radius,
            width: 1.5,
        });
    }
    fn block(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        self.0.push(Shape::Block {
            area: [x, y, w, h],
            radius,
        });
    }
    fn dot(&mut self, x: f32, y: f32, radius: f32) {
        self.0.push(Shape::Dot { at: (x, y), radius });
    }
    fn ring(&mut self, x: f32, y: f32, radius: f32, width: f32) {
        self.0.push(Shape::Ring {
            at: (x, y),
            radius,
            width,
        });
    }
}

pub fn shapes(icon: Icon) -> Vec<Shape> {
    let mut pen = Pen(Vec::new());
    match icon {
        Icon::CaptureRegion => {
            for (x, y, dx, dy) in [
                (2.0, 2.0, 1.0, 1.0),
                (14.0, 2.0, -1.0, 1.0),
                (14.0, 14.0, -1.0, -1.0),
                (2.0, 14.0, 1.0, -1.0),
            ] {
                pen.line(&[(x, y + 4.0 * dy), (x, y), (x + 4.0 * dx, y)], 1.8);
            }
            pen.line(&[(8.0, 5.0), (8.0, 11.0)], 1.6);
            pen.line(&[(5.0, 8.0), (11.0, 8.0)], 1.6);
        }
        Icon::CaptureWindow => {
            pen.frame(1.5, 2.5, 13.0, 11.0, 1.5);
            pen.block(1.5, 2.5, 13.0, 3.4, 1.2);
        }
        Icon::CaptureFullScreen => {
            pen.block(1.0, 2.0, 14.0, 9.5, 1.2);
            pen.block(7.0, 11.0, 2.0, 2.5, 0.0);
            pen.block(4.5, 13.0, 7.0, 1.5, 0.5);
        }
        Icon::CaptureText => {
            pen.block(2.5, 2.0, 11.0, 2.2, 0.0);
            pen.block(2.5, 2.0, 1.8, 4.0, 0.0);
            pen.block(11.7, 2.0, 1.8, 4.0, 0.0);
            pen.block(6.9, 2.0, 2.2, 12.0, 0.0);
            pen.block(5.0, 12.4, 6.0, 1.6, 0.0);
        }
        Icon::CaptureLastRegion => {
            // The corners of a region around an arrow that goes round.
            for (x, y, dx, dy) in [
                (1.5, 1.5, 1.0, 1.0),
                (14.5, 1.5, -1.0, 1.0),
                (14.5, 14.5, -1.0, -1.0),
                (1.5, 14.5, 1.0, -1.0),
            ] {
                pen.line(&[(x, y + 2.6 * dy), (x, y), (x + 2.6 * dx, y)], 1.6);
            }
            let arc: Vec<_> = (0..=16)
                .map(|i| {
                    let a = (20.0 + 260.0 * i as f32 / 16.0).to_radians();
                    (8.0 + 3.4 * a.cos(), 8.4 + 3.4 * a.sin())
                })
                .collect();
            pen.line(&arc, 1.5);
            pen.fill(&[(8.4, 2.6), (12.0, 5.2), (8.4, 7.4)]);
        }
        Icon::CaptureAllScreens => {
            pen.block(0.8, 3.0, 6.8, 6.0, 0.8);
            pen.block(8.6, 3.0, 6.8, 6.0, 0.8);
            for x in [4.2, 12.0] {
                pen.block(x - 0.7, 8.8, 1.4, 2.8, 0.0);
                pen.block(x - 2.4, 11.4, 4.8, 1.5, 0.4);
            }
        }
        Icon::CaptureDelayed => {
            // A stopwatch.
            pen.ring(8.0, 9.2, 5.4, 1.7);
            pen.block(6.2, 0.8, 3.6, 1.8, 0.4);
            pen.line(&[(8.0, 6.4), (8.0, 9.4), (10.0, 10.6)], 1.5);
            pen.line(&[(12.4, 3.4), (13.8, 4.8)], 1.7);
        }
        Icon::CaptureVideo => {
            pen.block(1.0, 4.0, 9.5, 8.5, 1.5);
            pen.fill(&[(10.8, 8.2), (15.0, 4.8), (15.0, 11.8)]);
        }
        Icon::RecordAudio => {
            pen.block(5.5, 1.0, 5.0, 8.5, 2.5);
            pen.line(
                &[
                    (3.0, 7.0),
                    (3.6, 9.9),
                    (5.6, 11.6),
                    (8.0, 12.1),
                    (10.4, 11.6),
                    (12.4, 9.9),
                    (13.0, 7.0),
                ],
                1.4,
            );
            pen.line(&[(8.0, 12.1), (8.0, 14.8)], 1.4);
            pen.line(&[(5.0, 14.8), (11.0, 14.8)], 1.4);
        }
        Icon::Speakers => {
            pen.block(1.0, 5.5, 3.5, 5.0, 0.4);
            pen.fill(&[(4.0, 5.5), (8.0, 2.0), (8.0, 14.0), (4.0, 10.5)]);
            pen.line(&[(10.2, 5.5), (11.2, 8.0), (10.2, 10.5)], 1.4);
            pen.line(&[(12.4, 3.4), (14.2, 8.0), (12.4, 12.6)], 1.4);
        }
        Icon::StopRecording => pen.block(3.5, 3.5, 9.0, 9.0, 1.2),
        Icon::Play => pen.fill(&[(4.0, 2.5), (13.5, 8.0), (4.0, 13.5)]),
        Icon::PauseRecording => {
            pen.block(3.8, 3.0, 2.8, 10.0, 0.6);
            pen.block(9.4, 3.0, 2.8, 10.0, 0.6);
        }
        Icon::ShowInFolder => {
            pen.line(
                &[
                    (1.5, 12.5),
                    (1.5, 3.0),
                    (6.0, 3.0),
                    (7.5, 5.0),
                    (14.5, 5.0),
                    (14.5, 12.5),
                ],
                1.5,
            );
            pen.line(&[(1.5, 12.5), (14.5, 12.5)], 1.5);
            pen.dot(8.0, 8.8, 1.7);
        }
        Icon::Copy => {
            pen.line(
                &[
                    (4.0, 11.0),
                    (2.0, 11.0),
                    (2.0, 2.0),
                    (10.0, 2.0),
                    (10.0, 4.0),
                ],
                1.5,
            );
            pen.block(5.5, 5.5, 8.5, 9.0, 1.2);
        }
        Icon::Edit => {
            pen.fill(&[(11.0, 1.6), (14.4, 5.0), (6.2, 13.2), (2.8, 9.8)]);
            pen.fill(&[(2.2, 10.8), (5.2, 13.8), (1.4, 14.6)]);
        }
        Icon::SaveAs => {
            pen.block(7.0, 1.5, 2.0, 6.0, 0.0);
            pen.fill(&[(3.8, 6.6), (12.2, 6.6), (8.0, 11.0)]);
            pen.line(&[(2.0, 10.0), (2.0, 14.0), (14.0, 14.0), (14.0, 10.0)], 1.8);
        }
        Icon::Save => {
            pen.line(
                &[
                    (2.2, 2.2),
                    (11.2, 2.2),
                    (13.8, 4.8),
                    (13.8, 13.8),
                    (2.2, 13.8),
                    (2.2, 2.2),
                ],
                1.6,
            );
            pen.block(5.0, 2.2, 5.0, 3.8, 0.0);
            pen.block(4.6, 8.6, 6.8, 5.2, 0.0);
        }
        Icon::Share => {
            pen.line(&[(12.0, 3.5), (4.0, 8.0), (12.0, 12.5)], 1.5);
            pen.dot(12.2, 3.4, 2.4);
            pen.dot(3.8, 8.0, 2.4);
            pen.dot(12.2, 12.6, 2.4);
        }
        Icon::Pin => {
            pen.block(4.5, 1.5, 7.0, 1.8, 0.5);
            pen.fill(&[(5.8, 3.0), (10.2, 3.0), (10.8, 8.0), (5.2, 8.0)]);
            pen.block(3.0, 7.8, 10.0, 1.9, 0.6);
            pen.line(&[(8.0, 9.5), (8.0, 15.0)], 1.5);
        }
        Icon::ShowPanel => {
            pen.frame(1.5, 3.0, 13.0, 10.0, 1.5);
            pen.fill(&[(3.0, 11.8), (6.4, 7.0), (9.8, 11.8)]);
            pen.dot(11.2, 6.2, 1.3);
        }
        Icon::OpenHome => {
            pen.fill(&[(1.2, 8.0), (8.0, 1.6), (14.8, 8.0)]);
            pen.block(3.5, 7.6, 9.0, 6.6, 0.0);
        }
        Icon::OpenEditor => {
            pen.line(
                &[
                    (8.5, 3.0),
                    (1.5, 3.0),
                    (1.5, 14.0),
                    (13.0, 14.0),
                    (13.0, 8.5),
                ],
                1.5,
            );
            pen.fill(&[(12.4, 1.2), (14.8, 3.6), (8.6, 9.8), (6.2, 7.4)]);
            pen.fill(&[(5.6, 8.2), (7.8, 10.4), (4.8, 11.2)]);
        }
        Icon::OpenHistory => {
            pen.ring(8.0, 8.0, 6.2, 1.6);
            pen.line(&[(8.0, 4.0), (8.0, 8.3), (11.0, 10.0)], 1.6);
        }
        Icon::OpenSettings => {
            for (y, x) in [(3.5, 10.5), (8.0, 5.0), (12.5, 9.5)] {
                pen.line(&[(1.5, y), (14.5, y)], 1.4);
                pen.dot(x, y, 2.0);
            }
        }
        Icon::Person => {
            pen.ring(8.0, 5.0, 2.9, 1.5);
            pen.line(
                &[
                    (2.4, 14.2),
                    (3.0, 11.9),
                    (4.8, 10.4),
                    (8.0, 9.9),
                    (11.2, 10.4),
                    (13.0, 11.9),
                    (13.6, 14.2),
                ],
                1.5,
            );
        }
        Icon::Help => {
            pen.ring(8.0, 8.0, 6.4, 1.5);
            pen.line(
                &[
                    (5.8, 6.2),
                    (6.6, 4.8),
                    (8.0, 4.3),
                    (9.5, 4.8),
                    (10.2, 6.1),
                    (9.6, 7.5),
                    (8.0, 8.6),
                    (8.0, 9.6),
                ],
                1.5,
            );
            pen.dot(8.0, 11.9, 1.0);
        }
        Icon::Quit => {
            let arc: Vec<_> = (0..=20)
                .map(|i| {
                    let a = (-50.0 + 280.0 * i as f32 / 20.0).to_radians();
                    (8.0 + 5.6 * a.cos(), 8.8 + 5.6 * a.sin())
                })
                .collect();
            pen.line(&arc, 1.7);
            pen.line(&[(8.0, 1.5), (8.0, 7.5)], 1.7);
        }
        Icon::Close => {
            pen.line(&[(3.5, 3.5), (12.5, 12.5)], 1.6);
            pen.line(&[(12.5, 3.5), (3.5, 12.5)], 1.6);
        }
        Icon::Check => pen.line(&[(2.5, 8.5), (6.5, 12.5), (13.5, 4.0)], 2.2),
        Icon::Warning => {
            pen.outline(&[(8.0, 1.5), (15.0, 14.0), (1.0, 14.0)], 1.6);
            pen.line(&[(8.0, 6.0), (8.0, 10.2)], 1.7);
            pen.dot(8.0, 12.0, 0.95);
        }
        Icon::Working => {
            pen.dot(3.0, 8.0, 1.5);
            pen.dot(8.0, 8.0, 1.5);
            pen.dot(13.0, 8.0, 1.5);
        }
        Icon::Keyboard => {
            pen.frame(1.0, 3.5, 14.0, 9.0, 1.5);
            for x in [4.0, 6.7, 9.3, 12.0] {
                pen.dot(x, 6.5, 0.8);
            }
            pen.line(&[(5.0, 9.8), (11.0, 9.8)], 1.4);
        }
        Icon::TryAgain => {
            let arc: Vec<_> = (0..=20)
                .map(|i| {
                    let a = (30.0 + 270.0 * i as f32 / 20.0).to_radians();
                    (8.0 + 5.4 * a.cos(), 8.4 + 5.4 * a.sin())
                })
                .collect();
            pen.line(&arc, 1.7);
            pen.fill(&[(9.2, 0.6), (14.0, 4.2), (8.6, 6.8)]);
        }
        Icon::Add => {
            pen.line(&[(8.0, 2.5), (8.0, 13.5)], 2.2);
            pen.line(&[(2.5, 8.0), (13.5, 8.0)], 2.2);
        }
        Icon::Folder => {
            pen.block(1.5, 2.5, 6.0, 3.0, 1.0);
            pen.block(1.5, 4.5, 13.0, 9.0, 1.2);
        }
        Icon::Delete => {
            pen.block(2.0, 3.2, 12.0, 1.7, 0.5);
            pen.block(6.0, 1.4, 4.0, 1.8, 0.5);
            pen.fill(&[(3.4, 6.0), (12.6, 6.0), (11.8, 14.6), (4.2, 14.6)]);
        }
        Icon::Plugin => {
            pen.block(2.5, 5.0, 9.0, 9.0, 1.2);
            pen.dot(7.0, 4.2, 2.3);
            pen.dot(12.3, 9.5, 2.3);
        }
        Icon::Link => {
            pen.line(
                &[(7.0, 4.5), (3.5, 4.5), (1.8, 8.0), (3.5, 11.5), (7.0, 11.5)],
                1.7,
            );
            pen.line(
                &[
                    (9.0, 4.5),
                    (12.5, 4.5),
                    (14.2, 8.0),
                    (12.5, 11.5),
                    (9.0, 11.5),
                ],
                1.7,
            );
            pen.line(&[(5.5, 8.0), (10.5, 8.0)], 1.7);
        }
        Icon::Effects => {
            pen.fill(&[(7.0, 1.0), (8.9, 8.0), (7.0, 15.0), (5.1, 8.0)]);
            pen.fill(&[(0.8, 8.0), (7.0, 6.1), (13.2, 8.0), (7.0, 9.9)]);
            pen.dot(13.0, 3.2, 1.5);
        }
        Icon::Star => {
            let corner = |i: u32| {
                let (sin, cos) = (i as f32 * 36.0_f32).to_radians().sin_cos();
                let radius = if i.is_multiple_of(2) { 7.4 } else { 3.1 };
                (8.0 + radius * sin, 8.6 - radius * cos)
            };
            pen.fill(&std::array::from_fn::<_, 10, _>(|i| corner(i as u32)));
        }
        Icon::Missing => {
            pen.frame(2.0, 2.0, 12.0, 12.0, 1.5);
            pen.line(&[(5.0, 11.0), (11.0, 5.0)], 1.5);
        }
        Icon::App => {
            pen.ring(6.5, 6.5, 4.8, 2.0);
            pen.fill(&[(10.9, 9.5), (14.8, 13.4), (13.4, 14.8), (9.5, 10.9)]);
            pen.line(&[(4.2, 6.5), (4.2, 4.6), (6.1, 4.6)], 1.1);
        }
    }
    pen.0
}

/// The program icon as RGBA for the tray, the taskbar and window titles: a white spyglass on teal.
pub fn app_icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32 / 32.0;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let (inside, teal) = (|d: f32| (0.5 - d).clamp(0.0, 1.0), [0.0, 109.0, 119.0]);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = ((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
            // Signed distances in units of a 32 pixel icon, times `s` for one pixel of smoothing.
            let (qx, qy) = ((px - 16.0).abs() - 8.5, (py - 16.0).abs() - 8.5);
            let tile = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 7.0;
            let lens = ((px - 13.5).hypot(py - 13.5) - 6.3).abs() - 1.7;
            let along = ((px - 18.6 + py - 18.6) / 2.0).clamp(0.0, 6.2);
            let handle = (px - 18.6 - along).hypot(py - 18.6 - along) - 2.2;
            let white = inside(lens.min(handle) * s);
            for c in teal {
                out.push((c + (255.0 - c) * white).round() as u8);
            }
            out.push((inside(tile * s) * 255.0).round() as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        commands::{Group, COMMANDS},
        palette::{contrast, DARK, LIGHT},
    };

    #[test]
    fn app_icon_has_a_clear_corner_and_a_solid_centre() {
        let icon = app_icon_rgba(32);
        assert_eq!(icon.len(), 32 * 32 * 4);
        assert_eq!(icon[3], 0);
        assert_eq!(
            icon[(16 * 32 + 3) * 4..(16 * 32 + 3) * 4 + 4],
            [0, 109, 119, 255]
        );
    }

    #[test]
    fn icons_differ_by_shape_and_colour() {
        for p in [&LIGHT, &DARK] {
            for a in COMMANDS {
                assert!(contrast(colour(a.icon, p), p.window) >= 4.5, "{:?}", a.icon);
                for b in COMMANDS.iter().filter(|b| b.id != a.id) {
                    // Stopping, pausing and going on look the same for video and audio.
                    if a.icon == b.icon {
                        assert!(a.group == Group::App || b.group == Group::App);
                        continue;
                    }
                    assert_ne!(shapes(a.icon), shapes(b.icon));
                    if a.group == b.group && a.group != Group::App {
                        assert_ne!(colour(a.icon, p), colour(b.icon, p));
                    }
                }
            }
        }
    }
}
