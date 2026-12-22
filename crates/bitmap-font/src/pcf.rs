//! The Portable Compiled Format, the binary form X11 installs bitmap fonts in
//! (`/usr/share/fonts/X11/misc/*.pcf.gz`).
//!
//! A table of contents points at typed tables. Each table opens with its own
//! format word, little-endian, whose bits say how the rest of it is stored:
//! the byte order of its numbers, the bit order and row padding of its
//! bitmaps, and whether its metrics are packed into bytes.

use crate::{error, BitmapFont, Description, Error, Glyph, Properties};

const PROPERTIES: u32 = 1 << 0;
const ACCELERATORS: u32 = 1 << 1;
const METRICS: u32 = 1 << 2;
const BITMAPS: u32 = 1 << 3;
const ENCODINGS: u32 = 1 << 5;
const BDF_ACCELERATORS: u32 = 1 << 8;

const MSBYTE_FIRST: u32 = 1 << 2;
const MSBIT_FIRST: u32 = 1 << 3;
const COMPRESSED_METRICS: u32 = 0x100;

pub fn is_pcf(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x01fcp")
}

/// One table: its bytes from the format word on, and the format.
struct Table<'a> {
    data: &'a [u8],
    format: u32,
}

impl Table<'_> {
    fn big_endian(&self) -> bool {
        self.format & MSBYTE_FIRST != 0
    }

    fn bytes(&self, at: usize, n: usize) -> Result<&[u8], Error> {
        self.data
            .get(at..at + n)
            .ok_or_else(|| Error("a PCF table ends early".into()))
    }

    fn u8(&self, at: usize) -> Result<u8, Error> {
        Ok(self.bytes(at, 1)?[0])
    }

    fn i16(&self, at: usize) -> Result<i16, Error> {
        let b: [u8; 2] = self.bytes(at, 2)?.try_into().unwrap();
        Ok(if self.big_endian() { i16::from_be_bytes(b) } else { i16::from_le_bytes(b) })
    }

    fn i32(&self, at: usize) -> Result<i32, Error> {
        let b: [u8; 4] = self.bytes(at, 4)?.try_into().unwrap();
        Ok(if self.big_endian() { i32::from_be_bytes(b) } else { i32::from_le_bytes(b) })
    }

    fn count(&self, at: usize) -> Result<usize, Error> {
        usize::try_from(self.i32(at)?).map_err(|_| Error("a negative PCF count".into()))
    }
}

fn le32(bytes: &[u8], at: usize) -> Result<u32, Error> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| Error("the PCF table of contents ends early".into()))
}

fn table(bytes: &[u8], kind: u32) -> Result<Option<Table<'_>>, Error> {
    let count = le32(bytes, 4)? as usize;
    for i in 0..count {
        let entry = 8 + i * 16;
        if le32(bytes, entry)? != kind {
            continue;
        }
        let size = le32(bytes, entry + 8)? as usize;
        let offset = le32(bytes, entry + 12)? as usize;
        // bdftopcf states the last table's size padded past the file's end,
        // so the end is the earlier of the two.
        let end = offset.saturating_add(size).min(bytes.len());
        let data = bytes
            .get(offset..end)
            .ok_or_else(|| Error("a PCF table lies past the end".into()))?;
        let format = le32(data, 0)?;
        return Ok(Some(Table { data, format }));
    }
    Ok(None)
}

fn required<'a>(bytes: &'a [u8], kind: u32, name: &str) -> Result<Table<'a>, Error> {
    table(bytes, kind)?.ok_or_else(|| Error(format!("no {name} table")))
}

fn properties(bytes: &[u8]) -> Result<Properties, Error> {
    let t = required(bytes, PROPERTIES, "properties")?;
    let n = t.count(4)?;
    // Nine bytes a property, padded to four, then the strings' size.
    let strings_at = 8 + n * 9 + (4 - (n & 3)) % 4 + 4;
    let string = |offset: i32| -> Result<String, Error> {
        let start = strings_at + usize::try_from(offset).map_err(|_| Error("a negative string".into()))?;
        let tail = t.data.get(start..).ok_or_else(|| Error("a property string lies past the end".into()))?;
        let end = tail.iter().position(|b| *b == 0).unwrap_or(tail.len());
        Ok(String::from_utf8_lossy(&tail[..end]).into_owned())
    };
    let mut props = Properties::default();
    for i in 0..n {
        let at = 8 + i * 9;
        let name = string(t.i32(at)?)?;
        let is_string = t.u8(at + 4)? != 0;
        let value = t.i32(at + 5)?;
        if is_string {
            props.set(&name, Some(string(value)?), None);
        } else {
            props.set(&name, Some(value.to_string()), Some(value as i64));
        }
    }
    Ok(props)
}

/// The pixel size, and the rows above and below the baseline, from the
/// accelerators where the properties do not state them.
fn line(bytes: &[u8], props: &Properties) -> Result<(u32, i32, i32), Error> {
    let (ascent, descent) = match (props.ascent, props.descent) {
        (Some(a), Some(d)) => (a, d),
        _ => {
            let t = match table(bytes, BDF_ACCELERATORS)? {
                Some(t) => t,
                None => required(bytes, ACCELERATORS, "accelerators")?,
            };
            (t.i32(12)? as i64, t.i32(16)? as i64)
        }
    };
    let size = props.pixel_size.unwrap_or(ascent + descent);
    if !(1..=255).contains(&size) || !(0..=127).contains(&ascent) || !(0..=127).contains(&descent) {
        return error(format!("a {size} px face with a {ascent}/{descent} line"));
    }
    Ok((size as u32, ascent as i32, descent as i32))
}

pub fn describe(bytes: &[u8]) -> Result<Description, Error> {
    let props = properties(bytes)?;
    let line = line(bytes, &props)?;
    // The accelerators' maximum bounds, whose third number is the widest
    // advance.
    let accelerators = match table(bytes, BDF_ACCELERATORS)? {
        Some(t) => Some(t),
        None => table(bytes, ACCELERATORS)?,
    };
    let widest = accelerators.map_or(Ok(0), |t| t.i16(40).map(i64::from))?;
    props.describe(line, widest)
}

/// Per glyph: left and right bearing, advance, ascent and descent.
fn metrics(bytes: &[u8]) -> Result<Vec<[i32; 5]>, Error> {
    let t = required(bytes, METRICS, "metrics")?;
    if t.format & COMPRESSED_METRICS != 0 {
        let n = t.i16(4)? as u16 as usize;
        (0..n)
            .map(|i| {
                let b: [u8; 5] = t.bytes(6 + i * 5, 5)?.try_into().unwrap();
                Ok(b.map(|v| v as i32 - 0x80))
            })
            .collect()
    } else {
        let n = t.count(4)?;
        (0..n)
            .map(|i| {
                let at = 8 + i * 12;
                Ok([t.i16(at)?, t.i16(at + 2)?, t.i16(at + 4)?, t.i16(at + 6)?, t.i16(at + 8)?].map(|v| v as i32))
            })
            .collect()
    }
}

/// Code point to glyph index, for code points up to `limit`.
fn encodings(bytes: &[u8], limit: u32) -> Result<Vec<(u32, usize)>, Error> {
    let t = required(bytes, ENCODINGS, "encodings")?;
    let (first_col, last_col): (i32, i32) = (t.i16(4)?.into(), t.i16(6)?.into());
    let (first_row, last_row): (i32, i32) = (t.i16(8)?.into(), t.i16(10)?.into());
    let cols = (last_col - first_col + 1).max(0);
    let rows = (last_row - first_row + 1).max(0);
    let mut out = Vec::new();
    for i in 0..cols * rows {
        let index = t.i16(14 + i as usize * 2)? as u16;
        if index == 0xFFFF {
            continue;
        }
        let codepoint = ((first_row + i / cols) << 8 | (first_col + i % cols)) as u32;
        if codepoint <= limit {
            out.push((codepoint, index as usize));
        }
    }
    Ok(out)
}

pub fn read(bytes: &[u8]) -> Result<BitmapFont, Error> {
    let props = properties(bytes)?;
    let limit = props.unicode_limit()?;
    let (pixel_size, ascent, descent) = line(bytes, &props)?;
    let style = props.style()?;
    let metrics = metrics(bytes)?;

    let t = required(bytes, BITMAPS, "bitmaps")?;
    let count = t.count(4)?;
    let pad = 1usize << (t.format & 3);
    let unit = 1usize << ((t.format >> 4) & 3);
    let data_at = 8 + count * 4 + 16;
    let msbit = t.format & MSBIT_FIRST != 0;
    let msbyte = t.format & MSBYTE_FIRST != 0;

    let mut glyphs = Vec::new();
    for (codepoint, index) in encodings(bytes, limit)? {
        let (Some(&[left, right, advance, up, down]), true) = (metrics.get(index), index < count) else {
            continue;
        };
        let (width, height) = ((right - left).max(0) as usize, (up + down).max(0) as usize);
        if width > 255 || height > 255 || !(0..=255).contains(&advance) {
            return error(format!("a {width}x{height} glyph advancing {advance}"));
        }
        let stride = width.div_ceil(8 * pad) * pad;
        let offset = usize::try_from(t.i32(8 + index * 4)?).map_err(|_| Error("a negative bitmap offset".into()))?;
        let mut source = t.bytes(data_at + offset, stride * height)?.to_vec();
        // FreeType's rule: bits reversed where stored least-significant
        // first, and each scan unit's bytes swapped where the byte order
        // differs from the bit order.
        if !msbit {
            source.iter_mut().for_each(|b| *b = b.reverse_bits());
        }
        if msbyte != msbit && unit > 1 {
            source.chunks_exact_mut(unit).for_each(|c: &mut [u8]| c.reverse());
        }
        let out_stride = width.div_ceil(8);
        let rows = if stride == 0 {
            Vec::new()
        } else {
            source.chunks(stride).flat_map(|row| row[..out_stride].iter().copied()).collect()
        };
        glyphs.push(Glyph {
            codepoint,
            advance: advance as u32,
            width: width as u32,
            height: height as u32,
            x_offset: left,
            y_offset: -down,
            rows,
        });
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
