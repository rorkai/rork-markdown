//! Compares the math module's layout of the formulas in `tests/math/formulas.txt` with where
//! WebKit draws the math crate's MathML of them in the same fonts, which `tests/math/webkit.txt`
//! records and `make math-references` measures. The formulas take STIX Two Math, and their text
//! takes STIX Two Text at nine tenths of the formulas' size, scaled down in scripts as the math
//! font is. A character that neither has falls back to Noto Sans Armenian.
//!
//! The comparison covers these measurements.
//!
//! - The width of each formula.
//! - The size of each glyph.
//! - The horizontal step from each glyph's origin to the next one's, which keeps one difference
//!   in a single entry rather than moving every glyph after it.
//! - The top and bottom of the ink of each token, the element of MathML that holds a glyph's
//!   character.
//! - The edges of each rule that the page can work out, with the dashes of a dashed rule joined
//!   into one rule.
//!
//! WebKit draws a radical sign itself, without an element of its own, so the comparison leaves
//! the module's radical signs out. WebKit draws the rules of fractions and radicals itself too, so
//! the page works out each edge of such a rule that MathML Core fixes from the boxes that WebKit
//! gives the elements around it. The rules of `\overline` and `\underline` are borders, whose
//! edges WebKit gives.
//!
//! Every difference beyond 0.002 em has to be a line of `tests/math/differences.txt`, which gives
//! its size and a [`Reason`], such as a rule where TeX, which the module follows, and MathML Core
//! as WebKit applies it place a glyph differently.
//!
//! `tests/math/gecko.txt` and `tests/math/chromium.txt` record the same measurements in Gecko and
//! Chromium. The module is not held to them, but the report of a difference from WebKit that
//! `differences.txt` does not list gives theirs beside it, so whoever lists it sees whether the
//! other engines draw the glyph as WebKit does.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use read_fonts::model;
use read_fonts::tables::math::StretchAxis;
use read_fonts::types::GlyphId;
use read_fonts::{FontRef, TableProvider as _};
use rork_markdown_layout::fallback::{BaseCoverage, FallbackCache, FallbackProvider};
use rork_markdown_layout::font::{Font, TableData};
use rork_markdown_layout::math::{
    Error, FormulaLayout, FormulaSize, GlyphFont, MathFont, MathGlyph, MathRule, TextFonts,
};
use rork_markdown_layout::shape::{FontInstance, FontMetrics};
use rork_markdown_math::{Formula, Mode};

/// The point size of the layouts, whose em is 1,000 points.
const POINT_SIZE: f32 = 1000.0;

/// The point size of the text around the formulas as a share of theirs, as the x-heights of the
/// system font of iOS, 0.526 em, and of STIX Two Math, 0.473 em, make it.
const TEXT_SCALE: f32 = 0.9;

/// The file of STIX Two Math in the directory where `make math-font` downloads the fonts.
const MATH_FONT: &str = "stixfonts-v2.13b171/STIXTwoMath-Regular.otf";

/// The files of the faces of STIX Two Text that set the formulas' text, in the order of
/// [`TEXT_FONTS`], and then the file of the font that a cluster falls back to when they cannot
/// show it.
const TEXT_FILES: [&str; 5] = [
    "stixfonts-v2.13b171/STIXTwoText-Regular.otf",
    "stixfonts-v2.13b171/STIXTwoText-Bold.otf",
    "stixfonts-v2.13b171/STIXTwoText-Italic.otf",
    "stixfonts-v2.13b171/STIXTwoText-BoldItalic.otf",
    "noto-1aaeb679c5818b9de345434746aee04a84dd056b/NotoSansArmenian-Regular.otf",
];

/// The faces of STIX Two Text that set each style of text, which leaves sans serif and monospace
/// text in the regular face.
const TEXT_FONTS: TextFonts = TextFonts {
    regular: 0,
    bold: 1,
    italic: 2,
    bold_italic: 3,
    sans_serif: 0,
    monospace: 0,
};

/// The length in ems of a dash of a dashed rule, arydshln's `\dashlinedash` of 4 points.
const DASH: f64 = 0.4;

/// The length in ems of the half dash at each end of a dashed rule.
const HALF_DASH: f64 = DASH / 2.0;

/// The thickness in ems of the rules of an `array`, LaTeX's `\arrayrulewidth` of 0.4 points.
const ARRAY_RULE: f64 = 0.04;

/// A formula whose radicand with its gap and rule is exactly as tall as the first radical sign
/// of STIX Two Math, which WebKit build 2405 rounded past that sign on 2026-12-17.
const SIGN_BOUNDARY: &str = r"$$\sqrt{(\gamma)}$$";

/// A label that makes its arrow longer than one equals sign by a whole number of the longest steps
/// between two of them, which rounding at some point size could count as one step more.
const EQUALS_BOUNDARY: &str = r"$\scriptscriptstyle\xlongequal{\kern5em}$";

/// How far in ems a measurement may stray from WebKit's, or from a known difference.
const TOLERANCE: f64 = 0.002;

/// Why the module places a glyph where WebKit does not, as WebKit's build 2405 of Playwright
/// 1.66.0 and the MathML Core draft of 2026-11-30 showed on 2026-12-17.
#[derive(Clone, Copy, Debug)]
enum Reason {
    /// TeX adds a character's italic correction after it when the character has no subscript,
    /// which MathML Core never does, and moves a superscript right by the correction of its
    /// character, which WebKit does not do either. TeX also moves the limits of an operator
    /// character apart by the correction, which MathML Core asks for and WebKit does not do.
    ItalicCorrection,
    /// `XeTeX` moves the subscript of an operator character left by the operator's italic
    /// correction in every style, and MathML Core only for a large operator in display style,
    /// where it also lets the operator's advance cover the subscript's space after it.
    LargeOperatorScripts,
    /// MathML Core shifts the scripts of a single character by the baseline drops too, which TeX
    /// applies only to a nucleus that is not a single character.
    CharacterDrops,
    /// TeX takes the baseline drops from the font at the size of the scripts, and WebKit at the
    /// size of the nucleus.
    DropSize,
    /// TeX centers an operator character on the math axis in every style, and MathML Core only a
    /// large operator in display style.
    OperatorAxis,
    /// The module shapes an operator name with the math font's `math` script, so the name takes
    /// none of the kerning that WebKit gives it as Latin text.
    OperatorKerning,
    /// The math crate writes a thin space in an operator name as a space character, which the
    /// font draws narrower than TeX's thin space.
    OperatorSpace,
    /// `XeTeX` with unicode-math shapes script style with the first alternates of the font's
    /// `ssty` feature and scriptscript style with the second, which WebKit does not apply.
    ScriptAlternates,
    /// TeX puts the radicand in the middle of the room that a tall radical sign leaves, as rule
    /// 11 of Appendix G does, so the rule sits at the top of the sign. MathML Core puts the rule
    /// the gap above the radicand and lets the sign reach below it.
    RadicalClearance,
    /// TeX lowers an accent by the smaller of its base's height and `AccentBaseHeight`, as rule
    /// 12 of Appendix G does with the x-height, and MathML Core puts the accent on top of its
    /// base.
    AccentHeight,
    /// TeX puts the top accent attachment of an accent over that of the character it accents,
    /// and MathML Core centers the accent over its base.
    AccentAttachment,
    /// The module draws a spacing accent such as U+005E as the combining mark that MathML Core
    /// pairs with it, such as U+0302, and an arrow such as U+2192 as the combining arrow that
    /// unicode-math gives it, such as U+20D7, and WebKit draws the spacing character, whose
    /// origin and ink differ.
    AccentCharacter,
    /// WebKit fits the box of a combining mark, which has no advance, to the mark's ink, so the
    /// page measures the left of the ink as the mark's origin.
    MarkOrigin,
    /// TeX attaches the scripts of an accented character to the character, so the accent does
    /// not raise a superscript, and MathML Core attaches them to the accented base.
    AccentScripts,
    /// The module shapes an accented character with the font's `dtls` feature, so the `i` of
    /// `\dot{i}` has no dot of its own, which WebKit does not apply.
    DotlessForms,
    /// The module shapes an accent over a base taller than the font's
    /// `FlattenedAccentBaseHeight` with the font's `flac` feature, which WebKit does not apply.
    FlattenedAccents,
    /// TeX places the limits of every op atom with the font's limit gaps, and MathML Core only
    /// those of a large operator, placing other limits with the overbar and underbar gaps.
    LimitGaps,
    /// The module counts the `OverbarExtraAscender` above an overline in the overline's height,
    /// which the border that the MathML draws the overline with leaves out.
    OverbarAscender,
    /// TeX lets the delimiters around a subformula fall short of its height and depth by
    /// `\delimiterfactor` and `\delimitershortfall`, and MathML Core grows them to cover it.
    DelimiterSize,
    /// TeX centers every delimiter on the math axis, and WebKit sets a delimiter that is taller
    /// than the rest of its row elsewhere.
    DelimiterAxis,
    /// TeX grows the delimiters of a fraction such as `\binom` to its `delim1` or `delim2`, and
    /// MathML Core grows them to cover the fraction.
    FractionDelimiters,
    /// WebKit draws the largest variant of some characters of STIX Two Math, such as `{`, `|`
    /// and U+21D2, where TeX builds their glyph assembly.
    GlyphAssembly,
    /// `XeTeX` overlaps the parts of a glyph assembly by no more than their connectors allow, so
    /// U+2192 grows in steps and can pass its size, and WebKit builds it to its size.
    AssemblyOverlap,
    /// `XeTeX` takes the widest variant of an accent that is no wider than its base, and MathML
    /// Core the narrowest that covers the base, which then widens the base's box.
    WideAccent,
    /// TeX places the labels of an extensible arrow as the limits of an operator, and MathML
    /// Core with the `MATH` table's parameters for a stack around a stretched operator.
    StretchStack,
    /// LaTeX draws two rules side by side 0.4 points thick and starts the second 2 points after
    /// the first, and a CSS double border draws each of its two lines a third of its width.
    DoubleRule,
    /// A horizontal rule of an `array` ends at the middle of the outer vertical rules, as LaTeX
    /// draws it, and the top or bottom border of a cell runs under the whole of its side border.
    RuleCorners,
    /// amsmath sets the rows of its alignments 15 points apart unless they come closer than its
    /// `\lineskiplimit` of 3 points, and then puts its `\lineskip` of 4 points between them. The
    /// MathML pads each row with `\jot`, 3 points, so tall rows sit a point closer. It keeps the
    /// rows of `smallmatrix` and `subarray` apart with a strut above each row, so a row sits
    /// farther below a row with a descender than TeX puts it.
    LineSkip,
    /// TeX takes a negative length after `\\` off the space below its row, and CSS padding cannot
    /// be negative, so the MathML takes off no more than the padding under the row.
    NegativePadding,
    /// The math crate's MathML writes a space at either end of a text as U+00A0, because CSS
    /// drops a space there, and STIX Two Text kerns `f` before a space and not before U+00A0.
    NoBreakSpace,
    /// WebKit sets the text of an `mtext` in scriptscript style at 0.71 of its size in script
    /// style, where the math font's script sizes and Chromium give 55/70 of it (2026-12-18).
    TextSize,
}

impl Reason {
    /// Reads the name that `differences.txt` gives a reason.
    fn from_name(name: &str) -> Result<Self, String> {
        Ok(match name {
            "italic correction" => Self::ItalicCorrection,
            "large operator scripts" => Self::LargeOperatorScripts,
            "character drops" => Self::CharacterDrops,
            "drop size" => Self::DropSize,
            "operator axis" => Self::OperatorAxis,
            "operator kerning" => Self::OperatorKerning,
            "operator space" => Self::OperatorSpace,
            "script alternates" => Self::ScriptAlternates,
            "radical clearance" => Self::RadicalClearance,
            "accent height" => Self::AccentHeight,
            "accent attachment" => Self::AccentAttachment,
            "accent character" => Self::AccentCharacter,
            "mark origin" => Self::MarkOrigin,
            "accent scripts" => Self::AccentScripts,
            "dotless forms" => Self::DotlessForms,
            "flattened accents" => Self::FlattenedAccents,
            "limit gaps" => Self::LimitGaps,
            "overbar ascender" => Self::OverbarAscender,
            "delimiter size" => Self::DelimiterSize,
            "delimiter axis" => Self::DelimiterAxis,
            "fraction delimiters" => Self::FractionDelimiters,
            "glyph assembly" => Self::GlyphAssembly,
            "assembly overlap" => Self::AssemblyOverlap,
            "wide accent" => Self::WideAccent,
            "stretch stack" => Self::StretchStack,
            "double rule" => Self::DoubleRule,
            "rule corners" => Self::RuleCorners,
            "line skip" => Self::LineSkip,
            "negative padding" => Self::NegativePadding,
            "no-break space" => Self::NoBreakSpace,
            "text size" => Self::TextSize,
            _ => return Err(format!("{name:?} names no reason")),
        })
    }
}

/// A browser engine whose drawing of the formulas `make math-references` records.
#[derive(Clone, Copy, Debug)]
enum Engine {
    /// WebKit, build 2405 of Playwright 1.66.0, which fits the box of a token to its ink and for
    /// some tokens stretches it to the baseline.
    WebKit,
    /// Gecko, build 1586 of Playwright 1.66.0, which stretches the box of a token over the font's
    /// ascent and descent around the baseline of each of its glyphs.
    Gecko,
    /// Chromium, the headless shell build 1259 of Playwright 1.66.0, whose box of a token covers
    /// neither the ink of the glyph it draws nor the font's ascent and descent, as its box of 𝑓
    /// ends on the baseline though the glyph descends below it (2026-12-17).
    Chromium,
}

impl Engine {
    /// Every engine, WebKit first.
    const ALL: [Self; 3] = [Self::WebKit, Self::Gecko, Self::Chromium];

    /// Returns the name of the file of `tests/math` that holds the engine's measurements.
    fn file(self) -> &'static str {
        match self {
            Self::WebKit => "webkit.txt",
            Self::Gecko => "gecko.txt",
            Self::Chromium => "chromium.txt",
        }
    }

    /// Returns the top and bottom in ems that the engine gives the box of a token that draws
    /// `glyphs`, or `None` when its box does not follow from them.
    fn token_box(self, fonts: &Fonts, glyphs: &[MathGlyph], token: &Token) -> Option<(f64, f64)> {
        let [ink, with_baseline] = ink(fonts, glyphs);
        match self {
            Self::WebKit => {
                let nearer = |ours: f64, other: f64, theirs: f64| {
                    if (ours - theirs).abs() <= TOLERANCE {
                        ours
                    } else {
                        other
                    }
                };
                Some((
                    nearer(ink.0, with_baseline.0, token.top),
                    nearer(ink.1, with_baseline.1, token.bottom),
                ))
            }
            Self::Gecko => Some(glyphs.iter().fold(ink, |(top, bottom), glyph| {
                let y = f64::from(glyph.y) / f64::from(POINT_SIZE);
                let size = scale(glyph);
                let face = fonts.face(glyph);
                (
                    top.min(y - face.ascent * size),
                    bottom.max(y + face.descent * size),
                )
            })),
            Self::Chromium => None,
        }
    }
}

/// A difference from WebKit that `differences.txt` explains.
#[derive(Debug)]
struct Known {
    formula: String,
    what: String,
    difference: f64,
    reasons: Vec<Reason>,
}

/// The math font, the text fonts and the fallback font, each in two readings, the module's and
/// one that gives each glyph's ink.
struct Fonts {
    math: MathFont,
    math_face: Face,
    text: Vec<Face>,
    /// The glyphs of the radical sign, its vertical variants and the parts of its glyph
    /// assembly.
    radical_signs: HashSet<u16>,
    /// The parts of every vertical glyph assembly.
    vertical_parts: HashSet<u16>,
    /// The parts of every horizontal glyph assembly.
    horizontal_parts: HashSet<u16>,
}

/// A font as read-fonts reads it, for the ink of its glyphs and its metrics.
struct Face {
    font: Font,
    model: model::Font,
    units_per_em: f64,
    /// The ascent of the font's horizontal header, in ems.
    ascent: f64,
    /// The descent of the font's horizontal header as a positive length, in ems.
    descent: f64,
}

impl Fonts {
    /// Returns the face of the font that draws `glyph`.
    fn face(&self, glyph: &MathGlyph) -> &Face {
        match glyph.font {
            GlyphFont::Math => &self.math_face,
            GlyphFont::Text(index) => self.text.get(usize::from(index)).unwrap_or(&self.math_face),
        }
    }

    /// Lays out `formula` at a size, with its text in STIX Two Text at [`TEXT_SCALE`] of that size
    /// and the fallback font after it.
    fn layout(
        &self,
        formula: &Formula,
        size: impl Into<FormulaSize>,
    ) -> Result<FormulaLayout, Error> {
        let size = size.into();
        let mut provider = LastFont(
            self.text
                .iter()
                .map(|face| {
                    FontInstance::with_point_size(face.font.clone(), size.point_size * TEXT_SCALE)
                })
                .collect(),
        );
        self.math.layout_with_fallback(
            formula,
            size,
            &mut provider,
            &FallbackCache::new(),
            TEXT_FONTS,
            None,
        )
    }
}

/// A provider whose fallback font for every cluster is the last of its fonts.
struct LastFont(Vec<FontInstance>);

impl FallbackProvider for LastFont {
    fn fonts(&self) -> &[FontInstance] {
        &self.0
    }

    fn fallback_font(&mut self, _: u16, _: Option<&str>, _: &str) -> Option<u16> {
        u16::try_from(self.0.len().checked_sub(1)?).ok()
    }

    fn cascade_font(&mut self, _: u16, _: Option<&str>, _: usize) -> Option<u16> {
        None
    }

    fn keeps_fallback_font(&self, _: &str, _: BaseCoverage) -> bool {
        false
    }
}

/// A glyph that an engine draws, with the x of its origin and its font size, both in ems.
#[derive(Debug)]
struct Glyph {
    x: f64,
    size: f64,
}

/// The ink of a token, which holds the glyphs from `first` on, as its top and bottom in ems
/// below the formula's baseline.
#[derive(Debug)]
struct Token {
    first: usize,
    count: usize,
    top: f64,
    bottom: f64,
}

/// The edges of a rule that an engine draws, as its left, top, right and bottom in ems from the
/// left edge of the formula's box and below its baseline, or `None` for an edge that the page
/// could not work out.
type Edges = [Option<f64>; 4];

/// What an engine draws for one formula.
#[derive(Debug, Default)]
struct Reference {
    formula: String,
    width: f64,
    glyphs: Vec<Glyph>,
    tokens: Vec<Token>,
    rules: Vec<Edges>,
}

/// Reads a file of this crate.
fn read(name: &str) -> Result<String, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(path).map_err(|error| format!("{name}: {error}"))
}

/// Returns the path of a font file that `make math-font` downloads, such as [`MATH_FONT`].
fn font_path(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.build/math")
        .join(file)
}

/// Reads a font file that `make math-font` downloads, such as [`MATH_FONT`].
fn font_file(file: &str) -> Result<Vec<u8>, String> {
    let path = font_path(file);
    fs::read(&path).map_err(|error| {
        format!(
            "{} cannot be read, so run make math-font to download it: {error}",
            path.display()
        )
    })
}

/// Returns each table of `font` by its tag.
fn tables(font: &FontRef<'_>) -> HashMap<[u8; 4], TableData> {
    font.table_directory()
        .table_records()
        .iter()
        .filter_map(|record| {
            let data = font.table_data(record.tag())?;
            Some((
                record.tag().to_be_bytes(),
                TableData::from_owner(data.as_bytes().to_vec()),
            ))
        })
        .collect()
}

/// Reads a font file that `make math-font` downloads, such as [`MATH_FONT`].
fn face(file: &str) -> Result<Face, String> {
    let bytes = font_file(file)?;
    let font = FontRef::new(&bytes).map_err(|error| error.to_string())?;
    let tables = tables(&font);
    let units_per_em = f64::from(
        font.head()
            .map_err(|error| error.to_string())?
            .units_per_em(),
    );
    let header = font.hhea().map_err(|error| error.to_string())?;
    let ascent = f64::from(header.ascender().to_i16()) / units_per_em;
    let descent = -f64::from(header.descender().to_i16()) / units_per_em;
    Ok(Face {
        font: Font::from_tables(move |tag| tables.get(&tag).cloned())
            .map_err(|error| error.to_string())?,
        model: model::Font::new(bytes, 0).ok_or(format!("{file} cannot be read"))?,
        units_per_em,
        ascent,
        descent,
    })
}

/// Reads STIX Two Math, the faces of STIX Two Text and the fallback font.
fn fonts() -> Result<Fonts, String> {
    let bytes = font_file(MATH_FONT)?;
    let font = FontRef::new(&bytes).map_err(|error| error.to_string())?;
    let radical_signs = radical_signs(&font)?;
    let vertical_parts = parts(&font, StretchAxis::Vertical)?;
    let horizontal_parts = parts(&font, StretchAxis::Horizontal)?;
    let math_face = face(MATH_FONT)?;
    Ok(Fonts {
        math: MathFont::try_from(math_face.font.clone()).map_err(|error| error.to_string())?,
        math_face,
        text: TEXT_FILES
            .iter()
            .map(|file| face(file))
            .collect::<Result<_, _>>()?,
        radical_signs,
        vertical_parts,
        horizontal_parts,
    })
}

/// Returns the glyph of U+221A SQUARE ROOT, those of its vertical variants and the parts of its
/// glyph assembly.
fn radical_signs(font: &FontRef<'_>) -> Result<HashSet<u16>, String> {
    let sign = font
        .cmap()
        .map_err(|error| error.to_string())?
        .map_codepoint('\u{221A}')
        .and_then(|sign| u16::try_from(sign.to_u32()).ok())
        .ok_or("STIX Two Math has no radical sign")?;
    let variants = font
        .math()
        .and_then(|math| math.math_variants())
        .map_err(|error| error.to_string())?;
    let mut signs = HashSet::from([sign]);
    if let Some(construction) =
        variants.glyph_construction(GlyphId::from(sign), StretchAxis::Vertical)
    {
        signs.extend(
            construction
                .math_glyph_variant_records()
                .iter()
                .map(|record| record.variant_glyph().to_u16()),
        );
        if let Some(Ok(assembly)) = construction.glyph_assembly() {
            signs.extend(
                assembly
                    .part_records()
                    .iter()
                    .map(|part| part.glyph_id().to_u16()),
            );
        }
    }
    Ok(signs)
}

/// Returns the parts of every glyph assembly of the font along `axis`.
fn parts(font: &FontRef<'_>, axis: StretchAxis) -> Result<HashSet<u16>, String> {
    let variants = font
        .math()
        .and_then(|math| math.math_variants())
        .map_err(|error| error.to_string())?;
    let glyphs = font.maxp().map_err(|error| error.to_string())?.num_glyphs();
    Ok((0..glyphs)
        .filter_map(|glyph| variants.glyph_construction(GlyphId::from(glyph), axis))
        .filter_map(|construction| construction.glyph_assembly()?.ok())
        .flat_map(|assembly| {
            assembly
                .part_records()
                .iter()
                .map(|part| part.glyph_id().to_u16())
                .collect::<Vec<_>>()
        })
        .collect())
}

/// Splits glyphs into the glyphs of each character, which are the parts of its glyph assembly
/// for a character that a glyph assembly draws, because WebKit measures such a character as
/// one.
fn characters<'g>(fonts: &Fonts, glyphs: &'g [MathGlyph]) -> Vec<&'g [MathGlyph]> {
    let mut characters = Vec::new();
    let mut start = 0;
    for index in 1..=glyphs.len() {
        let joins = glyphs.get(index).is_some_and(|glyph| {
            let previous = &glyphs[index - 1];
            let stacked = fonts.vertical_parts.contains(&glyph.id)
                && fonts.vertical_parts.contains(&previous.id)
                && glyph.x.to_bits() == previous.x.to_bits();
            let lined = fonts.horizontal_parts.contains(&glyph.id)
                && fonts.horizontal_parts.contains(&previous.id)
                && glyph.y.to_bits() == previous.y.to_bits();
            glyph.font == GlyphFont::Math
                && previous.font == GlyphFont::Math
                && glyph.source == previous.source
                && glyph.point_size.to_bits() == previous.point_size.to_bits()
                && (stacked || lined)
        });
        if !joins {
            characters.push(&glyphs[start..index]);
            start = index;
        }
    }
    characters
}

/// Splits a formula of a list into its mode and its TeX, which sit between `$` delimiters, or
/// `$$` for display.
fn split(line: &str) -> Result<(Mode, &str), String> {
    line.strip_prefix("$$")
        .and_then(|rest| rest.strip_suffix("$$"))
        .map(|tex| (Mode::Display, tex))
        .or_else(|| {
            line.strip_prefix('$')
                .and_then(|rest| rest.strip_suffix('$'))
                .map(|tex| (Mode::Inline, tex))
        })
        .ok_or_else(|| format!("{line:?} is not between dollar signs"))
}

/// Reads the numbers of a line of an engine's measurements.
fn numbers<const N: usize>(line: &str, fields: &[&str]) -> Result<[f64; N], String> {
    let mut values = [0.0; N];
    if fields.len() != N {
        return Err(format!("{line:?} does not hold {N} numbers"));
    }
    for (value, field) in values.iter_mut().zip(fields) {
        *value = field
            .parse()
            .map_err(|_| format!("{line:?} holds {field:?}, which is not a number"))?;
    }
    Ok(values)
}

/// Reads the measurements of `engine`, which start with its user agent.
fn references(engine: Engine) -> Result<Vec<Reference>, String> {
    let file = engine.file();
    let text = read(&format!("tests/math/{file}"))?;
    let mut references: Vec<Reference> = Vec::new();
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split(' ').collect();
        let [kind @ ("box" | "glyph" | "ink" | "rule"), rest @ ..] = fields.as_slice() else {
            references.push(Reference {
                formula: line.to_owned(),
                ..Reference::default()
            });
            continue;
        };
        let reference = references
            .last_mut()
            .ok_or_else(|| format!("{file} measures before it names a formula"))?;
        match (*kind, rest) {
            ("box", _) => {
                let [width, _, _] = numbers(line, rest)?;
                reference.width = width;
            }
            ("glyph", [_, rest @ ..]) => {
                let [x, size] = numbers(line, rest)?;
                reference.glyphs.push(Glyph { x, size });
            }
            ("rule", [left, top, right, bottom]) => {
                let mut edges = [None; 4];
                for (edge, field) in edges.iter_mut().zip([left, top, right, bottom]) {
                    if *field != "-" {
                        let [value] = numbers(line, &[field])?;
                        *edge = Some(value);
                    }
                }
                reference.rules.push(edges);
            }
            ("rule", _) => return Err(format!("{line:?} does not hold four edges")),
            _ => {
                let [top, bottom] = numbers(line, rest)?;
                let first = reference
                    .tokens
                    .last()
                    .map_or(0, |token| token.first + token.count);
                reference.tokens.push(Token {
                    first,
                    count: reference.glyphs.len() - first,
                    top,
                    bottom,
                });
            }
        }
    }
    Ok(references)
}

/// Reads `differences.txt`, whose lines hold a formula, what differs, by how many ems the
/// module's value is larger and the names of the reasons, separated by tabs.
fn known_differences() -> Result<Vec<Known>, String> {
    read("tests/math/differences.txt")?
        .lines()
        .map(|line| {
            let [formula, what, difference, reasons] = line.split('\t').collect::<Vec<_>>()[..]
            else {
                return Err(format!("{line:?} does not hold four fields"));
            };
            Ok(Known {
                formula: formula.to_owned(),
                what: what.to_owned(),
                difference: difference
                    .parse()
                    .map_err(|_| format!("{line:?} gives no number of ems"))?,
                reasons: reasons
                    .split(", ")
                    .map(Reason::from_name)
                    .collect::<Result<_, _>>()?,
            })
        })
        .collect()
}

/// Returns the font size of `glyph` in ems.
fn scale(glyph: &MathGlyph) -> f64 {
    f64::from(glyph.point_size) / f64::from(POINT_SIZE)
}

/// Returns the ink of glyphs as its top and bottom in ems, and again with the glyphs' baseline
/// added, as WebKit adds it to a token whose text it lays out as text rather than drawing the
/// glyph itself.
fn ink(fonts: &Fonts, glyphs: &[MathGlyph]) -> [(f64, f64); 2] {
    let em = f64::from(POINT_SIZE);
    let mut ink = (f64::INFINITY, f64::NEG_INFINITY);
    let mut with_baseline = ink;
    for glyph in glyphs {
        let y = f64::from(glyph.y) / em;
        with_baseline = (with_baseline.0.min(y), with_baseline.1.max(y));
        let face = fonts.face(glyph);
        let Some(extents) = face.model.glyph_metrics().extents(GlyphId::from(glyph.id)) else {
            continue;
        };
        let factor = scale(glyph) / face.units_per_em;
        let top = y - f64::from(extents.y_bearing) * factor;
        let bottom = y + f64::from(extents.height - extents.y_bearing) * factor;
        ink = (ink.0.min(top), ink.1.max(bottom));
        with_baseline = (with_baseline.0.min(top), with_baseline.1.max(bottom));
    }
    [ink, with_baseline]
}

/// Returns the left, top, right and bottom of `rules`, in points of `em`, with the dashes of each
/// dashed rule joined into one rule.
///
/// The module draws a dashed rule as half a dash, its whole dashes and half a dash on one line, all
/// as thick as the rules of an `array`, so each run of pieces in that pattern is one rule, whatever
/// an engine draws for it. A dashed rule no longer than a dash is one piece already.
fn joined(rules: &[MathRule], em: f64) -> Vec<[f32; 4]> {
    let edges = |rule: &MathRule| [rule.x, rule.y, rule.x + rule.width, rule.y + rule.height];
    let near = |ours: f32, ems: f64| (f64::from(ours) / em - ems).abs() < 0.001;
    let is = |rule: &MathRule, length: f64| {
        near(rule.width.max(rule.height), length) && near(rule.width.min(rule.height), ARRAY_RULE)
    };
    let close = |ours: f32, theirs: f32| f64::from((ours - theirs).abs()) / em < 0.001;
    let on_line = |first: &MathRule, next: &MathRule| {
        if first.width >= first.height {
            close(next.y, first.y) && close(next.height, first.height)
        } else {
            close(next.x, first.x) && close(next.width, first.width)
        }
    };
    let mut joined = Vec::with_capacity(rules.len());
    let mut index = 0;
    while let Some(first) = rules.get(index) {
        let mut end = index;
        if is(first, HALF_DASH) {
            let mut next = index + 1;
            while rules
                .get(next)
                .is_some_and(|rule| on_line(first, rule) && is(rule, DASH))
            {
                next += 1;
            }
            if rules
                .get(next)
                .is_some_and(|rule| on_line(first, rule) && is(rule, HALF_DASH))
            {
                end = next;
            }
        }
        let union = rules
            .get(index + 1..=end)
            .unwrap_or_default()
            .iter()
            .map(edges)
            .fold(edges(first), |union, piece| {
                [
                    union[0].min(piece[0]),
                    union[1].min(piece[1]),
                    union[2].max(piece[2]),
                    union[3].max(piece[3]),
                ]
            });
        joined.push(union);
        index = end + 1;
    }
    joined
}

/// Returns what differs between the module's layout of a formula and the drawing of `engine`,
/// each as what differs and how many ems larger the module's value is.
fn differences(
    fonts: &Fonts,
    engine: Engine,
    reference: &Reference,
    layout: &FormulaLayout,
) -> Result<Vec<(String, f64)>, String> {
    let em = f64::from(POINT_SIZE);
    let glyphs: Vec<MathGlyph> = layout
        .glyphs
        .iter()
        .filter(|glyph| glyph.font != GlyphFont::Math || !fonts.radical_signs.contains(&glyph.id))
        .cloned()
        .collect();
    let characters = characters(fonts, &glyphs);
    if characters.len() != reference.glyphs.len() {
        return Err(format!(
            "{} lays out {} characters besides radical signs, and {engine:?} draws {}",
            reference.formula,
            characters.len(),
            reference.glyphs.len()
        ));
    }
    let rules = joined(&layout.rules, em);
    if rules.len() != reference.rules.len() {
        return Err(format!(
            "{} lays out {} rules, and {engine:?} draws {}",
            reference.formula,
            rules.len(),
            reference.rules.len()
        ));
    }
    let mut found = Vec::new();
    let mut compare = |what: String, ours: f64, theirs: f64| {
        if (ours - theirs).abs() > TOLERANCE {
            found.push((what, ours - theirs));
        }
    };
    compare(
        "width".to_owned(),
        f64::from(layout.width) / em,
        reference.width,
    );
    let mut previous = (0.0, 0.0);
    for (index, (character, theirs)) in characters.iter().zip(&reference.glyphs).enumerate() {
        let Some(glyph) = character.first() else {
            continue;
        };
        let x = f64::from(glyph.x) / em;
        compare(
            format!("x of glyph {index}"),
            x - previous.0,
            theirs.x - previous.1,
        );
        compare(format!("size of glyph {index}"), scale(glyph), theirs.size);
        previous = (x, theirs.x);
    }
    for (index, (ours, theirs)) in rules.into_iter().zip(&reference.rules).enumerate() {
        let names = ["left", "top", "right", "bottom"];
        for ((name, ours), theirs) in names.into_iter().zip(ours).zip(theirs) {
            if let Some(theirs) = theirs {
                compare(
                    format!("{name} of rule {index}"),
                    f64::from(ours) / em,
                    *theirs,
                );
            }
        }
    }
    for token in &reference.tokens {
        let glyphs: Vec<MathGlyph> = characters
            .get(token.first..token.first + token.count)
            .unwrap_or_default()
            .iter()
            .flat_map(|character| character.iter().cloned())
            .collect();
        let Some((top, bottom)) = engine.token_box(fonts, &glyphs, token) else {
            continue;
        };
        let top = top - token.top;
        let bottom = bottom - token.bottom;
        if top.abs() > TOLERANCE && (top - bottom).abs() <= TOLERANCE {
            compare(format!("y of glyph {}", token.first), top, 0.0);
        } else {
            compare(format!("top of glyph {}", token.first), top, 0.0);
            compare(format!("bottom of glyph {}", token.first), bottom, 0.0);
        }
    }
    Ok(found)
}

/// Returns the part of a measurement's name that names the glyph whose top, bottom or y it
/// measures, or `None` when it measures no glyph vertically.
fn vertical_glyph(what: &str) -> Option<&str> {
    ["y of ", "top of ", "bottom of "]
        .iter()
        .find_map(|prefix| what.strip_prefix(prefix))
        .filter(|subject| subject.starts_with("glyph "))
}

/// Returns, after a tab for each engine, what the engine's differences say about the measurement
/// `what`, such as `Gecko agrees` or `Gecko y of glyph 1 +0.1210`.
fn beside(others: &[(Engine, Vec<(String, f64)>)], what: &str) -> String {
    let glyph = vertical_glyph(what);
    others
        .iter()
        .filter(|(engine, _)| glyph.is_none() || !matches!(engine, Engine::Chromium))
        .map(|(engine, found)| {
            let same: Vec<String> = found
                .iter()
                .filter(|(theirs, _)| {
                    theirs == what
                        || glyph.is_some_and(|glyph| vertical_glyph(theirs) == Some(glyph))
                })
                .map(|(theirs, difference)| format!("{theirs} {difference:+.4}"))
                .collect();
            if same.is_empty() {
                format!("\t{engine:?} agrees")
            } else {
                format!("\t{engine:?} {}", same.join(", "))
            }
        })
        .collect()
}

#[test]
fn formulas_match_webkit_apart_from_known_differences() -> Result<(), String> {
    let fonts = fonts()?;
    let known = known_differences()?;
    let list = read("tests/math/formulas.txt")?;
    let listed: Vec<&str> = list.lines().filter(|line| !line.is_empty()).collect();
    let mut engines = Vec::new();
    for engine in Engine::ALL {
        let references = references(engine)?;
        if !references
            .iter()
            .map(|reference| reference.formula.as_str())
            .eq(listed.iter().copied())
        {
            return Err(format!(
                "{} does not measure the formulas of formulas.txt. Run make math-references.",
                engine.file()
            ));
        }
        engines.push((engine, references));
    }
    let mut report = String::new();
    let mut found = Vec::new();
    for (index, line) in listed.iter().enumerate() {
        let (mode, tex) = split(line)?;
        let formula = Formula::parse(tex, mode).map_err(|error| error.to_string())?;
        let layout = fonts
            .layout(&formula, POINT_SIZE)
            .map_err(|error| format!("{line}: {error}"))?;
        let mut measured = Vec::new();
        for (engine, references) in &engines {
            let reference = references
                .get(index)
                .ok_or("an engine measures too few formulas")?;
            measured.push((*engine, differences(&fonts, *engine, reference, &layout)?));
        }
        let [(_, webkit), others @ ..] = measured.as_slice() else {
            return Err("no engine measures the formulas".to_owned());
        };
        for (what, difference) in webkit {
            let entry = known
                .iter()
                .find(|entry| entry.formula == *line && entry.what == *what);
            let problem = match entry {
                Some(entry) if (difference - entry.difference).abs() <= TOLERANCE => None,
                Some(entry) => Some(format!(
                    "{line}\t{what}\t{difference:+.4}, where {:?} explain {:+.4}",
                    entry.reasons, entry.difference
                )),
                None => Some(format!(
                    "{line}\t{what}\t{difference:+.4}{}",
                    beside(others, what)
                )),
            };
            if let Some(problem) = problem {
                writeln!(report, "{problem}").map_err(|error| error.to_string())?;
            }
            found.push((*line, what.clone()));
        }
    }
    for entry in &known {
        if !found
            .iter()
            .any(|(formula, what)| *formula == entry.formula && *what == entry.what)
        {
            writeln!(
                report,
                "{}\t{} no longer differs",
                entry.formula, entry.what
            )
            .map_err(|error| error.to_string())?;
        }
    }
    if report.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "These differences from WebKit are not the ones in differences.txt. Each new one shows \
             what Gecko and Chromium measure beside it.\n{report}"
        ))
    }
}

/// A PNG image that ends after its `IHDR` chunk, which Core Text cannot create an image from.
const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n\
    \0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90\x77\x53\xde";

/// Returns an `sbix` table with one strike that holds `png` as the PNG image of `glyph`, in a font
/// with `glyph_count` glyphs.
fn sbix(glyph: u16, glyph_count: u16, png: &[u8]) -> Vec<u8> {
    let image = [&0_i32.to_be_bytes(), b"png ", png].concat();
    let data_start = 4 + 4 * (u32::from(glyph_count) + 1);
    let image_length = u32::try_from(image.len()).unwrap_or(0);
    let offsets: Vec<u8> = (0..=glyph_count)
        .flat_map(|id| (data_start + if id > glyph { image_length } else { 0 }).to_be_bytes())
        .collect();
    [
        &[0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 12, 0, 160, 0, 72][..],
        &offsets,
        &image,
    ]
    .concat()
}

#[test]
fn a_glyph_whose_image_core_text_cannot_draw_takes_the_ink_of_its_outline() -> Result<(), String> {
    let bytes = font_file(MATH_FONT)?;
    let font = FontRef::new(&bytes).map_err(|error| error.to_string())?;
    let glyph_count = font.maxp().map_err(|error| error.to_string())?.num_glyphs();
    let formula =
        Formula::parse(r"\operatorname{a}", Mode::Inline).map_err(|error| error.to_string())?;
    let layout = |tables: HashMap<[u8; 4], TableData>| -> Result<FormulaLayout, String> {
        let font = Font::from_tables(move |tag| tables.get(&tag).cloned())
            .map_err(|error| error.to_string())?;
        MathFont::try_from(font)
            .map_err(|error| error.to_string())?
            .layout(&formula, 10.0, &[], TextFonts::default(), None)
            .map_err(|error| error.to_string())
    };
    let outline = layout(tables(&font))?;
    let glyph = outline.glyphs.first().ok_or("the formula has no glyph")?.id;
    let mut broken = tables(&font);
    broken.insert(
        *b"sbix",
        TableData::from_owner(sbix(glyph, glyph_count, PNG_HEADER)),
    );
    assert_eq!(layout(broken)?, outline);
    Ok(())
}

#[test]
fn absolute_lengths_scale_with_the_length_of_a_point() -> Result<(), String> {
    let fonts = fonts()?;
    for unit in ["pt", "pc", "in", "bp", "cm", "mm", "dd", "cc"] {
        let tex = format!("a\\hspace{{0.5{unit}}}b \\\\[1{unit}] c");
        let formula = Formula::parse(&tex, Mode::Display).map_err(|error| error.to_string())?;
        let layout = |size: FormulaSize| {
            fonts
                .layout(&formula, size)
                .map_err(|error| error.to_string())
        };
        let points = layout(16.0.into())?;
        let thirds = layout(FormulaSize {
            point_size: 48.0,
            point_length: 3.0,
        })?;
        for (length, expected) in [
            (thirds.width, 3.0 * points.width),
            (thirds.height, 3.0 * points.height),
            (thirds.depth, 3.0 * points.depth),
        ] {
            assert!(
                (length - expected).abs() < 0.01,
                "{tex}: {length} {expected}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_tag_sets_in_the_regular_text_font_after_the_formula() -> Result<(), String> {
    let fonts = fonts()?;
    let cases = [
        ("x \\tag{1}", 3, 2..9),
        ("x \\tag{ 1 }", 3, 2..11),
        ("x \\tag*{1}", 1, 2..10),
        ("\\int_0^1 x \\tag{1}", 3, 11..18),
    ];
    for (tex, glyphs, source) in cases {
        let formula = Formula::parse(tex, Mode::Display).map_err(|error| error.to_string())?;
        let layout = fonts
            .layout(&formula, POINT_SIZE)
            .map_err(|error| error.to_string())?;
        let [row] = layout.rows.as_slice() else {
            return Err(format!("{tex} has {} rows", layout.rows.len()));
        };
        let tag = row.tag.clone().ok_or(format!("{tex} has no tag"))?;
        let set = &layout.glyphs[tag.glyphs.clone()];
        let regular = set
            .iter()
            .all(|glyph| glyph.font == GlyphFont::Text(0) && glyph.source == source);
        let follows = layout.pieces.first().map(|piece| piece.glyphs.end);
        let reach = layout.depth + tag.height;
        let shifted = if reach <= 1200.0 {
            1200.0
        } else {
            reach + 100.0
        };
        if set.len() != glyphs
            || !regular
            || follows != Some(tag.glyphs.start)
            || (tag.separation - 500.0).abs() > 0.01
            || (tag.shifted_baseline - shifted).abs() > 0.01
            || (row.left, row.right, row.baseline, row.centers) != (0.0, layout.width, 0.0, true)
            || (row.glyphs.clone(), tag.shift) != (0..tag.glyphs.start, 0.0)
        {
            return Err(format!("{tex} gives {layout:?}"));
        }
    }
    Ok(())
}

#[test]
fn a_whole_alignment_of_lines_gives_each_row_with_its_tag() -> Result<(), String> {
    let fonts = fonts()?;
    let layout = |tex: &str| {
        let formula = Formula::parse(tex, Mode::Display).map_err(|error| error.to_string())?;
        fonts
            .layout(&formula, POINT_SIZE)
            .map_err(|error| error.to_string())
    };
    let close = |ours: f32, theirs: f32| (ours - theirs).abs() < 0.5;
    let cases = [
        (
            "\\begin{align} a &= b \\tag{1} \\\\ cc &= dd \\\\ ee &= f \\tag*{2} \\end{align}",
            false,
        ),
        (
            "\\begin{gather} a = b \\tag{1} \\\\ cc = dd \\\\ ee = f \\tag*{2} \\end{gather}",
            true,
        ),
        ("a = b \\tag{1} \\\\ cc = dd \\\\ ee = f \\tag*{2}", true),
    ];
    for (tex, centers) in cases {
        let tagged = layout(tex)?;
        let plain = layout(&tex.replace("\\tag{1}", "").replace("\\tag*{2}", ""))?;
        let [first, second, third] = tagged.rows.as_slice() else {
            return Err(format!("{tex} has {} rows", tagged.rows.len()));
        };
        assert_eq!(plain.rows, []);
        assert_eq!(tagged.pieces[0].glyphs, 0..plain.glyphs.len());
        assert_eq!(
            (tagged.width, tagged.height, tagged.depth),
            (plain.width, plain.height, plain.depth)
        );
        assert_eq!(
            (first.glyphs.start, first.glyphs.end),
            (0, second.glyphs.start)
        );
        assert_eq!(
            (second.glyphs.end, third.glyphs.end),
            (third.glyphs.start, plain.glyphs.len())
        );
        assert!(tagged.rows.iter().all(|row| row.centers == centers));
        assert!(close(second.baseline - first.baseline, 1500.0));
        assert!(close(third.baseline - second.baseline, 1500.0));
        assert_eq!(first.left > 0.0, centers);
        assert!(first.right < second.right && close(second.right, tagged.width));
        let (Some(one), None, Some(two)) = (&first.tag, &second.tag, &third.tag) else {
            return Err(format!("{tex} gives {tagged:?}"));
        };
        assert_eq!((one.glyphs.len(), two.glyphs.len()), (3, 1));
        assert_eq!(
            (one.glyphs.end, two.glyphs.end),
            (two.glyphs.start, tagged.glyphs.len())
        );
        assert!(close(one.shifted_baseline, 1200.0) && close(two.shifted_baseline, 1200.0));
        assert!(close(one.shift, 1560.0 + 400.0 - 660.0) && two.shift == 0.0);
    }
    let backward = layout("\\begin{align} \\hspace{-9em} & a \\tag{1} \\end{align}")?;
    assert_eq!((backward.rows[0].left, backward.rows[0].right), (0.0, 0.0));
    Ok(())
}

#[test]
fn a_tag_on_a_row_that_amsmath_gives_none_is_unsupported() -> Result<(), String> {
    let fonts = fonts()?;
    for tex in [
        "x + \\begin{aligned} a \\tag{1} \\end{aligned}",
        "\\begin{aligned} a \\tag{1} \\end{aligned}^2",
        "\\begin{matrix} a \\tag{1} \\end{matrix}",
        "\\begin{array}{c} a \\tag{1} \\end{array}",
        "\\begin{align} a \\tag{1} \\\\ \\hline b \\end{align}",
        "\\begin{align} a \\tag{1} \\end{align} \\tag{2}",
    ] {
        let formula = Formula::parse(tex, Mode::Display).map_err(|error| error.to_string())?;
        let tag = "\\tag{1}";
        let start = tex.find(tag).ok_or("The formula has no tag.")?;
        let expected = Err(Error::Unsupported(start..start + tag.len()));
        assert_eq!(fonts.layout(&formula, 16.0), expected, "{tex}");
    }
    Ok(())
}

#[test]
fn a_row_under_another_part_counts_as_a_lower_row_where_it_starts_below_the_baseline()
-> Result<(), String> {
    let fonts = fonts()?;
    let has_lower_row = |tex: &str, mode| {
        let formula = Formula::parse(tex, mode).map_err(|error| error.to_string())?;
        let layout = fonts.layout(&formula, POINT_SIZE);
        Ok::<_, String>(layout.map_err(|error| error.to_string())?.has_lower_row)
    };
    for tex in [
        r"\frac{a}{b}",
        r"\frac{x_1}{\sqrt{y}}",
        r"1 + \frac{a}{b}",
        r"\left(\frac{a}{b}\right)^2",
        r"\binom{n}{k}",
        r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
        r"\begin{cases} 1 & x > 0 \\ 0 & x \le 0 \end{cases}",
        r"\underline{x}",
        r"\underbrace{a + b}_{c}",
        r"\boxed{x}",
        r"\lim\limits_{n \to \infty}",
    ] {
        assert!(has_lower_row(tex, Mode::Inline)?, "{tex}");
    }
    for tex in [
        "x",
        "x_1",
        "x_{i,j}^2",
        "x_{y_2}",
        r"x^{\frac{1}{2}}",
        r"\sqrt{x}",
        r"\sqrt[3]{x + y}",
        r"\sum_{i=1}^n i",
        r"\int_a^b f",
        r"\hat{x}",
        r"\left(x\right)",
        r"\frac{a}{}",
        r"\begin{pmatrix} a & b \end{pmatrix}",
    ] {
        assert!(!has_lower_row(tex, Mode::Inline)?, "{tex}");
    }
    assert!(has_lower_row(r"\sum_{i=1}^n i", Mode::Display)?);
    Ok(())
}

#[test]
fn an_arrow_that_the_font_cannot_grow_is_built_from_parts() -> Result<(), String> {
    let fonts = fonts()?;
    let layout = |tex: &str| {
        let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
        fonts
            .layout(&formula, POINT_SIZE)
            .map_err(|error| error.to_string())
    };
    let split = |layout: &FormulaLayout| {
        let glyphs = layout.glyphs.iter().cloned();
        glyphs.partition::<Vec<_>, _>(|glyph| glyph.point_size == POINT_SIZE)
    };
    let close = |ours: f32, theirs: f32| (ours - theirs).abs() < 0.5;
    let script = 0.7 * POINT_SIZE;
    let label = layout("\\scriptstyle abcdef")?.width;
    let mu = POINT_SIZE / 18.0;

    let long = layout("\\xlongequal{abcdef}")?;
    let equals = layout("=")?;
    let (row, above) = split(&long);
    assert!(close(long.width, label + script));
    assert!(close(above[0].x, script / 2.0));
    assert!(
        row.iter()
            .all(|glyph| glyph.id == equals.glyphs[0].id && glyph.y == 0.0)
    );
    let longest_step = equals.width - 4.0 * mu;
    assert!(row[0].x == 0.0 && close(row[row.len() - 1].x + equals.width, long.width));
    assert!(
        row.windows(2)
            .all(|pair| pair[1].x - pair[0].x <= longest_step + 0.5)
    );
    assert_eq!(layout("\\xlongequal{}")?.width, equals.width);

    for (pair, upper, lower) in [
        ("xrightleftharpoons", "xrightharpoonup", "xleftharpoondown"),
        ("xleftrightharpoons", "xleftharpoonup", "xrightharpoondown"),
    ] {
        let pair = layout(&format!("\\{pair}[b]{{abcdef}}"))?;
        let upper = layout(&format!("\\{upper}[b]{{abcdef}}"))?;
        let lower = layout(&format!("\\{lower}[b]{{abcdef}}"))?;
        assert!(close(pair.width, label + 14.0 / 18.0 * script));
        let (arrows, labels) = split(&pair);
        let ((up, up_labels), (down, down_labels)) = (split(&upper), split(&lower));
        let shift = 0.22 * 0.473 * POINT_SIZE;
        let moved = up
            .iter()
            .map(|glyph| (glyph, -shift))
            .chain(down.iter().map(|glyph| (glyph, shift)));
        assert_eq!(arrows.len(), up.len() + down.len());
        for (glyph, (single, shift)) in arrows.iter().zip(moved) {
            assert_eq!((glyph.id, glyph.x), (single.id, single.x));
            assert!(close(glyph.y, single.y + shift));
        }
        assert_eq!(labels[0].x, down_labels[0].x);
        assert_eq!(labels[1].x, up_labels[1].x);
    }
    let formula = Formula::parse("\\xtwoheadrightarrow{abcdef}", Mode::Inline);
    let formula = formula.map_err(|error| error.to_string())?;
    assert_eq!(fonts.layout(&formula, 16.0), Err(Error::Unsupported(0..27)));
    Ok(())
}

#[test]
fn every_prefix_of_the_math_corpus_lays_out_or_is_unsupported() -> Result<(), String> {
    let fonts = fonts()?;
    for line in read("../rork-markdown-math/tests/corpus.txt")?
        .lines()
        .filter(|line| !line.is_empty())
    {
        let (mode, tex) = split(line)?;
        let ends = tex
            .char_indices()
            .map(|(at, _)| at)
            .skip(1)
            .chain([tex.len()]);
        for end in ends {
            let prefix = &tex[..end];
            let Ok(formula) = Formula::parse_open(prefix, mode) else {
                continue;
            };
            match fonts.layout(&formula, 16.0) {
                Ok(layout) => {
                    let finite = [layout.width, layout.height, layout.depth]
                        .into_iter()
                        .chain(layout.glyphs.iter().flat_map(|glyph| [glyph.x, glyph.y]))
                        .chain(
                            layout
                                .rules
                                .iter()
                                .flat_map(|rule| [rule.x, rule.y, rule.width, rule.height]),
                        )
                        .all(f32::is_finite);
                    if !finite {
                        return Err(format!(
                            "{prefix:?} lays out with a length that is not finite"
                        ));
                    }
                }
                Err(Error::Unsupported(range)) if range.end <= end => {}
                Err(error) => return Err(format!("{prefix:?} fails to lay out: {error}")),
            }
        }
    }
    Ok(())
}

#[test]
fn glyphs_do_not_depend_on_the_point_size() -> Result<(), String> {
    let fonts = fonts()?;
    let ids = |formula: &Formula, size: f32| {
        fonts
            .layout(formula, size)
            .map(|layout| {
                layout
                    .glyphs
                    .iter()
                    .map(|glyph| glyph.id)
                    .collect::<Vec<_>>()
            })
            .map_err(|error| error.to_string())
    };
    let list = read("tests/math/formulas.txt")?;
    let lines = list
        .lines()
        .filter(|line| !line.is_empty())
        .chain([SIGN_BOUNDARY, EQUALS_BOUNDARY]);
    for line in lines {
        let (mode, tex) = split(line)?;
        let formula = Formula::parse(tex, mode).map_err(|error| format!("{line}: {error}"))?;
        let expected = ids(&formula, POINT_SIZE)?;
        for size in (8_u8..=32).map(f32::from) {
            if ids(&formula, size)? != expected {
                return Err(format!(
                    "{line} at {size} points takes other glyphs than at {POINT_SIZE}"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn rules_that_a_negative_space_empties_draw_nothing() -> Result<(), String> {
    let fonts = fonts()?;
    for tex in [
        r"\sqrt{\!}",
        r"\frac{\!}{\!}",
        r"\overline{\!}",
        r"\underline{\!}",
    ] {
        let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
        let layout = fonts
            .layout(&formula, 16.0)
            .map_err(|error| error.to_string())?;
        if let Some(rule) = layout.rules.first() {
            return Err(format!("{tex} draws the rule {rule:?}"));
        }
    }
    Ok(())
}

#[test]
fn dashed_rules_start_and_end_with_half_a_dash() -> Result<(), String> {
    let fonts = fonts()?;
    let em = f64::from(POINT_SIZE);
    for (space, dashes) in [
        ("-12mu", &[(0.0, 0.3333)][..]),
        ("-6mu", &[(0.0, 0.2), (0.4667, 0.2)]),
        ("18mu", &[(0.0, 0.2), (0.8, 0.4), (1.8, 0.2)]),
        ("22mu", &[(0.0, 0.2), (0.9111, 0.4), (2.0222, 0.2)]),
    ] {
        let tex = format!(r"\begin{{array}}{{c}} \hdashline \mkern{space} \end{{array}}");
        let formula = Formula::parse(&tex, Mode::Inline).map_err(|error| error.to_string())?;
        let layout = fonts
            .layout(&formula, POINT_SIZE)
            .map_err(|error| error.to_string())?;
        let found: Vec<(f64, f64)> = layout
            .rules
            .iter()
            .map(|rule| (f64::from(rule.x) / em, f64::from(rule.width) / em))
            .collect();
        let close = |ours: f64, theirs: f64| (ours - theirs).abs() < 0.001;
        let matches = found.len() == dashes.len()
            && found
                .iter()
                .zip(dashes)
                .all(|(ours, theirs)| close(ours.0, theirs.0) && close(ours.1, theirs.1));
        if !matches {
            return Err(format!("{tex} draws the dashes {found:?}"));
        }
    }
    let tex = r"\begin{array}{c:c} a & b \end{array}";
    let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
    let layout = fonts
        .layout(&formula, POINT_SIZE)
        .map_err(|error| error.to_string())?;
    let found: Vec<(f64, f64)> = layout
        .rules
        .iter()
        .map(|rule| (f64::from(rule.y) / em, f64::from(rule.height) / em))
        .collect();
    let halves = match found.as_slice() {
        [top, bottom] => {
            (bottom.0 - top.0 - 1.0).abs() < 0.001
                && [top.1, bottom.1]
                    .iter()
                    .all(|height| (height - 0.2).abs() < 0.001)
        }
        _ => false,
    };
    if !halves {
        return Err(format!("{tex} draws the dashes {found:?}"));
    }
    Ok(())
}

#[test]
fn dashes_do_not_depend_on_the_point_size() -> Result<(), String> {
    let fonts = fonts()?;
    for (tex, dashes) in [
        (r"\begin{array}{c} \hdashline \kern3em \end{array}", 6),
        (
            r"\begin{array}{cc} \hdashline \kern0.8em & \kern1.2em \end{array}",
            6,
        ),
        (r"\begin{array}{c} \hdashline \kern2.99903em \end{array}", 6),
        (r"\begin{array}{c} \hdashline \kern259em \end{array}", 326),
    ] {
        let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
        for size in (8_u8..=32).map(f32::from) {
            let layout = fonts
                .layout(&formula, size)
                .map_err(|error| error.to_string())?;
            if layout.rules.len() != dashes {
                return Err(format!(
                    "{tex} at {size} points draws {} dashes",
                    layout.rules.len()
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn the_dashes_of_a_long_rule_stay_apart() -> Result<(), String> {
    let fonts = fonts()?;
    let tex = r"\begin{array}{c} \hdashline \kern11003in \end{array}";
    let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
    let layout = fonts
        .layout(&formula, 16.0)
        .map_err(|error| error.to_string())?;
    for pair in layout.rules.windows(2) {
        if let [before, after] = pair
            && after.x < before.x + before.width
        {
            return Err(format!("{tex} draws {after:?} over {before:?}"));
        }
    }
    Ok(())
}

#[test]
fn hidden_dashes_count_against_the_bound() -> Result<(), String> {
    let fonts = fonts()?;
    let tex = r"\phantom{\begin{array}{c} \hdashline \kern12000in \end{array}}";
    let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
    match fonts.layout(&formula, 16.0) {
        Err(Error::TooLarge) => Ok(()),
        other => Err(format!("{tex} gives {other:?}")),
    }
}

#[test]
fn hidden_delimiters_count_against_the_bound() -> Result<(), String> {
    let fonts = fonts()?;
    let tex = r"\phantom{\overrightarrow{\kern6014.4in}\left(\right)}";
    let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
    match fonts.layout(&formula, 16.0) {
        Err(Error::TooLarge) => Ok(()),
        other => Err(format!("{tex} gives {other:?}")),
    }
}

#[test]
fn empty_groups_count_against_the_bound() -> Result<(), String> {
    let fonts = fonts()?;
    let tex = format!(r"\overrightarrow{{\kern5800in}}{}", "{}".repeat(4000));
    let formula = Formula::parse(&tex, Mode::Inline).map_err(|error| error.to_string())?;
    match fonts.layout(&formula, 16.0) {
        Err(Error::TooLarge) => Ok(()),
        other => Err(format!(
            "4,000 empty groups after a long arrow give {other:?}"
        )),
    }
}

#[test]
fn empty_cells_count_against_the_bound() -> Result<(), String> {
    let fonts = fonts()?;
    let tex = format!(
        r"\begin{{array}}{{{}cccccc}}{}\end{{array}}",
        "|".repeat(64),
        r"&&&&&\\".repeat(1023)
    );
    let formula = Formula::parse(&tex, Mode::Display).map_err(|error| error.to_string())?;
    match fonts.layout(&formula, 16.0) {
        Err(Error::TooLarge) => Ok(()),
        other => Err(format!(
            "1,023 rows of six empty cells after 64 rules give {other:?}"
        )),
    }
}

#[test]
fn vertical_boxes_are_never_narrower_than_nothing() -> Result<(), String> {
    let fonts = fonts()?;
    for (tex, rules) in [
        (r"\boxed{\kern-1em}", 4),
        (r"\begin{gathered}\!\end{gathered}", 0),
    ] {
        let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
        let layout = fonts
            .layout(&formula, 16.0)
            .map_err(|error| format!("{tex} gives {error}"))?;
        if layout.width < 0.0 || layout.rules.len() != rules {
            return Err(format!("{tex} gives {layout:?}"));
        }
    }
    Ok(())
}

#[test]
fn a_mark_that_starts_bold_text_takes_the_font_of_its_letter() -> Result<(), String> {
    let fonts = fonts()?;
    let formula = Formula::parse("\\text{e\\textbf{\u{301}x}}", Mode::Inline)
        .map_err(|error| error.to_string())?;
    let layout = fonts
        .layout(&formula, POINT_SIZE)
        .map_err(|error| error.to_string())?;
    let text: Vec<GlyphFont> = layout.glyphs.iter().map(|glyph| glyph.font).collect();
    let regular = GlyphFont::Text(TEXT_FONTS.regular);
    let bold = GlyphFont::Text(TEXT_FONTS.bold);
    if text.split_last().is_some_and(|(last, accented)| {
        *last == bold && !accented.is_empty() && accented.iter().all(|font| *font == regular)
    }) {
        Ok(())
    } else {
        Err(format!("the text takes {text:?}"))
    }
}

#[test]
fn right_to_left_text_keeps_its_glyphs_in_the_order_of_its_styles() -> Result<(), String> {
    let fonts = fonts()?;
    let formula =
        Formula::parse("\\text{א\\textbf{ב}}", Mode::Inline).map_err(|error| error.to_string())?;
    let faces: Vec<FontInstance> = fonts
        .text
        .iter()
        .map(|face| FontInstance::with_point_size(face.font.clone(), POINT_SIZE))
        .collect();
    for (instances, text) in [
        (&faces[..], TEXT_FONTS),
        (&faces[..1], TextFonts::default()),
    ] {
        let layout = fonts
            .math
            .layout(&formula, POINT_SIZE, instances, text, None)
            .map_err(|error| error.to_string())?;
        let order: Vec<(GlyphFont, f32)> = layout
            .glyphs
            .iter()
            .map(|glyph| (glyph.font, glyph.x))
            .collect();
        if !matches!(order[..], [(_, alef), (_, bet)] if bet < alef) {
            return Err(format!("the glyphs of {text:?} are {order:?}"));
        }
    }
    Ok(())
}

#[test]
fn text_keeps_the_box_of_its_ink_whatever_metrics_the_host_gives_its_font() -> Result<(), String> {
    let fonts = fonts()?;
    let regular = fonts.text.first().ok_or("STIX Two Text is missing")?;
    let plain = [FontInstance::with_point_size(regular.font.clone(), 17.0)];
    for ascent in [
        11.425_781_25,
        13.330_078_125,
        16.186_523_437_5,
        20.947_265_625,
        26.66,
    ] {
        let measured = [FontInstance {
            metrics: Some(FontMetrics {
                ascent,
                descent: ascent / 4.0,
                leading: 1.712_890_625,
                ..FontMetrics::default()
            }),
            ..plain[0].clone()
        }];
        for tex in [
            "\\text{gh}",
            "\\scriptstyle\\text{gh}",
            "x^{\\text{jog}}",
            "\\text{Typography}",
        ] {
            let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
            let layout = |instances: &[FontInstance]| {
                fonts
                    .math
                    .layout(&formula, 18.0, instances, TextFonts::default(), None)
                    .map_err(|error| error.to_string())
            };
            let (expected, layout) = (layout(&plain)?, layout(&measured)?);
            if layout != expected {
                return Err(format!("{tex} gives {layout:?} instead of {expected:?}"));
            }
        }
    }
    Ok(())
}

/// Core Text tracks a font such as `.SFUI-Regular` by its `trak` table at each size, so text in a
/// script, which the host never sizes, takes what the table gives at the script's size when the
/// host's tracking is what the table gives at the instance's size, and the host's tracking
/// otherwise. The table here gives 0 units at 14 points, the size of a script at 20 points, and
/// 100 units at 20 points. A table that gives 20 units at 17 points and 0 at 28 gives 18 at 18.1
/// points from 28 points down, as Core Text adds to `.SFDevanagari-Regular` there, and 17 from 17
/// points up. An instance that enlarges small emoji takes the table's tracking at each size once,
/// from a table that here gives 100 units at 14 points and 0 at 20 points.
#[test]
fn text_in_a_script_takes_the_tracking_of_its_size() -> Result<(), String> {
    let fonts = fonts()?;
    let bytes = font_file(TEXT_FILES[0])?;
    let with_trak = |sizes: &[(i32, i16)]| -> Result<Font, String> {
        let mut tracked = tables(&FontRef::new(&bytes).map_err(|error| error.to_string())?);
        tracked.insert(*b"trak", TableData::from_owner(trak(sizes)));
        Font::from_tables(move |tag| tracked.get(&tag).cloned()).map_err(|error| error.to_string())
    };
    let (font, interpolated, emoji) = (
        with_trak(&[(14, 0), (20, 100)])?,
        with_trak(&[(17, 20), (28, 0)])?,
        with_trak(&[(14, 100), (20, 0)])?,
    );
    let advance_in =
        |font: &Font, tex: &str, size: f32, tracking: i32, enlarges_small_emoji: bool| {
            let instances = [FontInstance {
                tracking,
                enlarges_small_emoji,
                ..FontInstance::with_point_size(font.clone(), size)
            }];
            let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
            let layout = fonts
                .math
                .layout(&formula, size, &instances, TextFonts::default(), None)
                .map_err(|error| error.to_string())?;
            layout
                .glyphs
                .iter()
                .find(|glyph| glyph.font == GlyphFont::Text(0))
                .map(|glyph| glyph.advance)
                .ok_or(format!("{tex} has no text"))
        };
    let advance = |tex: &str, tracking: i32| advance_in(&font, tex, 20.0, tracking, false);
    let (text, script) = (r"\text{a}", r"x^{\text{a}}");
    let units = |count: f32, size: f32| count * size / 1000.0;
    let expected = [
        (text, 100, advance(text, 0)? + units(100.0, 20.0)),
        (script, 100, advance(script, 0)?),
        (script, 30, advance(script, 0)? + units(30.0, 14.0)),
    ];
    for (tex, tracking, expected) in expected {
        let advanced = advance(tex, tracking)?;
        if (advanced - expected).abs() > 1e-4 {
            return Err(format!(
                "{tex} with {tracking} units advances {advanced} instead of {expected}"
            ));
        }
    }
    let tracked_script = advance_in(&interpolated, script, 18.1, 18, false)?;
    let expected = advance_in(&interpolated, script, 18.1, 0, false)? + units(20.0, 18.1 * 0.7);
    if (tracked_script - expected).abs() > 1e-4 {
        return Err(format!(
            "{script} at 18.1 points advances {tracked_script} instead of {expected}"
        ));
    }
    let (in_script, at_script_size) = (
        advance_in(&emoji, script, 20.0, 0, true)?,
        advance_in(&emoji, text, 14.0, 0, true)?,
    );
    if (in_script - at_script_size).abs() > 1e-4 {
        return Err(format!(
            "an emoji instance advances {in_script} in a script instead of {at_script_size}"
        ));
    }
    Ok(())
}

/// Returns a `trak` table whose normal track gives the units of each pair at its size in points.
fn trak(sizes: &[(i32, i16)]) -> Vec<u8> {
    let count = u16::try_from(sizes.len()).unwrap_or(0);
    let values = 28 + 4 * count;
    let mut table = [
        &0x0001_0000_u32.to_be_bytes()[..],
        &0_u16.to_be_bytes(),
        &12_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &count.to_be_bytes(),
        &28_u32.to_be_bytes(),
        &0_i32.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &values.to_be_bytes(),
    ]
    .concat();
    table.extend(
        sizes
            .iter()
            .flat_map(|(size, _)| (size << 16).to_be_bytes()),
    );
    table.extend(sizes.iter().flat_map(|(_, units)| units.to_be_bytes()));
    table
}

#[test]
fn text_in_a_script_falls_back_at_the_script_size() -> Result<(), String> {
    let fonts = fonts()?;
    let regular = fonts.text.first().ok_or("STIX Two Text is missing")?;
    let mut provider = LastFont(vec![
        FontInstance::with_point_size(regular.font.clone(), 9.0),
        FontInstance::with_point_size(fonts.math_face.font.clone(), 9.0),
    ]);
    let formula = Formula::parse("x^{\\text{a\u{1D400}}}", Mode::Inline)
        .map_err(|error| error.to_string())?;
    let layout = fonts
        .math
        .layout_with_fallback(
            &formula,
            10.0,
            &mut provider,
            &FallbackCache::new(),
            TextFonts::default(),
            None,
        )
        .map_err(|error| error.to_string())?;
    let text: Vec<(GlyphFont, f32)> = layout
        .glyphs
        .iter()
        .skip(1)
        .map(|glyph| (glyph.font, glyph.point_size))
        .collect();
    let size = 9.0 * 0.7;
    if text == [(GlyphFont::Text(0), size), (GlyphFont::Text(1), size)] {
        Ok(())
    } else {
        Err(format!("the text of the superscript takes {text:?}"))
    }
}

#[test]
fn fallback_never_splits_a_grapheme_cluster() -> Result<(), String> {
    let fonts = fonts()?;
    for (tex, unsupported) in [("Ա\u{301}", Some(0..2)), ("\\operatorname{Ա\u{301}}", None)] {
        let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
        match (fonts.layout(&formula, POINT_SIZE), unsupported) {
            (Err(Error::Unsupported(range)), Some(expected)) if range == expected => {}
            (Ok(_), None) => {}
            (result, _) => return Err(format!("{tex} gives {result:?}")),
        }
    }
    Ok(())
}

#[test]
fn a_mark_that_starts_a_symbol_stays_where_the_font_puts_it() -> Result<(), String> {
    let fonts = fonts()?;
    for tex in ["\u{301}", "\u{344}"] {
        let formula = Formula::parse(tex, Mode::Inline).map_err(|error| error.to_string())?;
        let layout = fonts
            .layout(&formula, POINT_SIZE)
            .map_err(|error| error.to_string())?;
        let origins: Vec<f32> = layout.glyphs.iter().map(|glyph| glyph.x).collect();
        if origins.is_empty() || origins.iter().any(|x| *x != 0.0) {
            return Err(format!("the glyphs of {tex:?} start at {origins:?}"));
        }
    }
    Ok(())
}

#[test]
fn inline_formulas_break_after_bin_and_rel_atoms() -> Result<(), String> {
    let fonts = fonts()?;
    for (tex, mode, starts) in [
        ("a+b=c", Mode::Inline, &[0, 2, 4][..]),
        ("a=-b", Mode::Inline, &[0, 2]),
        ("a\\le=b", Mode::Inline, &[0, 5]),
        ("a=\\,", Mode::Inline, &[0]),
        ("a+b", Mode::Display, &[0]),
        ("a\\pmod{b=c}", Mode::Inline, &[0]),
        ("a=\u{20D2}b", Mode::Inline, &[0]),
        ("x+\\kern-3em y", Mode::Inline, &[0]),
        ("x+\\kern-0.1em y", Mode::Inline, &[0, 2]),
        ("x+y\\kern-3em +z", Mode::Inline, &[0]),
        ("x\\mathrel{\\phantom{=}}\\kern-1em y", Mode::Inline, &[0]),
        ("x={}\\kern-0.8em /\\kern0.4em y", Mode::Inline, &[0]),
        ("x={\\kern-0.8em /\\kern0.6em}y", Mode::Inline, &[0]),
        ("x=\\quad{}\\kern-1em y", Mode::Inline, &[0, 2]),
        ("x=y\\kern-1em", Mode::Inline, &[0]),
        (
            "\\scriptstyle 1+2+3+4+5",
            Mode::Inline,
            &[0, 15, 17, 19, 21],
        ),
    ] {
        let formula = Formula::parse(tex, mode).map_err(|error| error.to_string())?;
        let layout = fonts
            .layout(&formula, POINT_SIZE)
            .map_err(|error| error.to_string())?;
        let found: Vec<usize> = layout
            .pieces
            .iter()
            .map(|piece| piece.source_start)
            .collect();
        let bounds: Vec<(usize, usize)> = layout
            .pieces
            .iter()
            .map(|piece| (piece.glyphs.start, piece.glyphs.end))
            .collect();
        let contiguous = bounds.first().is_some_and(|first| first.0 == 0)
            && bounds.windows(2).all(|pair| pair[0].1 == pair[1].0)
            && bounds
                .last()
                .is_some_and(|last| last.1 == layout.glyphs.len());
        let ends_at_width = layout.pieces.last().is_some_and(|last| {
            let unclamped = layout.pieces.len() == 1 || last.left <= layout.width;
            unclamped && (last.right - layout.width.max(last.left)).abs() < 1e-4
        });
        if found != starts || !contiguous || !ends_at_width {
            return Err(format!("{tex} breaks into {:?}", layout.pieces));
        }
    }
    Ok(())
}
