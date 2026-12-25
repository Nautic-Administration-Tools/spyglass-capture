//! Paints egui output into a bitmap on the CPU, without a window or a graphics card.
//! Used for demo pictures and tests. It follows the blending of `egui_glow`.
use eframe::egui::{
    epaint::{ClippedPrimitive, Primitive, Vertex},
    ColorImage, ImageData, TextureFilter, TextureId, TexturesDelta,
};
use spyglass_core::Bitmap;
use std::collections::HashMap;

#[derive(Default)]
pub struct Raster {
    textures: HashMap<TextureId, (ColorImage, TextureFilter)>,
}

impl Raster {
    pub fn update(&mut self, delta: &TexturesDelta) {
        for (id, changes) in &delta.set {
            for change in changes {
                let ImageData::Color(image) = &change.image;
                let Some([x, y]) = change.pos else {
                    let filter = change.options.magnification;
                    self.textures
                        .insert(*id, (ColorImage::clone(image), filter));
                    continue;
                };
                let Some((texture, _)) = self.textures.get_mut(id) else {
                    continue;
                };
                let (width, part) = (texture.width(), image.width());
                for (row, line) in image.pixels().chunks(part).enumerate() {
                    let start = (y + row) * width + x;
                    texture.pixels_mut()[start..start + part].copy_from_slice(line);
                }
            }
        }
    }

    pub fn free(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    pub fn paint(&self, canvas: &mut Bitmap, primitives: &[ClippedPrimitive], scale: f32) {
        let (width, height) = (canvas.width() as i32, canvas.height() as i32);
        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in primitives
        {
            let Primitive::Mesh(mesh) = primitive else {
                continue;
            };
            let Some((texture, filter)) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let edge = |v: f32, max: i32| ((v * scale).round() as i32).clamp(0, max);
            let clip = Clip {
                left: edge(clip_rect.left(), width),
                top: edge(clip_rect.top(), height),
                right: edge(clip_rect.right(), width),
                bottom: edge(clip_rect.bottom(), height),
            };
            for corners in mesh.indices.as_chunks::<3>().0 {
                let v = [0, 1, 2].map(|i| mesh.vertices[corners[i] as usize]);
                triangle(canvas, v, scale, &clip, texture, *filter);
            }
        }
    }
}

struct Clip {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

fn triangle(
    canvas: &mut Bitmap,
    mut v: [Vertex; 3],
    scale: f32,
    clip: &Clip,
    texture: &ColorImage,
    filter: TextureFilter,
) {
    let mut p = v.map(|v| (v.pos.x * scale, v.pos.y * scale));
    let cross = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
    };
    let mut area = cross(p[0], p[1], p[2]);
    if area == 0.0 || !area.is_finite() {
        return;
    }
    if area < 0.0 {
        v.swap(1, 2);
        p.swap(1, 2);
        area = -area;
    }
    let low = |f: fn(&(f32, f32)) -> f32| p.iter().map(f).fold(f32::MAX, f32::min);
    let high = |f: fn(&(f32, f32)) -> f32| p.iter().map(f).fold(f32::MIN, f32::max);
    let (left, right) = (low(|p| p.0).floor() as i32, high(|p| p.0).ceil() as i32);
    let (top, bottom) = (low(|p| p.1).floor() as i32, high(|p| p.1).ceil() as i32);
    // An edge shared by two triangles belongs to one of them, so clear colours do not add up.
    let owns = |a: (f32, f32), b: (f32, f32)| (a.1 == b.1 && b.0 > a.0) || b.1 < a.1;
    let edges = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
    let owned = edges.map(|(a, b)| owns(a, b));
    let stride = canvas.width() as usize * 4;
    let colors = v.map(|v| v.color.to_array().map(f32::from));
    let flat = v[0].color == v[1].color && v[1].color == v[2].color;
    let one_texel = v[0].uv == v[1].uv && v[1].uv == v[2].uv;
    let fixed = one_texel.then(|| sample(texture, v[0].uv.x, v[0].uv.y, filter));

    for y in top.max(clip.top)..bottom.min(clip.bottom) {
        for x in left.max(clip.left)..right.min(clip.right) {
            let at = (x as f32 + 0.5, y as f32 + 0.5);
            let w = edges.map(|(a, b)| cross(a, b, at));
            if (0..3).any(|i| w[i] < 0.0 || (w[i] == 0.0 && !owned[i])) {
                continue;
            }
            let w = w.map(|w| w / area);
            let mix = |f: &dyn Fn(usize) -> f32| w[0] * f(0) + w[1] * f(1) + w[2] * f(2);
            let texel = fixed.unwrap_or_else(|| {
                sample(texture, mix(&|i| v[i].uv.x), mix(&|i| v[i].uv.y), filter)
            });
            let color: [f32; 4] = std::array::from_fn(|c| {
                let vertex = if flat {
                    colors[0][c]
                } else {
                    mix(&|i| colors[i][c])
                };
                vertex * texel[c] / 255.0
            });
            let i = y as usize * stride + x as usize * 4;
            let rest = 1.0 - color[3] / 255.0;
            for (target, source) in canvas.pixels_mut()[i..i + 4].iter_mut().zip(color) {
                *target = (source + f32::from(*target) * rest)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn sample(texture: &ColorImage, u: f32, v: f32, filter: TextureFilter) -> [f32; 4] {
    let (w, h) = (texture.width() as i32, texture.height() as i32);
    let texel = |x: i32, y: i32| {
        let i = y.clamp(0, h - 1) as usize * w as usize + x.clamp(0, w - 1) as usize;
        texture.pixels()[i].to_array().map(f32::from)
    };
    let (x, y) = (u * w as f32, v * h as f32);
    if filter == TextureFilter::Nearest {
        return texel(x.floor() as i32, y.floor() as i32);
    }
    let (x, y) = (x - 0.5, y - 0.5);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (x, y) = (x.floor() as i32, y.floor() as i32);
    if fx < 1e-3 && fy < 1e-3 {
        return texel(x, y);
    }
    let [a, b, c, d] = [
        texel(x, y),
        texel(x + 1, y),
        texel(x, y + 1),
        texel(x + 1, y + 1),
    ];
    std::array::from_fn(|i| {
        let upper = a[i] + (b[i] - a[i]) * fx;
        let lower = c[i] + (d[i] - c[i]) * fx;
        upper + (lower - upper) * fy
    })
}
