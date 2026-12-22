//! The Glyph Bitmap Distribution Format, the text form X11 bitmap fonts are
//! drawn and published in.

use crate::{error, BitmapFont, Description, Error, Glyph, Properties};

pub fn is_bdf(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().starts_with(b"STARTFONT")
}

/// The header: everything up to the first glyph.
struct Header {
    properties: Properties,
    /// `FONTBOUNDINGBOX`'s width, height and bottom: the widest glyph, and
    /// the line of a face without `FONT_ASCENT`/`FONT_DESCENT`.
    bounds: Option<(i64, i64, i64)>,
}

impl Header {
    /// The pixel size, and the rows above and below the baseline.
    fn line(&self) -> Result<(u32, i32, i32), Error> {
        let p = &self.properties;
        let (ascent, descent) = match (p.ascent, p.descent, self.bounds) {
            (Some(a), Some(d), _) => (a, d),
            (_, _, Some((_, height, bottom))) => (height + bottom, -bottom),
            _ => return error("no FONT_ASCENT, FONT_DESCENT or FONTBOUNDINGBOX"),
        };
        let size = p.pixel_size.unwrap_or(ascent + descent);
        if !(1..=255).contains(&size) || !(0..=127).contains(&ascent) || !(0..=127).contains(&descent) {
            return error(format!("a {size} px face with a {ascent}/{descent} line"));
        }
        Ok((size as u32, ascent as i32, descent as i32))
    }
}

fn words(line: &str) -> (&str, &str) {
    let line = line.trim();
    line.split_once(char::is_whitespace)
        .map_or((line, ""), |(k, v)| (k, v.trim()))
}

fn numbers(text: &str) -> Vec<i64> {
    text.split_whitespace().filter_map(|n| n.parse().ok()).collect()
}

/// A property's value: a quoted string with `""` for a quote, or a number.
fn value(text: &str) -> (Option<String>, Option<i64>) {
    if let Some(inner) = text.strip_prefix('"') {
        let inner = inner.strip_suffix('"').unwrap_or(inner);
        (Some(inner.replace("\"\"", "\"")), None)
    } else {
        (Some(text.to_string()), text.parse().ok())
    }
}

fn header<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Result<Header, Error> {
    let mut header = Header {
        properties: Properties::default(),
        bounds: None,
    };
    let mut in_properties = false;
    for line in lines.by_ref() {
        let (key, rest) = words(line);
        if in_properties {
            if key == "ENDPROPERTIES" {
                in_properties = false;
            } else {
                let (text, number) = value(rest);
                header.properties.set(key, text, number);
            }
            continue;
        }
        match key {
            "STARTPROPERTIES" => in_properties = true,
            "FONTBOUNDINGBOX" => {
                if let [w, h, _, y] = numbers(rest)[..] {
                    header.bounds = Some((w, h, y));
                }
            }
            "CHARS" => return Ok(header),
            _ => {}
        }
    }
    error("no CHARS")
}

pub fn describe(bytes: &[u8]) -> Result<Description, Error> {
    let text = String::from_utf8_lossy(bytes);
    let header = header(&mut text.lines())?;
    let widest = header.bounds.map_or(0, |(w, _, _)| w);
    header.properties.describe(header.line()?, widest)
}

pub fn read(bytes: &[u8]) -> Result<BitmapFont, Error> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.lines();
    let header = header(&mut lines)?;
    let limit = header.properties.unicode_limit()?;
    let (pixel_size, ascent, descent) = header.line()?;
    let style = header.properties.style()?;

    let mut glyphs: Vec<Glyph> = Vec::new();
    let mut codepoint: Option<i64> = None;
    let mut advance = 0;
    let mut bbx = [0i64; 4];
    while let Some(line) = lines.next() {
        let (key, rest) = words(line);
        match key {
            "STARTCHAR" => {
                codepoint = None;
                advance = 0;
                bbx = [0; 4];
            }
            // `ENCODING -1 n` is a glyph outside the encoding; it has no
            // code point to be found by.
            "ENCODING" => codepoint = numbers(rest).first().copied().filter(|c| *c >= 0),
            "DWIDTH" => advance = numbers(rest).first().copied().unwrap_or(0),
            "BBX" => {
                if let [w, h, x, y] = numbers(rest)[..] {
                    bbx = [w, h, x, y];
                }
            }
            "BITMAP" => {
                let [w, h, x, y] = bbx;
                if !(0..=255).contains(&w) || !(0..=255).contains(&h) || !(0..=255).contains(&advance) {
                    return error(format!("a {w}x{h} glyph advancing {advance}"));
                }
                let stride = (w as usize).div_ceil(8);
                let mut rows = Vec::with_capacity(stride * h as usize);
                for _ in 0..h {
                    let row = lines.next().ok_or_else(|| Error("a BITMAP ends early".into()))?;
                    let row = row.trim();
                    for i in 0..stride {
                        let byte = row
                            .get(i * 2..i * 2 + 2)
                            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                            .ok_or_else(|| Error(format!("bitmap row {row:?}")))?;
                        rows.push(byte);
                    }
                }
                if let Some(cp) = codepoint.filter(|c| *c <= limit as i64) {
                    glyphs.push(Glyph {
                        codepoint: cp as u32,
                        advance: advance as u32,
                        width: w as u32,
                        height: h as u32,
                        x_offset: x as i32,
                        y_offset: y as i32,
                        rows,
                    });
                }
            }
            "ENDFONT" => break,
            _ => {}
        }
    }
    glyphs.sort_by_key(|g| g.codepoint);
    glyphs.dedup_by_key(|g| g.codepoint);
    Ok(BitmapFont {
        style,
        pixel_size,
        ascent,
        descent,
        glyphs,
    })
}
