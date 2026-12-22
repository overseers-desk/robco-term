//! Writing bitmap faces as one OpenType bitmap font (OTB).
//!
//! Each pixel size becomes one `EBLC`/`EBDT` strike. A glyph is stored as its
//! whole cell, advance wide and ascent plus descent tall, so every glyph of
//! one advance shares one set of metrics: an index subtable of format 2 over
//! images of format 5, the arrangement `term::fonts::metrics::strikes` reads
//! a strike's advance from and swash draws from. There are no outlines; the
//! `hmtx` advances are the smallest strike's, at 64 units to its pixel.

use crate::{error, BitmapFont, Error, Glyph};

/// 64, so the smallest strike's metrics come out in whole pixels under the
/// 26.6 arithmetic `term::fonts::metrics` scales by.
const UNITS_PER_PIXEL: i32 = 64;

/// One OTB holding `strikes`, one strike per pixel size. The faces must be
/// one family in one style.
pub fn to_otb(strikes: &[BitmapFont]) -> Result<Vec<u8>, Error> {
    let mut strikes: Vec<&BitmapFont> = strikes.iter().collect();
    strikes.sort_by_key(|s| s.pixel_size);
    let Some(design) = strikes.first().copied() else {
        return error("no faces to write");
    };
    if strikes.iter().any(|s| s.style != design.style) {
        return error("the faces are not one family in one style");
    }
    if strikes.windows(2).any(|w| w[0].pixel_size == w[1].pixel_size) {
        return error(format!("two faces at {} px", design.pixel_size));
    }

    // Glyph 0 is .notdef; every code point any strike draws follows, in
    // code point order, so a run of code points is a run of glyphs. U+FFFF
    // is no character, and the cmap's closing segment claims it.
    let mut codepoints: Vec<u32> = strikes
        .iter()
        .flat_map(|s| s.glyphs.iter().map(|g| g.codepoint))
        .filter(|c| *c != 0xFFFF)
        .collect();
    codepoints.sort_unstable();
    codepoints.dedup();
    if codepoints.len() >= 0xFFFF {
        return error("more glyphs than OpenType numbers");
    }
    let gid = |cp: u32| codepoints.binary_search(&cp).map(|i| i as u16 + 1).ok();

    let upm = design.pixel_size as i32 * UNITS_PER_PIXEL;
    let cell_advance = most_common_advance(design);
    let advances: Vec<u16> = std::iter::once(cell_advance as i32 * UNITS_PER_PIXEL)
        .chain(codepoints.iter().map(|cp| {
            let (strike, glyph) = strikes
                .iter()
                .find_map(|s| find(s, *cp).map(|g| (s, g)))
                .expect("every code point comes from a strike");
            glyph.advance as i32 * UNITS_PER_PIXEL * design.pixel_size as i32 / strike.pixel_size as i32
        }))
        .map(|a| a.clamp(0, u16::MAX as i32) as u16)
        .collect();
    let max_advance = advances.iter().copied().max().unwrap_or(0);
    let ascent = design.ascent * UNITS_PER_PIXEL;
    let descent = design.descent * UNITS_PER_PIXEL;

    let (eblc, ebdt) = bitmap_tables(&strikes, &codepoints, gid)?;
    let style = &design.style;
    let tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"EBDT", ebdt),
        (*b"EBLC", eblc),
        (*b"OS/2", os2(design, cell_advance, &codepoints, ascent, descent)),
        (*b"cmap", cmap(&codepoints)),
        (*b"head", head(upm, max_advance, ascent, descent, style.bold, style.italic, design.pixel_size)),
        (*b"hhea", hhea(ascent, descent, max_advance, advances.len())),
        (*b"hmtx", advances.iter().flat_map(|a| [a.to_be_bytes(), [0, 0]]).flatten().collect()),
        (*b"maxp", [0x0000_5000u32.to_be_bytes().as_slice(), &(advances.len() as u16).to_be_bytes()].concat()),
        (*b"name", name(style)),
        (*b"post", post(design, style.monospace)),
    ];
    Ok(assemble(tables))
}

fn find(strike: &BitmapFont, codepoint: u32) -> Option<&Glyph> {
    strike
        .glyphs
        .binary_search_by_key(&codepoint, |g| g.codepoint)
        .ok()
        .map(|i| &strike.glyphs[i])
}

fn most_common_advance(font: &BitmapFont) -> u32 {
    let mut counts = std::collections::BTreeMap::new();
    for g in &font.glyphs {
        *counts.entry(g.advance).or_insert(0usize) += 1;
    }
    counts.into_iter().max_by_key(|(a, n)| (*n, *a)).map_or(font.pixel_size / 2, |(a, _)| a)
}

/// The glyph drawn into its cell: `advance` wide, the strike's line tall,
/// one bit a pixel row after row with no padding between rows.
fn cell_image(strike: &BitmapFont, glyph: &Glyph) -> Vec<u8> {
    let (w, h) = (glyph.advance as i32, strike.ascent + strike.descent);
    let mut image = vec![0u8; ((w * h) as usize).div_ceil(8)];
    for y in 0..glyph.height as i32 {
        let row = strike.ascent - (glyph.y_offset + glyph.height as i32) + y;
        for x in 0..glyph.width as i32 {
            let col = glyph.x_offset + x;
            if row < 0 || row >= h || col < 0 || col >= w || !glyph.pixel(x as u32, y as u32) {
                continue;
            }
            let bit = (row * w + col) as usize;
            image[bit / 8] |= 0x80 >> (bit % 8);
        }
    }
    image
}

fn bitmap_tables(
    strikes: &[&BitmapFont],
    codepoints: &[u32],
    gid: impl Fn(u32) -> Option<u16>,
) -> Result<(Vec<u8>, Vec<u8>), Error> {
    let mut ebdt = 0x0002_0000u32.to_be_bytes().to_vec();
    let mut sizes = Vec::new();
    let mut indexes = Vec::new();
    let index_start = 8 + strikes.len() * 48;
    for strike in strikes {
        let height = strike.ascent + strike.descent;
        // Runs of consecutive glyphs sharing one advance: one subtable each.
        let mut runs: Vec<(u16, u16, u32)> = Vec::new();
        for &cp in codepoints {
            let (Some(glyph), Some(id)) = (find(strike, cp), gid(cp)) else {
                continue;
            };
            match runs.last_mut() {
                Some((_, last, advance)) if *last + 1 == id && *advance == glyph.advance => *last = id,
                _ => runs.push((id, id, glyph.advance)),
            }
        }
        let (Some(first), Some(last)) = (runs.first(), runs.last()) else {
            continue;
        };
        if height > 255 || runs.iter().any(|r| r.2 > 255) {
            return error(format!("a {} px cell larger than a strike holds", strike.pixel_size));
        }
        let array_offset = index_start + indexes.len();
        let mut array = Vec::new();
        let mut subtables = Vec::new();
        for &(first_id, last_id, advance) in &runs {
            let image_size = ((advance as i32 * height) as usize).div_ceil(8);
            array.extend(first_id.to_be_bytes());
            array.extend(last_id.to_be_bytes());
            array.extend(((runs.len() * 8 + subtables.len()) as u32).to_be_bytes());
            subtables.extend(2u16.to_be_bytes());
            subtables.extend(5u16.to_be_bytes());
            subtables.extend((ebdt.len() as u32).to_be_bytes());
            subtables.extend((image_size as u32).to_be_bytes());
            // bigGlyphMetrics: the cell, its top at the ascent.
            subtables.extend([
                height as u8,
                advance as u8,
                0,
                strike.ascent as i8 as u8,
                advance as u8,
                (-(advance as i32) / 2) as i8 as u8,
                0,
                height as u8,
            ]);
            for id in first_id..=last_id {
                let glyph = find(strike, codepoints[id as usize - 1]).expect("a run holds drawn glyphs");
                let mut image = cell_image(strike, glyph);
                image.resize(image_size, 0);
                ebdt.extend(image);
            }
        }
        let widest = runs.iter().map(|r| r.2).max().unwrap_or(0) as u8;
        let line = [
            strike.ascent as i8 as u8,
            (-strike.descent) as i8 as u8,
            widest,
            1, // caret slope: upright
            0,
            0,
            0,
            0,
            strike.ascent as i8 as u8,
            (-strike.descent) as i8 as u8,
            0,
            0,
        ];
        sizes.extend((array_offset as u32).to_be_bytes());
        sizes.extend(((array.len() + subtables.len()) as u32).to_be_bytes());
        sizes.extend((runs.len() as u32).to_be_bytes());
        sizes.extend(0u32.to_be_bytes());
        sizes.extend(line);
        sizes.extend(line);
        sizes.extend(first.0.to_be_bytes());
        sizes.extend(last.1.to_be_bytes());
        sizes.extend([strike.pixel_size as u8, strike.pixel_size as u8, 1, 1]);
        indexes.extend(array);
        indexes.extend(subtables);
    }
    let count = (sizes.len() / 48) as u32;
    if count == 0 {
        return error("no glyph to draw");
    }
    let mut eblc = 0x0002_0000u32.to_be_bytes().to_vec();
    eblc.extend(count.to_be_bytes());
    eblc.extend(sizes);
    // The arrays were placed for every strike; a strike skipped for drawing
    // nothing moves the rest, so the offsets hold only when none was.
    if eblc.len() != index_start {
        return error("a face draws none of its glyphs");
    }
    eblc.extend(indexes);
    Ok((eblc, ebdt))
}

fn cmap(codepoints: &[u32]) -> Vec<u8> {
    // Runs of consecutive code points, which are consecutive glyphs.
    let mut runs: Vec<(u32, u32, u16)> = Vec::new();
    for (i, &cp) in codepoints.iter().enumerate() {
        let id = i as u16 + 1;
        match runs.last_mut() {
            Some((_, end, _)) if *end + 1 == cp => *end = cp,
            _ => runs.push((cp, cp, id)),
        }
    }

    // Format 4, the Basic Multilingual Plane, closed by the 0xFFFF segment.
    let mut segments: Vec<(u16, u16, u16)> = runs
        .iter()
        .filter(|r| r.0 <= 0xFFFE)
        .map(|&(start, end, id)| (start as u16, end.min(0xFFFE) as u16, id.wrapping_sub(start as u16)))
        .collect();
    segments.push((0xFFFF, 0xFFFF, 1));
    let n = segments.len() as u16;
    let range = 2 * (1u16 << (15 - n.leading_zeros()));
    let mut f4 = Vec::new();
    for v in [4, 16 + 8 * n, 0, 2 * n, range, 15 - n.leading_zeros() as u16, 2 * n - range] {
        f4.extend(v.to_be_bytes());
    }
    segments.iter().for_each(|s| f4.extend(s.1.to_be_bytes()));
    f4.extend(0u16.to_be_bytes());
    segments.iter().for_each(|s| f4.extend(s.0.to_be_bytes()));
    segments.iter().for_each(|s| f4.extend(s.2.to_be_bytes()));
    segments.iter().for_each(|_| f4.extend(0u16.to_be_bytes()));

    // Format 12, every plane.
    let mut f12 = Vec::new();
    f12.extend(12u16.to_be_bytes());
    f12.extend(0u16.to_be_bytes());
    f12.extend((16 + 12 * runs.len() as u32).to_be_bytes());
    f12.extend(0u32.to_be_bytes());
    f12.extend((runs.len() as u32).to_be_bytes());
    for &(start, end, id) in &runs {
        f12.extend(start.to_be_bytes());
        f12.extend(end.to_be_bytes());
        f12.extend((id as u32).to_be_bytes());
    }

    let mut out = Vec::new();
    out.extend(0u16.to_be_bytes());
    out.extend(2u16.to_be_bytes());
    let f4_at = 4 + 2 * 8;
    for (encoding, offset) in [(1u16, f4_at), (10, f4_at + f4.len())] {
        out.extend(3u16.to_be_bytes());
        out.extend(encoding.to_be_bytes());
        out.extend((offset as u32).to_be_bytes());
    }
    out.extend(f4);
    out.extend(f12);
    out
}

fn name(style: &crate::Style) -> Vec<u8> {
    let subfamily = match (style.bold, style.italic) {
        (false, false) => "Regular",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "Bold Italic",
    };
    let full = format!("{} {subfamily}", style.family);
    let postscript: String = format!("{}-{}", style.family, subfamily)
        .chars()
        .filter(|c| c.is_ascii_graphic() && !"[](){}<>/%".contains(*c))
        .collect();
    let records = [(1u16, style.family.as_str()), (2, subfamily), (3, &full), (4, &full), (6, &postscript)];
    let mut strings = Vec::new();
    let mut out = Vec::new();
    out.extend(0u16.to_be_bytes());
    out.extend((records.len() as u16).to_be_bytes());
    out.extend((6 + 12 * records.len() as u16).to_be_bytes());
    for (id, text) in records {
        let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for v in [3u16, 1, 0x409, id, utf16.len() as u16, strings.len() as u16] {
            out.extend(v.to_be_bytes());
        }
        strings.extend(utf16);
    }
    out.extend(strings);
    out
}

fn head(upm: i32, max_advance: u16, ascent: i32, descent: i32, bold: bool, italic: bool, ppem: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(0x0001_0000u32.to_be_bytes());
    out.extend(0x0001_0000u32.to_be_bytes());
    out.extend(0u32.to_be_bytes()); // checksum adjustment, set once assembled
    out.extend(0x5F0F_3CF5u32.to_be_bytes());
    out.extend(0b1011u16.to_be_bytes());
    out.extend((upm as u16).to_be_bytes());
    out.extend([0u8; 16]); // created and modified: none, so a build is reproducible
    for v in [0, -descent, max_advance as i32, ascent] {
        out.extend((v as i16).to_be_bytes());
    }
    out.extend((bold as u16 | (italic as u16) << 1).to_be_bytes());
    out.extend((ppem as u16).to_be_bytes());
    out.extend(2i16.to_be_bytes());
    out.extend(0i16.to_be_bytes());
    out.extend(0i16.to_be_bytes());
    out
}

fn hhea(ascent: i32, descent: i32, max_advance: u16, glyphs: usize) -> Vec<u8> {
    let mut out = 0x0001_0000u32.to_be_bytes().to_vec();
    for v in [ascent, -descent, 0] {
        out.extend((v as i16).to_be_bytes());
    }
    out.extend(max_advance.to_be_bytes());
    for v in [0i16, 0, max_advance as i16, 1, 0, 0, 0, 0, 0, 0, 0] {
        out.extend(v.to_be_bytes());
    }
    out.extend((glyphs as u16).to_be_bytes());
    out
}

fn os2(design: &BitmapFont, cell_advance: u32, codepoints: &[u32], ascent: i32, descent: i32) -> Vec<u8> {
    let style = &design.style;
    let mut out = Vec::new();
    let i16s = |out: &mut Vec<u8>, values: &[i32]| values.iter().for_each(|v| out.extend((*v as i16).to_be_bytes()));
    i16s(&mut out, &[4, cell_advance as i32 * UNITS_PER_PIXEL]);
    i16s(&mut out, &[if style.bold { 700 } else { 400 }, 5, 0]);
    i16s(&mut out, &[0; 10]); // sub- and superscript, strikeout
    i16s(&mut out, &[0]);
    out.extend([2, 0, if style.bold { 8 } else { 6 }, if style.monospace { 9 } else { 0 }, 0, 0, 0, 0, 0, 0]);
    out.extend([0u8; 16]); // Unicode ranges
    out.extend(*b"    ");
    let selection: u16 = match (style.bold, style.italic) {
        (false, false) => 0x40,
        (b, i) => (b as u16) << 5 | i as u16,
    };
    out.extend(selection.to_be_bytes());
    let first = codepoints.first().copied().unwrap_or(0).min(0xFFFF);
    let last = codepoints.last().copied().unwrap_or(0).min(0xFFFF);
    i16s(&mut out, &[first as i32, last as i32, ascent, -descent, 0, ascent, descent]);
    out.extend([0u8; 8]); // code page ranges
    i16s(&mut out, &[0, 0, 0, 0x20, 1]);
    out
}

fn post(design: &BitmapFont, monospace: bool) -> Vec<u8> {
    let mut out = 0x0003_0000u32.to_be_bytes().to_vec();
    out.extend(0u32.to_be_bytes());
    out.extend((-(design.descent * UNITS_PER_PIXEL) as i16).to_be_bytes());
    out.extend((UNITS_PER_PIXEL as i16).to_be_bytes());
    out.extend((monospace as u32).to_be_bytes());
    out.extend([0u8; 16]);
    out
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, c| {
        let mut word = [0u8; 4];
        word[..c.len()].copy_from_slice(c);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

fn assemble(mut tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    tables.sort_by_key(|t| t.0);
    let n = tables.len() as u16;
    let range = 16 * (1u16 << (15 - n.leading_zeros()));
    let mut out = 0x0001_0000u32.to_be_bytes().to_vec();
    for v in [n, range, 15 - n.leading_zeros() as u16, n * 16 - range] {
        out.extend(v.to_be_bytes());
    }
    let mut offset = 12 + 16 * tables.len();
    let mut head_at = 0;
    for (tag, data) in &tables {
        if tag == b"head" {
            head_at = offset;
        }
        out.extend(tag);
        out.extend(checksum(data).to_be_bytes());
        out.extend((offset as u32).to_be_bytes());
        out.extend((data.len() as u32).to_be_bytes());
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&adjustment.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Style;

    fn probe(size: u32, glyphs: Vec<Glyph>) -> BitmapFont {
        BitmapFont {
            style: Style {
                family: "Probe".into(),
                bold: false,
                italic: false,
                monospace: true,
            },
            pixel_size: size,
            ascent: size as i32 - 1,
            descent: 1,
            glyphs,
        }
    }

    fn block(codepoint: u32, advance: u32, size: u32) -> Glyph {
        Glyph {
            codepoint,
            advance,
            width: advance,
            height: size,
            x_offset: 0,
            y_offset: -1,
            rows: vec![0xFF; advance.div_ceil(8) as usize * size as usize],
        }
    }

    #[test]
    fn two_sizes_make_one_font_with_two_strikes() {
        let small = probe(4, vec![block('A' as u32, 3, 4), block('M' as u32, 3, 4)]);
        let large = probe(8, vec![block('A' as u32, 5, 8), block('M' as u32, 5, 8), block('Z' as u32, 5, 8)]);
        let otb = to_otb(&[large, small]).unwrap();
        let eblc_count = |otb: &[u8]| {
            let n = u16::from_be_bytes([otb[4], otb[5]]) as usize;
            (0..n)
                .map(|i| 12 + i * 16)
                .find(|r| &otb[*r..*r + 4] == b"EBLC")
                .map(|r| u32::from_be_bytes(otb[r + 8..r + 12].try_into().unwrap()) as usize)
                .map(|at| u32::from_be_bytes(otb[at + 4..at + 8].try_into().unwrap()))
        };
        assert_eq!(eblc_count(&otb), Some(2));
        assert_eq!(checksum(&otb), 0xB1B0_AFBA);
    }

    #[test]
    fn faces_of_two_styles_are_refused() {
        let regular = probe(4, vec![block('A' as u32, 3, 4)]);
        let mut bold = probe(8, vec![block('A' as u32, 5, 8)]);
        bold.style.bold = true;
        assert!(to_otb(&[regular, bold]).is_err());
    }

    #[test]
    fn a_glyph_is_drawn_into_its_cell_at_the_baseline() {
        // A one-pixel dot on the baseline, one pixel in from the left.
        let font = probe(4, Vec::new());
        let dot = Glyph {
            codepoint: '.' as u32,
            advance: 3,
            width: 1,
            height: 1,
            x_offset: 1,
            y_offset: 0,
            rows: vec![0x80],
        };
        // Cell 3 wide, rows 0..3 above the baseline: the dot is row 2, col 1.
        assert_eq!(cell_image(&font, &dot), vec![0b0000_0001, 0b0000_0000]);
    }
}
