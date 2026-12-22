//! Bitmap fonts as OpenType.
//!
//! The terminal draws, measures and lays out fonts through OpenType readers
//! (cosmic-text, swash, ttf-parser), and a pixel face among them is an
//! OpenType file whose glyphs are embedded bitmap strikes: Terminess's 14 px
//! is drawn from its `EBDT` bitmap, not its outline. A BDF or PCF face is the
//! same drawing in an X11 container, so it is read here and written out as an
//! OpenType bitmap font (OTB) holding one strike per pixel size. Past
//! [`to_otb`], nothing can tell a face that began as BDF from one that began
//! as TrueType.
//!
//! [`read`] takes a BDF file, a PCF file or a gzipped PCF file, and
//! [`describe`] answers what an enumeration needs without collecting the
//! glyphs. Only faces whose encoding is Unicode can be written: ISO 10646, or
//! ISO 8859-1, whose code points are Unicode's first 256.

mod bdf;
mod otb;
mod pcf;

use std::fmt;
use std::io::Read;

pub use otb::to_otb;

/// One bitmap face at one pixel size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitmapFont {
    pub style: Style,
    pub pixel_size: u32,
    /// Rows above the baseline and below it.
    pub ascent: i32,
    pub descent: i32,
    /// Sorted by code point, one glyph per code point.
    pub glyphs: Vec<Glyph>,
}

/// What a face is, apart from its size and its glyphs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Style {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    /// Declared character-cell or monospaced (`SPACING` `C` or `M`).
    pub monospace: bool,
}

/// [`describe`]'s answer: the face without its glyphs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Description {
    pub style: Style,
    /// The X logical font name's set width and added style (`SemiCondensed`,
    /// `ja`), which tell apart drawings of one family at one size; empty
    /// where the face states none.
    pub set_width: String,
    pub add_style: String,
    pub pixel_size: u32,
    pub ascent: i32,
    pub descent: i32,
    /// The cell's width: `AVERAGE_WIDTH`, which a character-cell face states
    /// in tenths of a pixel, or else the widest glyph's.
    pub advance: u32,
}

/// One glyph: its ink box and the ink, as the source drew it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub codepoint: u32,
    pub advance: u32,
    pub width: u32,
    pub height: u32,
    /// The box's left edge right of the origin, and its bottom edge above the
    /// baseline.
    pub x_offset: i32,
    pub y_offset: i32,
    /// `height` rows of `width.div_ceil(8)` bytes, leftmost pixel in the high
    /// bit.
    pub rows: Vec<u8>,
}

impl Glyph {
    pub fn pixel(&self, x: u32, y: u32) -> bool {
        let stride = self.width.div_ceil(8) as usize;
        let byte = self.rows[y as usize * stride + (x / 8) as usize];
        byte & (0x80 >> (x % 8)) != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn error<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error(message.into()))
}

/// A gzipped file inflates to more than any bitmap font holds well before
/// this; past it, the file is not one.
const MAX_INFLATED: u64 = 64 << 20;

fn inflate(bytes: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>, Error> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(bytes.into());
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(MAX_INFLATED)
        .read_to_end(&mut out)
        .map_err(|e| Error(format!("gzip: {e}")))?;
    Ok(out.into())
}

/// Read a BDF, PCF or gzipped PCF face.
pub fn read(bytes: &[u8]) -> Result<BitmapFont, Error> {
    let bytes = inflate(bytes)?;
    if pcf::is_pcf(&bytes) {
        pcf::read(&bytes)
    } else if bdf::is_bdf(&bytes) {
        bdf::read(&bytes)
    } else {
        error("neither BDF nor PCF")
    }
}

/// [`read`]'s face without its glyphs; an error for a face [`to_otb`] could
/// not write, such as one in an encoding other than Unicode.
pub fn describe(bytes: &[u8]) -> Result<Description, Error> {
    let bytes = inflate(bytes)?;
    if pcf::is_pcf(&bytes) {
        pcf::describe(&bytes)
    } else if bdf::is_bdf(&bytes) {
        bdf::describe(&bytes)
    } else {
        error("neither BDF nor PCF")
    }
}

/// The X logical font properties both containers carry, read the same way.
#[derive(Default)]
struct Properties {
    family: Option<String>,
    weight: Option<String>,
    slant: Option<String>,
    spacing: Option<String>,
    registry: Option<String>,
    encoding: Option<String>,
    set_width: Option<String>,
    add_style: Option<String>,
    average_width: Option<i64>,
    pixel_size: Option<i64>,
    ascent: Option<i64>,
    descent: Option<i64>,
}

impl Properties {
    fn set(&mut self, name: &str, text: Option<String>, number: Option<i64>) {
        match name {
            "FAMILY_NAME" => self.family = text,
            "WEIGHT_NAME" => self.weight = text,
            "SLANT" => self.slant = text,
            "SPACING" => self.spacing = text,
            "CHARSET_REGISTRY" => self.registry = text,
            "CHARSET_ENCODING" => self.encoding = text,
            "SETWIDTH_NAME" => self.set_width = text,
            "ADD_STYLE_NAME" => self.add_style = text,
            "AVERAGE_WIDTH" => self.average_width = number,
            "PIXEL_SIZE" => self.pixel_size = number,
            "FONT_ASCENT" => self.ascent = number,
            "FONT_DESCENT" => self.descent = number,
            _ => {}
        }
    }

    /// The highest code point the encoding maps onto Unicode unchanged, or
    /// an error naming the encoding that does not.
    fn unicode_limit(&self) -> Result<u32, Error> {
        let registry = self.registry.as_deref().unwrap_or("").to_ascii_uppercase();
        let encoding = self.encoding.as_deref().unwrap_or("");
        match (registry.as_str(), encoding) {
            ("ISO10646", _) => Ok(0x10FFFF),
            ("ISO8859", "1") => Ok(0xFF),
            _ => error(format!("encoding {registry}-{encoding} is not Unicode")),
        }
    }

    /// The description, given the pixel size, the rows above and below the
    /// baseline, and the widest glyph's advance.
    fn describe(&self, (pixel_size, ascent, descent): (u32, i32, i32), widest: i64) -> Result<Description, Error> {
        let style = self.style()?;
        self.unicode_limit()?;
        let advance = match self.average_width {
            Some(tenths) if tenths > 0 => (tenths + 5) / 10,
            _ => widest,
        };
        let text = |v: &Option<String>| v.as_deref().unwrap_or("").trim().to_string();
        Ok(Description {
            style,
            set_width: text(&self.set_width),
            add_style: text(&self.add_style),
            pixel_size,
            ascent,
            descent,
            advance: advance.clamp(0, 255) as u32,
        })
    }

    fn style(&self) -> Result<Style, Error> {
        let family = self
            .family
            .clone()
            .filter(|f| !f.trim().is_empty())
            .ok_or_else(|| Error("no FAMILY_NAME".into()))?;
        let weight = self.weight.as_deref().unwrap_or("").to_ascii_lowercase();
        let slant = self.slant.as_deref().unwrap_or("R").to_ascii_uppercase();
        let spacing = self.spacing.as_deref().unwrap_or("P").to_ascii_uppercase();
        Ok(Style {
            family,
            bold: weight.contains("bold"),
            italic: slant == "I" || slant == "O",
            monospace: spacing == "C" || spacing == "M",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: &str = "STARTFONT 2.1
FONT -Test-Probe-Medium-R-Normal--4-40-75-75-C-30-ISO10646-1
SIZE 4 75 75
FONTBOUNDINGBOX 3 4 0 -1
STARTPROPERTIES 8
FAMILY_NAME \"Probe\"
WEIGHT_NAME \"Medium\"
SLANT \"R\"
SPACING \"C\"
PIXEL_SIZE 4
FONT_ASCENT 3
FONT_DESCENT 1
CHARSET_REGISTRY \"ISO10646\"
CHARSET_ENCODING \"1\"
ENDPROPERTIES
CHARS 2
STARTCHAR A
ENCODING 65
SWIDTH 750 0
DWIDTH 3 0
BBX 3 3 0 0
BITMAP
40
A0
E0
ENDCHAR
STARTCHAR wide
ENCODING 12354
SWIDTH 1500 0
DWIDTH 6 0
BBX 6 4 0 -1
BITMAP
FC
84
84
FC
ENDCHAR
ENDFONT
";

    #[test]
    fn a_bdf_face_is_read_glyph_for_glyph() {
        let font = read(FONT.as_bytes()).unwrap();
        assert_eq!(font.style.family, "Probe");
        assert!(font.style.monospace && !font.style.bold && !font.style.italic);
        assert_eq!((font.pixel_size, font.ascent, font.descent), (4, 3, 1));
        let a = &font.glyphs[0];
        assert_eq!((a.codepoint, a.advance, a.width, a.height), (65, 3, 3, 3));
        let ink: Vec<bool> = (0..3).flat_map(|y| (0..3).map(move |x| (x, y))).map(|(x, y)| a.pixel(x, y)).collect();
        assert_eq!(ink, [false, true, false, true, false, true, true, true, true]);
        assert_eq!(font.glyphs[1].advance, 6);
    }

    #[test]
    fn describe_agrees_with_read() {
        let font = read(FONT.as_bytes()).unwrap();
        let described = describe(FONT.as_bytes()).unwrap();
        assert_eq!(described.style, font.style);
        assert_eq!(
            (described.pixel_size, described.ascent, described.descent, described.advance),
            (font.pixel_size, font.ascent, font.descent, 3)
        );
    }

    #[test]
    fn an_encoding_other_than_unicode_is_refused() {
        let koi = FONT.replace("\"ISO10646\"", "\"KOI8\"").replace("ENCODING \"1\"", "ENCODING \"R\"");
        assert!(describe(koi.as_bytes()).is_err());
        assert!(read(koi.as_bytes()).is_err());
    }

    #[test]
    fn a_gzipped_file_is_read_through() {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(FONT.as_bytes()).unwrap();
        let packed = gz.finish().unwrap();
        assert_eq!(read(&packed).unwrap(), read(FONT.as_bytes()).unwrap());
    }

    /// The faces this repository bundles, when the build has them beside it.
    fn gohu(name: &str) -> BitmapFont {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/assets/fonts/gohu/");
        read(&std::fs::read(format!("{path}{name}")).unwrap()).unwrap()
    }

    #[test]
    fn gohu_reads_as_published() {
        let regular = gohu("gohufont-11.bdf");
        assert_eq!(regular.style.family, "GohuFont");
        assert_eq!((regular.pixel_size, regular.ascent, regular.descent), (11, 9, 2));
        assert_eq!(regular.glyphs.len(), 191);
        assert!(regular.glyphs.iter().all(|g| g.advance == 6));
        let bold = gohu("gohufont-14b.bdf");
        assert!(bold.style.bold);
        assert_eq!((bold.pixel_size, bold.ascent, bold.descent), (14, 11, 3));
    }
}
