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

/// Sentinel atlas key for the visible missing-glyph placeholder (a hollow
/// box). It is not a valid scalar value, so it cannot collide with a real
/// character key.
const FALLBACK_KEY: u32 = 0x11_0000;

/// Non-ASCII characters the desktop UI prints: punctuation, arrows, the
/// multiplication sign, units and marks. Characters the embedded face does
/// not contain are skipped when the atlas is built; a string that needs one
/// fails the UI string-literal test instead of rendering a silent "?".
pub const EXTRA_CHARS: &[char] = &[
    '\u{00B7}', // middle dot
    '\u{00D7}', // multiplication sign
    '\u{2014}', // em dash
    '\u{2013}', // en dash
    '\u{2026}', // ellipsis
    '\u{2192}', // right arrow
    '\u{2190}', // left arrow
    '\u{2191}', // up arrow
    '\u{2193}', // down arrow
    '\u{2194}', // left-right arrow
    '\u{2022}', // bullet
    '\u{00B0}', // degree
    '\u{00B1}', // plus-minus
    '\u{2264}', // less-or-equal
    '\u{2265}', // greater-or-equal
    '\u{2248}', // almost equal
    '\u{2713}', // check mark
    '\u{2715}', // multiplication x
    '\u{2019}', // right single quote
    '\u{2018}', // left single quote
    '\u{201C}', // left double quote
    '\u{201D}', // right double quote
    '\u{2032}', // prime
    '\u{2033}', // double prime
    '\u{20AC}', // euro
    '\u{00A9}', // copyright
    '\u{00AE}', // registered
    '\u{203A}', // single right angle quote
    '\u{2039}', // single left angle quote
    '\u{25B8}', // small right triangle
    '\u{25BE}', // small down triangle
];

type RasterItem = (u32, u32, u32, f32, f32, f32, Vec<u8>);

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
            let mut codes: Vec<u32> = (32u32..=126).collect();
            for &ch in EXTRA_CHARS {
                if font.has_glyph(ch) {
                    codes.push(ch as u32);
                }
            }
            // Visible placeholder for characters the atlas truly lacks: a
            // hollow box on the baseline, distinct from '?'.
            let fw = ((size as f32 * 0.46).round() as u32).max(3);
            let fh = ((size as f32 * 0.62).round() as u32).max(4);
            let mut tofu = vec![0u8; (fw * fh) as usize];
            for ty in 0..fh {
                for tx in 0..fw {
                    let edge = tx == 0 || ty == 0 || tx + 1 == fw || ty + 1 == fh;
                    if edge {
                        tofu[(ty * fw + tx) as usize] = 235;
                    }
                }
            }
            let fallback = (
                fw,
                fh,
                1.0f32,
                ascent - fh as f32 - size as f32 * 0.08,
                fw as f32 + size as f32 * 0.24,
                tofu,
            );
            let mut items: Vec<RasterItem> = Vec::new();
            for code in codes {
                let ch = char::from_u32(code).unwrap_or('?');
                let (m, bitmap) = font.rasterize(ch, size as f32);
                let w = m.width as u32;
                let h = m.height as u32;
                if w == 0 || h == 0 {
                    items.push((code, 0, 0, 0.0, 0.0, m.advance_width, Vec::new()));
                    continue;
                }
                let top = ascent - (m.ymin as f32 + m.height as f32);
                items.push((code, w, h, m.xmin as f32, top, m.advance_width, bitmap));
            }
            items.push((
                FALLBACK_KEY,
                fallback.0,
                fallback.1,
                fallback.2,
                fallback.3,
                fallback.4,
                fallback.5,
            ));
            for (code, w, h, off_x, off_y, advance, bitmap) in items {
                if w == 0 || h == 0 {
                    pending.push(Pending {
                        key: (wi as u8, size, code),
                        x: 0,
                        y: 0,
                        w: 0,
                        h: 0,
                        off_x: 0.0,
                        off_y: 0.0,
                        advance,
                    });
                    bitmaps.push(Vec::new());
                    continue;
                }
                if cursor_x + w + 1 > width {
                    cursor_x = 1;
                    cursor_y += row_h + 1;
                    row_h = 0;
                }
                pending.push(Pending {
                    key: (wi as u8, size, code),
                    x: cursor_x,
                    y: cursor_y,
                    w,
                    h,
                    off_x,
                    off_y,
                    advance,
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
    /// True when `ch` has a real glyph in the atlas (ASCII or one of the
    /// extra UI glyphs present in the embedded face).
    #[cfg(test)]
    pub fn has_glyph(&self, weight: u8, size: u32, ch: char) -> bool {
        self.glyphs.contains_key(&(weight, size, ch as u32))
    }

    /// Look up a glyph for `weight`, `size` (px) and `ch`. Characters the
    /// atlas truly lacks return the visible hollow-box placeholder instead of
    /// being silently replaced by "?".
    pub fn glyph(&self, weight: u8, size: u32, ch: char) -> Option<Glyph> {
        let code = ch as u32;
        if self.glyphs.contains_key(&(weight, size, code)) {
            return self.glyphs.get(&(weight, size, code)).copied();
        }
        self.glyphs
            .get(&(weight, size, FALLBACK_KEY))
            .copied()
            .or_else(|| self.glyphs.get(&(weight, size, '?' as u32)).copied())
    }

    /// The visible missing-glyph placeholder glyph.
    #[cfg(test)]
    pub fn placeholder(&self, weight: u8, size: u32) -> Glyph {
        self.glyphs
            .get(&(weight, size, FALLBACK_KEY))
            .copied()
            .expect("placeholder glyph is always built")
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
                .map(|ch| self.has_glyph(REGULAR, 14, ch) && self.has_glyph(SEMIBOLD, 14, ch))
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

    #[test]
    fn ui_glyphs_cover_punctuation_arrows_and_multiplication() {
        let atlas = atlas();
        for c in ['\u{00B7}', '\u{00D7}', '\u{2014}', '\u{2192}', '\u{2026}'] {
            assert!(
                atlas.has_glyph(REGULAR, 14, c) && atlas.has_glyph(SEMIBOLD, 14, c),
                "UI glyph {c:?} (U+{:04X}) is missing from the atlas",
                c as u32
            );
            let g = atlas.glyph(REGULAR, 14, c).unwrap();
            assert_ne!(g.uv, atlas.placeholder(REGULAR, 14).uv);
            assert!(g.advance > 0.0);
        }
    }

    #[test]
    fn missing_glyph_falls_back_to_a_visible_placeholder_box() {
        let atlas = atlas();
        // A CJK ideograph is not in Source Sans 3: truly missing.
        let missing = '\u{4E00}';
        assert!(!atlas.has_glyph(REGULAR, 14, missing));
        let ph = atlas.placeholder(REGULAR, 14);
        assert!(ph.w > 0.0 && ph.h > 0.0, "placeholder must be visible");
        let got = atlas.glyph(REGULAR, 14, missing).unwrap();
        assert_eq!(got.uv, ph.uv, "missing glyph must use the placeholder");
        let q = atlas.glyph(REGULAR, 14, '?').unwrap();
        assert_ne!(got.uv, q.uv, "placeholder must be distinct from '?'");
        // The placeholder bitmap has a hollow box border (some opaque pixels).
        let (x, y, w, h) = (
            (ph.uv[0] * atlas.width as f32).round() as u32,
            (ph.uv[1] * atlas.height as f32).round() as u32,
            ph.w as u32,
            ph.h as u32,
        );
        let alpha_at = |px: u32, py: u32| atlas.pixels[((y + py) * atlas.width + x + px) as usize];
        assert!(alpha_at(0, 0) > 0, "placeholder border must be drawn");
        assert_eq!(alpha_at(w / 2, h / 2), 0, "placeholder must be hollow");
    }

    /// Extract the string literals from Rust source: skips comments, char
    /// literals and lifetimes, handles normal escapes and raw strings.
    fn string_literals(src: &str) -> Vec<String> {
        let b = src.as_bytes();
        let mut out = Vec::new();
        let mut i = 0usize;
        let n = b.len();
        while i < n {
            let c = b[i];
            if c == b'/' && i + 1 < n && b[i + 1] == b'/' {
                while i < n && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if c == b'/' && i + 1 < n && b[i + 1] == b'*' {
                i += 2;
                let mut depth = 1;
                while i + 1 < n && depth > 0 {
                    if b[i] == b'/' && b[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if b[i] == b'*' && b[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                continue;
            }
            // Raw string: optional b/c prefix then r then hashes then quote.
            let raw_start = if c == b'r' {
                Some(i)
            } else if (c == b'b' || c == b'c') && i + 1 < n && b[i + 1] == b'r' {
                Some(i + 1)
            } else {
                None
            };
            if let Some(r) = raw_start {
                let mut j = r + 1;
                let mut hashes = 0;
                while j < n && b[j] == b'#' {
                    hashes += 1;
                    j += 1;
                }
                if j < n && b[j] == b'"' {
                    j += 1;
                    let start = j;
                    let mut end = None;
                    while j < n {
                        if b[j] == b'"' {
                            let mut k = j + 1;
                            let mut seen = 0;
                            while k < n && b[k] == b'#' && seen < hashes {
                                seen += 1;
                                k += 1;
                            }
                            if seen == hashes {
                                end = Some(j);
                                j = k;
                                break;
                            }
                        }
                        j += 1;
                    }
                    if let Some(e) = end {
                        let text = String::from_utf8_lossy(&b[start..e]).into_owned();
                        if raw_start == Some(i) {
                            out.push(text);
                        }
                        i = j;
                        continue;
                    }
                }
            }
            // Byte/C string literal: skip (bytes only).
            if (c == b'b' || c == b'c') && i + 1 < n && b[i + 1] == b'"' {
                let mut j = i + 2;
                while j < n {
                    if b[j] == b'\\' {
                        j += 2;
                        continue;
                    }
                    if b[j] == b'"' {
                        j += 1;
                        break;
                    }
                    j += 1;
                }
                i = j;
                continue;
            }
            if c == b'"' {
                let mut j = i + 1;
                let mut text = String::new();
                while j < n {
                    let ch_b = b[j];
                    if ch_b == b'\\' {
                        j += 1;
                        if j >= n {
                            break;
                        }
                        match b[j] {
                            b'n' => text.push('\n'),
                            b'r' => text.push('\r'),
                            b't' => text.push('\t'),
                            b'0' => text.push('\0'),
                            b'\\' => text.push('\\'),
                            b'"' => text.push('"'),
                            b'\'' => text.push('\''),
                            b'x' => {
                                j += 2;
                            }
                            b'u' => {
                                j += 2;
                                let start = j;
                                while j < n && b[j] != b'}' {
                                    j += 1;
                                }
                                if let Ok(hex) =
                                    u32::from_str_radix(&String::from_utf8_lossy(&b[start..j]), 16)
                                {
                                    if let Some(ch) = char::from_u32(hex) {
                                        text.push(ch);
                                    }
                                }
                            }
                            b'\n' => {
                                while j < n
                                    && (b[j] == b' '
                                        || b[j] == b'\t'
                                        || b[j] == b'\n'
                                        || b[j] == b'\r')
                                {
                                    j += 1;
                                }
                                continue;
                            }
                            other => text.push(other as char),
                        }
                        j += 1;
                        continue;
                    }
                    if ch_b == b'"' || ch_b == b'\n' {
                        break;
                    }
                    // Copy one UTF-8 character.
                    let rest = &src[j..];
                    let ch = rest.chars().next().unwrap();
                    text.push(ch);
                    j += ch.len_utf8();
                }
                out.push(text);
                i = j + 1;
                continue;
            }
            // Char literal or lifetime: skip a quoted char so its quote does
            // not open a string.
            if c == b'\'' {
                if i + 1 < n && b[i + 1] == b'\\' {
                    let mut j = i + 2;
                    while j < n && b[j] != b'\'' && b[j] != b'\n' {
                        j += 1;
                    }
                    i = j + 1;
                    continue;
                }
                let rest = &src[i + 1..];
                if let Some(ch) = rest.chars().next() {
                    let after = i + 1 + ch.len_utf8();
                    if after < n && b[after] == b'\'' {
                        i = after + 1;
                        continue;
                    }
                }
                i += 1;
                continue;
            }
            i += 1;
        }
        out
    }

    #[test]
    fn every_ui_string_literal_has_a_glyph() {
        let sources: [(&str, &str); 6] = [
            ("main.rs", include_str!("main.rs")),
            ("editor.rs", include_str!("editor.rs")),
            ("primitives.rs", include_str!("primitives.rs")),
            ("dialog.rs", include_str!("dialog.rs")),
            ("theme.rs", include_str!("theme.rs")),
            ("ui.rs", include_str!("ui.rs")),
        ];
        let atlas = atlas();
        let mut missing: Vec<String> = Vec::new();
        let mut checked = 0usize;
        for (file, src) in sources {
            for lit in string_literals(src) {
                checked += 1;
                for ch in lit.chars() {
                    if ch.is_whitespace() || ch.is_control() {
                        continue;
                    }
                    let ok = SIZES.iter().all(|&size| {
                        atlas.has_glyph(REGULAR, size, ch) && atlas.has_glyph(SEMIBOLD, size, ch)
                    });
                    if !ok {
                        let sample: String = lit.chars().take(60).collect();
                        let entry = format!("{file}: U+{:04X} {ch:?} in {sample:?}", ch as u32);
                        if !missing.contains(&entry) {
                            missing.push(entry);
                        }
                    }
                }
            }
        }
        assert!(
            checked > 500,
            "lexer found too few string literals ({checked})"
        );
        assert!(
            missing.is_empty(),
            "UI string literals use characters with no glyph ({}):\n{}",
            missing.len(),
            missing.join("\n")
        );
    }

    #[test]
    fn string_literal_lexer_handles_escapes_raw_strings_and_comments() {
        let src = r####"
            // "comment quote" isn't a literal
            /* block "with quotes" */
            let a = "plain \"q\" \u{00B7}";
            let b = r#"raw "inside" \n"#;
            let c = '"';
            let d = '\'';
            let life: &'static str = "x";
        "####;
        let lits = string_literals(src);
        assert!(lits.contains(&"plain \"q\" \u{00B7}".to_string()));
        assert!(lits.contains(&"raw \"inside\" \\n".to_string()));
        assert!(lits.contains(&"x".to_string()));
        assert!(!lits.iter().any(|l| l.contains("comment")));
        assert!(!lits.iter().any(|l| l.contains("block")));
    }
}
