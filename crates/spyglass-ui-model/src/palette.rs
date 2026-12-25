//! The colours of both programs, light and dark.

/// Opaque sRGB.
pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Behind panels: the page colour.
    pub base: Rgb,
    pub window: Rgb,
    /// Raised or grouped content on a window.
    pub surface: Rgb,
    pub hover: Rgb,
    pub border: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    pub on_accent: Rgb,
    pub good: Rgb,
    pub warn: Rgb,
    pub bad: Rgb,
}

impl Palette {
    /// The line around a control. The plain `border` is too faint to show where a control ends.
    pub fn edge(&self) -> Rgb {
        mix(self.border, self.text, 0.45)
    }
}

pub static LIGHT: Palette = Palette {
    dark: false,
    base: [245, 247, 250],
    window: [255, 255, 255],
    surface: [245, 247, 250],
    hover: [228, 238, 242],
    border: [208, 215, 224],
    text: [30, 41, 56],
    muted: [84, 97, 115],
    accent: [0, 109, 119],
    on_accent: [255, 255, 255],
    good: [22, 110, 62],
    warn: [143, 82, 0],
    bad: [180, 35, 45],
};

pub static DARK: Palette = Palette {
    dark: true,
    base: [15, 23, 35],
    window: [29, 40, 59],
    surface: [25, 35, 52],
    hover: [43, 58, 82],
    border: [58, 74, 99],
    text: [229, 235, 243],
    muted: [163, 177, 196],
    accent: [86, 218, 207],
    on_accent: [9, 30, 38],
    good: [112, 214, 150],
    warn: [246, 190, 92],
    bad: [255, 143, 143],
};

pub fn palette(dark: bool) -> &'static Palette {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

/// A colour between two others. `part` runs from 0 to 1.
pub fn mix(from: Rgb, to: Rgb, part: f32) -> Rgb {
    std::array::from_fn(|i| {
        (f32::from(from[i]) + (f32::from(to[i]) - f32::from(from[i])) * part).round() as u8
    })
}

/// WCAG contrast.
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let light = |c: Rgb| {
        let [r, g, b] = c.map(|v| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_has_enough_contrast_everywhere() {
        for p in [&LIGHT, &DARK] {
            for text in [p.text, p.muted, p.accent, p.good, p.warn, p.bad] {
                for back in [p.window, p.surface, p.base, p.hover] {
                    let c = contrast(text, back);
                    assert!(c >= 4.5, "{text:?} on {back:?} (dark: {}): {c:.2}", p.dark);
                }
            }
            for back in [p.window, p.surface, p.base, p.hover] {
                assert!(contrast(p.edge(), back) >= 3.0, "edge on {back:?}");
            }
            assert!(contrast(p.on_accent, p.accent) >= 4.5);
        }
        assert!((contrast([255; 3], [0; 3]) - 21.0).abs() < 0.1);
    }
}
