//! Embedded text renderer for the editor UI on the Spectrum 2 font stack.
//!
//! The S2 stack is "Adobe Clean" (licensed, used where the machine has it and
//! never redistributed) then Source Sans 3 then Inter. The desktop app embeds
//! Source Sans 3 Regular and SemiBold (SIL OFL 1.1, see
//! `assets/SourceSans3-OFL.txt`) and rasterises them at runtime with `fontdue`
//! into an R8 glyph atlas; Inter (also OFL, `assets/Inter-LICENSE.txt`) stays
//! in the repository as the fallback face. So Source Sans 3 draws the desktop
//! UI. The type scale follows S2 desktop tokens: detail-size-s 12, body-size-s
//! 14, heading-size-xs 18 and heading-size-s 20, with the S2 body line height
//! factor 1.5. No system font is required.

use fontdue::{Font, FontSettings};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Regular weight (400).
#[allow(dead_code)]
pub const REGULAR: u8 = 0;
/// Semibold weight (600).
#[allow(dead_code)]
pub const SEMIBOLD: u8 = 1;

/// Supported type sizes in px (S2 detail-size-s, body-size-s, heading-size-xs,
/// heading-size-s on the desktop scale).
pub const SIZES: [u32; 4] = [12, 14, 18, 20];

const REGULAR_TTF: &[u8] = include_bytes!("../assets/SourceSans3-Regular.ttf");
const SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/SourceSans3-Semibold.ttf");

/// One rasterised glyph, positioned relative to the line box.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    /// Left offset from the pen position in px.
    pub x: f32,
    /// Top offset from the line top in px.
    pub y: f32,
    /// Bitmap width in px.
    pub w: f32,
    /// Bitmap height in px.
    pub h: f32,
    /// Advance width in px.
    pub advance: f32,
    /// Atlas UV rectangle `[u0, v0, u1, v1]`.
    pub uv: [f32; 4],
}

/// Rasterised glyph atlas for both weights and every supported size.
pub struct TextAtlas {
    /// Atlas width in pixels.
    pub width: u32,
    /// Atlas height in pixels.
    pub height: u32,
    /// Row-major 8-bit coverage.
    pub pixels: Vec<u8>,
    glyphs: HashMap<(u8, u32, u32), Glyph>,
    metrics: HashMap<(u8, u32), (f32, f32)>,
}

/// Shared text atlas, built once on first use.
pub fn atlas() -> &'static TextAtlas {
    static A: OnceLock<TextAtlas> = OnceLock::new();
    A.get_or_init(build_atlas)
}

/// Snap a requested size to the nearest supported S2 size.
pub fn size_key(size: f32) -> u32 {
    let mut best = SIZES[0];
    let mut best_d = f32::MAX;
    for &s in &SIZES {
        let d = (s as f32 - size).abs();
        if d < best_d {
            best_d = d;
            best = s;
        }
    }
    best
}

fn build_atlas() -> TextAtlas {
    let regular = Font::from_bytes(REGULAR_TTF, FontSettings::default())
        .expect("embedded Source Sans 3 Regular parses");
    let semibold = Font::from_bytes(SEMIBOLD_TTF, FontSettings::default())
        .expect("embedded Source Sans 3 Semibold parses");
    let fonts = [regular, semibold];

    struct Pending {
        key: (u8, u32, u32),
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        off_x: f32,
        off_y: f32,
        advance: f32,
    }
    let width: u32 = 512;
    let mut pending: Vec<Pending> = Vec::new();
    let mut bitmaps: Vec<Vec<u8>> = Vec::new();
    let mut metrics: HashMap<(u8, u32), (f32, f32)> = HashMap::new();
    let mut cursor_x = 1u32;
    let mut cursor_y = 1u32;
    let mut row_h = 0u32;

    for (wi, font) in fonts.iter().enumerate() {
        for &size in &SIZES {
            let line = font.horizontal_line_metrics(size as f32);
            let ascent = line.map(|m| m.ascent).unwrap_or(size as f32 * 0.8);
            let line_height = line
                .map(|m| m.ascent - m.descent + m.line_gap)
                .unwrap_or(size as f32 * 1.35);
            metrics.insert((wi as u8, size), (ascent, line_height));
            for code in 32u32..=126 {
                let ch = char::from_u32(code).unwrap_or('?');
                let (m, bitmap) = font.rasterize(ch, size as f32);
                let w = m.width as u32;
                let h = m.height as u32;
                if w == 0 || h == 0 {
                    pending.push(Pending {
                        key: (wi as u8, size, code),
                        x: 0,
                        y: 0,
                        w: 0,
                        h: 0,
                        off_x: 0.0,
                        off_y: 0.0,
                        advance: m.advance_width,
                    });
                    bitmaps.push(Vec::new());
                    continue;
                }
                if cursor_x + w + 1 > width {
                    cursor_x = 1;
                    cursor_y += row_h + 1;
                    row_h = 0;
                }
                let top = ascent - (m.ymin as f32 + m.height as f32);
                pending.push(Pending {
                    key: (wi as u8, size, code),
                    x: cursor_x,
                    y: cursor_y,
                    w,
                    h,
                    off_x: m.xmin as f32,
                    off_y: top,
                    advance: m.advance_width,
                });
                bitmaps.push(bitmap);
                cursor_x += w + 1;
                row_h = row_h.max(h);
            }
        }
    }
    let height = cursor_y + row_h + 1;
    let mut pixels = vec![0u8; (width * height) as usize];
    let mut glyphs = HashMap::new();
    for (p, bitmap) in pending.into_iter().zip(bitmaps) {
        if p.w > 0 && p.h > 0 {
            for gy in 0..p.h {
                for gx in 0..p.w {
                    let src = (gy * p.w + gx) as usize;
                    let dst = ((p.y + gy) * width + p.x + gx) as usize;
                    pixels[dst] = bitmap[src];
                }
            }
        }
        let uv = if p.w > 0 && p.h > 0 {
            [
                p.x as f32 / width as f32,
                p.y as f32 / height as f32,
                (p.x + p.w) as f32 / width as f32,
                (p.y + p.h) as f32 / height as f32,
            ]
        } else {
            [0.0; 4]
        };
        glyphs.insert(
            p.key,
            Glyph {
                x: p.off_x,
                y: p.off_y,
                w: p.w as f32,
                h: p.h as f32,
                advance: p.advance,
                uv,
            },
        );
    }
    TextAtlas {
        width,
        height,
        pixels,
        glyphs,
        metrics,
    }
}

impl TextAtlas {
    /// Look up a glyph for `weight`, `size` (px) and `ch`.
    pub fn glyph(&self, weight: u8, size: u32, ch: char) -> Option<Glyph> {
        let code = ch as u32;
        let code = if (32..=126).contains(&code) {
            code
        } else {
            '?' as u32
        };
        self.glyphs.get(&(weight, size, code)).copied()
    }

    /// Ascent and line height for a weight and size.
    pub fn line_metrics(&self, weight: u8, size: u32) -> (f32, f32) {
        self.metrics
            .get(&(weight, size))
            .copied()
            .unwrap_or((size as f32 * 0.8, size as f32 * 1.35))
    }

    /// True when the atlas contains printable ASCII glyphs.
    #[cfg(test)]
    pub fn covers_printable_ascii(&self) -> bool {
        (32u32..=126).all(|code| {
            char::from_u32(code)
                .map(|ch| {
                    self.glyphs.contains_key(&(REGULAR, 14, code))
                        && self.glyph(REGULAR, 14, ch).is_some()
                })
                .unwrap_or(false)
        })
    }
}

/// Width in pixels of `text` at `px` and `weight`.
pub fn text_width_px(text: &str, px: f32, weight: u8) -> f32 {
    let atlas = atlas();
    let size = size_key(px);
    let mut w = 0.0f32;
    for ch in text.chars() {
        if let Some(g) = atlas.glyph(weight, size, ch) {
            w += g.advance;
        } else {
            w += px * 0.3;
        }
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_font_atlas_covers_printable_ascii() {
        let atlas = atlas();
        assert!(atlas.width > 0 && atlas.height > 0);
        assert_eq!(atlas.pixels.len(), (atlas.width * atlas.height) as usize);
        assert!(atlas.covers_printable_ascii(), "ASCII glyphs missing");
        for c in ' '..='~' {
            let g = atlas.glyph(REGULAR, 14, c).unwrap();
            assert!(g.advance > 0.0, "glyph {c} has no advance");
            assert!(g.uv[0] >= 0.0 && g.uv[2] <= 1.0 && g.uv[3] <= 1.0);
        }
        assert!(text_width_px("Terrane", 16.0, SEMIBOLD) > 20.0);
        assert!(text_width_px("Terrane", 14.0, SEMIBOLD) > text_width_px("iiii", 14.0, SEMIBOLD));
    }
}
