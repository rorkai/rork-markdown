//! Line layout, which breaks the text of a paragraph into lines at a width and writes the lines
//! as the line groups of the paragraph's display list.
//!
//! [`Typesetter::lay_out`] analyzes the text and shapes each stretch of it that has one style run,
//! one script and one bidi level. Adjacent style runs with the same font and style count as one run
//! here, so splitting a run changes no glyphs. It then breaks the shaped text into lines greedily.
//! A line holds the text up to the last break opportunity at which its content fits the width,
//! which content does up to a thousandth of a point past the width, as in TextKit.
//! Whitespace at the end of a line does not count toward the width and hangs past the line's end,
//! as in TextKit. That covers a no-break space, the invisible characters that rule L1 below treats
//! as whitespace and the invisible directional marks. A figure space and a narrow no-break space
//! hang only on a line that ends at a break opportunity, right after a no-break space or at the end
//! of the text, as in TextKit 2.
//! On a line that starts and ends at a mandatory break, where the start and the end of the text
//! count as such breaks, they hang like a space, and elsewhere only when nothing but spaces
//! follows them. A tab counts, and so does a control character or a
//! noncharacter such as U+001B or U+FFFF, which draws a glyph here. A grapheme cluster hangs only
//! when all of its characters do. A line that breaks right after a soft hyphen draws it as the
//! hyphen U+2010, or as a hyphen-minus when the font lacks that, and counts it toward the width,
//! as TextKit 2 does. Anywhere else a soft hyphen stays invisible. When no opportunity fits, the
//! line ends right after the last no-break space that fits, as in TextKit 2. When no such space
//! fits either, it breaks between grapheme clusters, and it always holds at least one cluster.
//! That break can pass a soft hyphen whose hyphen alone keeps the line from fitting, and the soft
//! hyphen then stays invisible, as in TextKit 2. When the line fits up to such a soft hyphen in the
//! word that it breaks, it ends right after the last no-break space that fits only when that space
//! comes before the soft hyphen. Otherwise it breaks between grapheme clusters, and the spaces at
//! its end count toward the width that it has to fit, though its content still ends before them.
//! The line still ends right after that no-break space when the search checked more than 32
//! possible line ends for each byte of the line that such a break gives. Only text whose content
//! grows without growing wider gets there, as with glyphs of no advance or a large negative
//! kerning, and the bound keeps the time of the layout linear in the length of the text.
//!
//! The layout also does what TextKit 2's push-out does under the standard line break strategy,
//! which the renderer sets. A line that starts the text or follows a character that ends a line
//! ends one break opportunity earlier when the text after it, up to the next such character, is a
//! single word of at most 10 UTF-16 code units, so that the word does not stand alone on the next
//! line. The line keeps its end when it ends at a soft hyphen drawn as a hyphen, or when the widths
//! of the two lines it would leave are too far apart. A line that follows another line never moves
//! a word, so the last line of a paragraph of three lines can still hold one word. The opportunity
//! that push-out ends a line at can lie before a tab that ends the line, even when the tab's stop
//! fits. To compare the widths of the lines, push-out measures them with the tab stops of a line
//! that starts at the left edge of the width, whatever the indents, as TextKit 2 does.
//!
//! The text is shaped once as a whole, leaving out each character that ends a line, such as a line
//! feed or a form feed, which has no glyph, as it has no width in TextKit. A line can end where
//! HarfRust marks a break unsafe, or inside a shaped cluster such as a ligature. The text on each
//! side of such a break is then shaped again on its own, so that each line holds the glyphs of its
//! own text. A line that breaks a word between shaped clusters, where no break opportunity lies,
//! keeps the whole text's glyphs on each side instead, as TextKit 2 does, unless the line starts
//! inside a cluster. To find where a line ends, only the text at its unsafe ends is shaped again, and the
//! whole text's glyphs measure the rest. That text reaches to the nearest shaped cluster boundary
//! where both sets of glyphs allow them to join, as HarfRust's flags for unsafe concatenation tell,
//! but at most 16 shaped clusters away. When no such boundary lies that close, the measured width
//! is only an estimate, and shaping the whole line again checks it. The search for where a line
//! ends checks only some of the estimates, so a line can end before a later break opportunity that
//! would fit once shaped again. The checks of estimates that measured as fitting and of those that
//! measured too wide each cover no more than 32 times the length of the text up to the furthest
//! line end that the search has measured, so the limit does not depend on the text after it. The
//! ends right after no-break spaces have two such limits of their own, and the checks of whether
//! only the hyphen at a soft hyphen keeps a line from fitting have one more, so that neither takes
//! the checks of the break opportunities. Past its limit an estimate counts as too wide, so a long
//! line in text whose glyphs seldom join, such as capitals that kern with every neighbor, can end
//! early. A check of a line that ends at a soft hyphen can shape it three times, once to place a
//! tab after it and with and without the hyphen. The search also stops after 16 possible line ends
//! in a row whose content is too wide, and it stops checking the ends after no-break spaces after
//! 16 such ends in a row. A line can end inside a shaped cluster only at one of the cluster's first
//! 16 grapheme cluster boundaries. These bounds keep the time linear in the length of the text.
//! HarfRust marks no break unsafe across more than 255 glyphs, so a change that shaping a line
//! again makes there can make the line overflow the width.
//!
//! Each line is reordered on its own by rules L1 and L2 of UAX #9. Rule L1 gives the line's
//! paragraph level to the whitespace at the end of the line and to each segment or paragraph
//! separator, such as a tab, with the whitespace before it. Explicit formatting characters and
//! boundary neutrals count as whitespace here, as UAX #9 asks of an analysis that keeps them, and a
//! grapheme cluster counts as whitespace only when all of its characters do. Every other character
//! that hangs, such as a no-break space, takes the paragraph level too, so all of the whitespace
//! that hangs lies at the line's visual end. A soft hyphen that a line draws as a hyphen keeps its
//! own level instead, so that the hyphen stays with the word before it, as in TextKit 2. A line of
//! a left-to-right paragraph starts its content at the left edge of its box, and a line of a
//! right-to-left paragraph ends its content at the right edge of its box, so the whitespace that
//! hangs can lie past an edge. When a line's box has no end, as at an infinite width without a
//! positive tail indent, the line starts its content at the left edge of its box.
//!
//! When the paragraph style leaves the direction natural, TextKit 2 takes a paragraph's direction
//! from its text before the first U+0085 alone, and when that text runs right to left, it takes the
//! direction of the text after each U+0085 from that text alone. A right-to-left mark that starts
//! a line follows those directions, but the layout still reorders and aligns every line by the
//! direction of its whole paragraph.
//!
//! The indents of the paragraph style give each line a box inside the width, as in TextKit 2. The
//! first line of a paragraph starts at the first-line head indent and every other line at the head
//! indent, where a negative indent counts as 0. A paragraph starts the text and follows each line
//! feed, carriage return and U+2029, so the line after U+2028, U+0085 or a form feed takes the head
//! indent. A positive tail indent ends each line that far from the edge that the head indents start
//! from, and any other tail indent ends it that far before the opposite edge, but never past it.
//! The indents start from the right edge when the style makes the paragraph right to left, and from
//! the left edge otherwise, also when the text makes the paragraph right to left. When the box
//! would hold no width, it ends at the opposite edge instead. When the head indent reaches that
//! edge too, the box of a paragraph that the style makes right to left covers the width, and the
//! box of any other paragraph starts at the right edge and is as wide as the width. TextKit 2
//! differs for a paragraph whose text makes it right to left when that paragraph has a single line
//! that does not fill its box, which it moves further right. It ends a four-letter Hebrew word in
//! the 17-point system font 263.23 points from the left edge of a width of 100 points with head
//! indents of 120, on macOS 27.0.1 (2026-12-18), where the layout ends it at the right edge of the
//! box. The empty line after a last paragraph that holds nothing but a line end of one character
//! lies at the left edge of the width whatever the indents and the direction. With an infinite
//! width, a box ends at infinity unless a positive tail indent ends it. A paragraph that the style
//! makes right to left then has no right edge to start from, and TextKit 2 puts its text at
//! infinity. The layout starts its box at the left edge instead, or as far from it as a negative
//! tail indent reaches, and makes it as wide as the box of a left-to-right paragraph.
//!
//! A line box holds the largest ascent of the fonts of its text above the baseline. Below the
//! baseline it holds the largest sum of a font's descent and its leading. A negative leading counts
//! as 0, and so does a largest ascent, descent or sum below 0. A font instance with
//! [`FontInstance::metrics`] adds those metrics as they are. On the iOS 26.5 and 27.2 simulators,
//! TextKit 2 stacks lines this way with the unrounded ascender, descender and leading that UIKit
//! gives each font that the text's attributes name (2026-12-20). It counts a font that fallback
//! picks only once the attributes name it, as `fixAttributes(in:)` makes them do. It differs for
//! a font whose leading is negative, though. Under a minimum line height of the font's
//! `lineHeight` it ignores the leading as the layout does, but without a minimum it moves the
//! lines after the first up by it.
//!
//! An instance without metrics takes them from its font's tables. Its ascent and its descent come
//! from the font's `hhea` table, where Core Text reads them, each rounded to a whole point, and its
//! leading is the table's line gap. A font without a readable `hhea` table takes the values from
//! its `OS/2` table, then from the box around its glyphs, and otherwise rises one em above the
//! baseline. Each value in points is u × ((s / e) × |d|), computed in `f64` with that grouping as
//! Core Text computes it, where u is the value in font units, s the point size, e the units per em
//! and d the d of the font's matrix. The point size and d are first read as the shortest decimals
//! that round to their `f32` values. TextKit 2 on macOS 27.0.1 rounds the result, so an ascender of
//! 750 units in a font of 1,000 units per em rounds to 13 at 18 points, because the product falls
//! just below 13.5. It stacks lines this way for most fonts there, but it gives some fonts more
//! height, such as Helvetica and Times. Core Text also enlarges the ascent and descent of the
//! `AppleColorEmoji` face below 24 points, and from 28 points it sizes that font 0.0001 point
//! larger, so an ascent of 28.5 points rounds up. The layout does neither. It does draw and advance
//! the emoji of an instance whose `enlarges_small_emoji` is set as Core Text does, as
//! `docs/TextEngine.md` says.
//!
//! When the largest ascent and the largest descent of a line add up to less than the paragraph's
//! minimum line height, the line grows by the difference above the glyphs and keeps the rest of its
//! space below the baseline. In STIX Two Text at 20 points, with 15 points above the baseline, a
//! descent of 5 and a line gap of 5, a line is 30 points high under a minimum of 25.
//!
//! A line that holds more than the characters that end it takes no metrics from their fonts, as in
//! TextKit 2. Text that ends with a line end ends with an empty line. A line feed, a carriage
//! return and U+2029 end a paragraph as well as a line, while a form feed, U+0085 and U+2028 end
//! only a line. The empty line has the direction of the paragraph before it. It starts at the right
//! edge of its box when the paragraph style makes the paragraph right to left and at the left edge
//! of its box otherwise, as in TextKit 2. As in TextKit 2 too, the empty line takes the metrics of
//! the font of the character before the line end when all of these hold, and those of the line
//! end's own font otherwise.
//!
//! - The text's last paragraph fits on one line.
//! - The paragraph holds at most 512 characters before its line end, in one font and text style.
//! - That font is at least 8 points high after its matrix scales it vertically, with the sign of
//!   the matrix's d, so a font flipped upside down never qualifies, although its line is as high
//!   as the unflipped font's. A 16-point font halved vertically qualifies, and a 7.99-point font
//!   does not.
//! - The font maps each of those characters, apart from U+00AD and the control characters, or a
//!   stand-in for it. A format 4 symbol subtable has to list the stand-in under the code that Core
//!   Text reads for the character, which lies 0xF000 higher for a character up to U+00FF. So the
//!   space at 0xF020 stands in for U+00A0, while U+002D stands in for U+2010 only at 0x002D, and
//!   Wingdings, which lists it at 0xF02D, gives U+2010 no font for the empty line.
//! - None of them is a tab, a mark or an unassigned code point.
//! - None of them lies above U+FFFF.
//! - None of them lies from U+0590 to U+1CFF or from U+A4D0 to U+ABFF unless it is punctuation or
//!   a symbol. These ranges hold Hebrew, Arabic and Thai letters, among others.
//! - None of them is in one of these ranges.
//!   - U+2000 to U+200F
//!   - U+202A to U+202F
//!   - U+205F to U+206F
//!   - U+3000
//!   - U+D780 to U+F8FF, which holds the last Hangul syllables, the Hangul Jamo Extended-B block
//!     and the private use area
//!   - U+FEFF
//!   - U+FFF9 to U+FFFB
//! - The paragraph style sets no minimum line height and does not make the paragraph right to
//!   left.
//! - The line end is not a carriage return and line feed pair.
//!
//! The rules for characters hold for each of the 44,380 characters tried alone before a line
//! feed in another size on 2026-12-17, in 13 fonts that include Arial, Arial Unicode MS, Apple
//! Symbols and the system font.
//!
//! TextKit 2 also takes the line end's font in these cases, which the layout does not reproduce.
//!
//! - A character before the line end is drawn as more than one glyph, as the system font draws
//!   U+0132 and U+FB01.
//! - The font attaches a glyph to the one before it, as Arial attaches the glyph of U+02DE to that
//!   of `a`.
//! - The text is underlined or struck through, which a text style does not tell the layout.
//!
//! The line of a paragraph that holds nothing but a line end of one character starts right at the
//! bottom of the line before it and holds the line spacing at its own bottom instead, so the lines
//! after it stay where they would be. A carriage return and line feed pair is two characters, so
//! its paragraph is laid out as any other. When the last paragraph is such a paragraph, the empty
//! line after it takes no metrics from a font and ignores the paragraph's minimum line height and
//! line spacing. It is 14 points high with its baseline 11 points below its top, starts 14 points
//! below the top of the line before it, which it can overlap, and starts at the left edge in either
//! direction while keeping the paragraph's direction. TextKit 2 does both on macOS 27.0.1
//! (2026-12-18). The iOS 26.5 and 27.2 simulators make that empty line 13.8 points high with its
//! baseline 11.04 points below its top, and they leave the ascent and descent of Arial unrounded
//! too. TextKit 2 does not end a line at U+000B, which ends a line here, so the layout adds no
//! empty line after it and counts its font in the line's metrics.
//!
//! The ink of a line covers the outlines and images of its glyphs where the font places them,
//! taken as the box around each glyph's bounds once the font's matrix transforms them, except
//! that a bitmap's bounds stay as they are, because `CTFontDrawGlyphs` draws a bitmap at the
//! font's size without the matrix. A glyph that its font draws from an `SVG ` document covers the
//! font's bounding box instead, because the layout does not measure SVG artwork. A glyph that its
//! font draws from a bitmap also covers the font's ascent and descent, because Core Text can draw
//! the bitmap elsewhere than the font places it, as it draws Apple Color Emoji 0.125 em lower. A
//! line whose ink would reach more than 1/64 point above the bottom of the ink of the lines
//! before it grows by whole points above its glyphs until its ink reaches at most 1/64 point into
//! theirs. That 1/64 point covers the rounding of ink positions, so ink that would just meet the
//! ink above after whole points does not grow the line by one point more.
//!
//! [`Typesetter::lay_out`] gives every character the font of its style run, so a character that
//! the font lacks shapes to the missing glyph. [`Typesetter::lay_out_with_fallback`] gives a
//! grapheme cluster that the font of its run cannot show a font that the platform picks, as
//! TextKit's font fixing does.
//!
//! A tab moves the pen to a tab stop of the paragraph style, measured from the start of the line in
//! the paragraph's direction. As in TextKit 2, it takes the first stop in the style's order that
//! lies past the pen, so a stop after one that lies further on is never taken. When negative
//! advances move the pen back before a stop that an earlier tab took, a later tab takes that stop
//! again, as TextKit 2 does with a font whose kerning gives text a negative advance, observed on
//! macOS 27.0.1 (2026-12-18). A stop lies at its location less the distance from the left edge of
//! the width to the left edge of the line's box, measured from the start of the line. In a
//! left-to-right paragraph, each stop so lies at its location from the left edge of the width. In a
//! right-to-left paragraph whose box starts 20 points from the left edge, a stop at 30 lies 10
//! points from the start of the line, which is its right edge. Past the style's stops, more stops
//! follow every default tab interval, counted from the last stop in the style's order or from 0
//! without one, and they align as natural alignment does. As in TextKit 2, a line breaks before a
//! tab whose stop lies past the width of its box, so without an interval a tab past the last stop
//! starts the next line even at an infinite width. A tab that starts a line without a stop past it
//! stays on that line and moves the pen by nothing, where TextKit 2 lays out none of the text from
//! that tab on. A line places at most 256 tabs, and it breaks before the next one in the same way,
//! which TextKit 2 does not do. Before any other tab, a line breaks only where UAX #14 lets it, and
//! after a tab it breaks as the text analysis describes.
//!
//! The tabs at the end of a line can hang past the width, together with the whitespace around them,
//! the figure space and the narrow no-break space included. They hang only in TextKit 2's check of
//! whether a line holds the rest of its paragraph, which a later paragraph describes, so only on a
//! line that starts the text or follows a character that ends a line, and that also ends the text
//! or at such a character. The content before those tabs still has to end within the width itself,
//! without the thousandth of a point that content can otherwise reach past it. Every other line,
//! and such a line once that check fails, has to fit its tabs, so after a soft break such tabs move
//! to a line of their own unless their stop fits, as in TextKit 2.
//!
//! In a right-to-left paragraph, TextKit 2 ends the text between a tab whose stop aligns left and
//! the next tab, or the end of the line, at the stop when it fits between the tab and the stop with
//! room to spare. Otherwise that text starts at the stop, as it always does after a tab whose stop
//! has natural alignment. The whitespace that hangs at the end of the line counts toward the text
//! after the last tab with the advances that the whole text's glyphs give it, even where the line's
//! own glyphs differ.
//!
//! TextKit 2 checks whether a line with tabs fits in two steps. First, it places the tabs where it
//! draws them. In a right-to-left paragraph, the text after the line's last tab then runs on past
//! the line, as far as the text from the start of the line fits the width while tabs advance by
//! nothing, which matters when the stop of that tab aligns left. A line that does not fit that way
//! gets a second check only when it starts the text or follows a character that ends a line, and
//! also ends the text or at such a character. In that check, the line fits when its content reaches
//! no further than the width with each tab stop measured from the left edge of the width rather
//! than of its box, and without the thousandth of a point that content can otherwise reach past the
//! width, as observed on macOS 27.0.1 (2026-12-18). In a right-to-left paragraph, that second step
//! also counts all of the text after the line's last tab, whitespace included. A tab past the last
//! stop where the line draws it still ends the line. Either way, the line can keep a tab whose stop
//! lies past the width, and its content can come out wider than the width or reach past its box
//! once its tabs move to their stops. The layout takes the second step before it looks for any
//! other end of such a line, so a line that fits that way holds all of that text however many
//! shorter ends do not fit.
//!
//! Unlike the whitespace that hangs, the tabs and whitespace at the end of a line's content count
//! toward the width of the line, but only as far as the end of the line's box. On a left-to-right
//! line, such a tab or whitespace that no other content follows in visual order still moves the pen
//! on past the box, as far as a finite width of the paragraph, so that a tab reaches its stop
//! there, as TextKit 2 selects it. Where rule L2 of UAX #9 puts other content after it, it moves
//! the pen no further than the end of the box, so that content stays where it is. On a line that
//! holds a formula, all of them do. A line that ends before a tab past the last stop draws no
//! hyphen at a soft hyphen. The layout does all of this the same way. It differs from TextKit 2
//! where TextKit 2 measures a tab by the advance of its glyph, which the layout never does.
//! TextKit 2 lays out a line that draws a hyphen at a soft hyphen again without tab stops, so that
//! its tabs advance by their glyphs. It also ends a line before a tab past the last stop whenever
//! the text before that tab fits the width with every tab at the advance of its glyph, and lets
//! that line run past the width. The layout keeps the tab stops on the first line and breaks the
//! second where its tabs fit. On a line that follows a line separator and whose box starts past the
//! left edge of the width, TextKit 2 also keeps a tab that no stop lies past, at a place that
//! observations on macOS 27.0.1 (2026-12-18) do not explain. The layout ends the line before that
//! tab, as TextKit 2 does on the first line of a paragraph.
//!
//! An inline formula, which [`InlineFormula`] describes, is a left-to-right isolate. The analysis
//! keeps its U+2066 and U+2069 and reads every character between them as a neutral one, so the
//! isolate characters take the level that the text around them gives and the content takes the
//! level inside the isolate. Formulas side by side therefore keep the order of the text around
//! them, as two words do. The content has no word boundary and no tab, and it has a grapheme
//! boundary only where a line can break inside the formula. Font fallback never looks inside it.
//! The formula is one item that the layout does not shape. Each of its pieces stands for a glyph
//! whose advance is the piece's width and the space before it, so the search for a line's end
//! measures pieces as it measures text.
//!
//! A display formula, which [`DisplayFormula`] describes, is a paragraph of its own whose text is
//! the formula's content without isolates. The layout reads that text as the content of an inline
//! formula that fills the paragraph, so the analysis and the measurement of its one piece are
//! those of an inline formula. Only the place of its line differs. The paragraph's direction gives
//! the start edge of an open formula, because its content holds no strong character, and a closed
//! one is centered, as TeX centers a display. The formula's tag joins its piece at the right edge
//! of the line, where amsmath puts it.
//!
//! Every behavior of TextKit and Core Text that this module describes is that of macOS 27.0.1,
//! observed on 2026-12-16, except the behaviors under a font matrix, the grouping and rounding of
//! line metrics and the size of Apple Color Emoji from 28 points. `docs/TextEngineMeasurements.md`
//! records those for macOS 27.0.1 and the iOS 27.2 simulator on 2026-12-17. The empty line after a
//! line end, the minimum line height, the tolerance of the width and the default tab stops were
//! observed on macOS 27.0.1 on 2026-12-17. The indents, the style's tab stops and the default tab
//! interval were observed on macOS 27.0.1 on 2026-12-18, and checked in the system font on the iOS
//! 26.5 and 27.2 simulators the same day. Push-out was observed on macOS 27.0.1 and on the iOS 26.5
//! and 27.2 simulators on 2026-12-17, and it moved the same words on all three.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::{BuildHasherDefault, Hasher};
use std::mem;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use icu_properties::props::{
    BidiClass, DefaultIgnorableCodePoint, GeneralCategory, GeneralCategoryGroup,
};
use icu_properties::{CodePointMapData, CodePointSetData};
use read_fonts::model;
use read_fonts::types::F48Dot16;
use rork_markdown_math::Mode;

use crate::analysis::{Analysis, Analyzer, BreakIterator};
use crate::display_list::{
    FormulaPiece, Glyph, Line, LineGroupContents, MAX_GLYPHS, MAX_LINES, Rectangle, RectangleKind,
    Run, WritingDirection,
};
use crate::fallback::{
    Fallback, FallbackCache, FallbackProvider, FixedFonts, covers, covers_character,
    covers_with_selectors, fits, is_variation_selector, maps,
};
use crate::font::Font;
use crate::math::{FormulaLayout, FormulaRow, FormulaTag};
use crate::shape::{
    self, FontInstance, FontMatrix, LineProperties, SegmentProperties, ShapedGlyph,
    TextBeforeFontRun, decimal, narrow,
};

mod paragraph_layout;

pub use paragraph_layout::ParagraphLayout;

/// A stretch of a paragraph's text that has one font instance and one text style.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct StyleRun {
    /// The run's bytes in the paragraph's text.
    pub range: Range<u32>,
    /// The index of the run's font instance in the fonts that [`Typesetter::lay_out`] takes,
    /// which the run's glyph runs in the display list keep.
    pub font: u16,
    /// The index of the run's text style in the theme, which the run's glyph runs in the display
    /// list keep.
    pub style: u16,
}

/// How the text after a tab lines up at its tab stop, as the alignment of an `NSTextTab` sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TabAlignment {
    /// The text after the tab starts at the stop in a left-to-right paragraph. In a right-to-left
    /// paragraph it ends at the stop when it fits between the tab and the stop with room to
    /// spare, and starts at the stop otherwise, as in TextKit 2.
    Left,
    /// The text after the tab starts at the stop in the paragraph's direction.
    Natural,
}

/// A tab stop, as an `NSTextTab` sets one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabStop {
    /// The stop's location in points, which in a left-to-right paragraph is its distance from the
    /// left edge of the width. The module docs describe where it lies in other paragraphs.
    pub location: f64,
    /// How the text after a tab lines up at the stop.
    pub alignment: TabAlignment,
}

/// TextKit's default tab stops, which align left and lie every 28 points from 28 to 336.
pub const DEFAULT_TAB_STOPS: [TabStop; 12] = [
    left_tab_stop(28.0),
    left_tab_stop(56.0),
    left_tab_stop(84.0),
    left_tab_stop(112.0),
    left_tab_stop(140.0),
    left_tab_stop(168.0),
    left_tab_stop(196.0),
    left_tab_stop(224.0),
    left_tab_stop(252.0),
    left_tab_stop(280.0),
    left_tab_stop(308.0),
    left_tab_stop(336.0),
];

/// Returns a tab stop at `location` that aligns left.
const fn left_tab_stop(location: f64) -> TabStop {
    TabStop {
        location,
        alignment: TabAlignment::Left,
    }
}

/// How the lines of a paragraph fill its width and stack, as an `NSParagraphStyle` sets them in
/// TextKit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParagraphStyle<'a> {
    /// The width in points that lines break to fit, or infinity for none. Lines then wrap only
    /// where a positive tail indent ends their box, and otherwise end only where a line must end,
    /// such as after a line feed, or before a tab that the line cannot place, such as one past the
    /// last tab stop. A width past `f32::MAX`, such as `f64::MAX`, lays out as infinity, because
    /// the display list cannot place a line that reaches it.
    pub width: f64,
    /// The direction of every paragraph of the text, or `None` to give each paragraph the
    /// direction of its first strong character.
    pub direction: Option<WritingDirection>,
    /// The distance in points from the start edge of the width to the start of the first line of
    /// each paragraph, where a negative distance counts as 0. The start edge is the right edge
    /// when `direction` is right to left and the left edge otherwise, also for a paragraph whose
    /// text makes it run right to left. The module docs describe the lines that a paragraph
    /// starts.
    pub first_line_head_indent: f64,
    /// The distance in points from the start edge of the width to the start of every line other
    /// than the first of a paragraph, where a negative distance counts as 0.
    pub head_indent: f64,
    /// Where each line ends, in points. A positive value is the distance from the start edge of
    /// the width, and any other value is the distance back from the opposite edge, so -10 ends
    /// each line 10 points before it. Lines break to fit before that edge. The module docs
    /// describe the box of a line that the indents leave no room for, which can reach past the
    /// width, and a tab can move text past the edge too.
    pub tail_indent: f64,
    /// The tab stops. A tab moves to the first of them in this order that lies past the text
    /// before it by at least a thousandth of a point, as in TextKit 2, which does not sort them.
    /// When `default_tab_interval` is more than 0, the last of them only has to lie past the text
    /// by more than `f32::EPSILON` points. A line places at most 256 tabs and breaks before the
    /// next, which TextKit 2 does not do.
    pub tab_stops: &'a [TabStop],
    /// The distance in points between the tab stops that follow the last of `tab_stops`, which
    /// align as [`TabAlignment::Natural`] does, or 0 for no more stops. When it is more than 0, a
    /// tab takes these stops, and the last of `tab_stops` too, when they lie past the text before
    /// it by more than `f32::EPSILON` points, as in TextKit 2.
    pub default_tab_interval: f64,
    /// The least height of a line box without the space below its largest descent, in points.
    /// The empty line after a last paragraph that holds nothing but a line end of one character
    /// ignores it, as the module docs describe.
    pub minimum_line_height: f64,
    /// The space in points between the bottom of one line box and the top of the next. The line
    /// box of a paragraph that holds nothing but a line end of one character holds the space
    /// before it at its bottom instead, and the empty line after such a last paragraph ignores
    /// it, as the module docs describe.
    pub line_spacing: f64,
    /// The paragraph's language as a BCP 47 tag, such as `"en"` or `"zh-Hans"`, or `None` when it
    /// is not known. Fallback gives it to the [`FallbackProvider`], and shaping does not use it.
    pub language: Option<&'a str>,
}

impl Default for ParagraphStyle<'_> {
    /// Returns a style with an infinite width, no indents and TextKit's default tab stops with no
    /// interval after them. It has no minimum line height, no line spacing and no language, and it
    /// leaves the direction natural, so each paragraph takes the direction of its first strong
    /// character.
    fn default() -> Self {
        Self {
            width: f64::INFINITY,
            direction: None,
            first_line_head_indent: 0.0,
            head_indent: 0.0,
            tail_indent: 0.0,
            tab_stops: &DEFAULT_TAB_STOPS,
            default_tab_interval: 0.0,
            minimum_line_height: 0.0,
            line_spacing: 0.0,
            language: None,
        }
    }
}

/// An inline formula of a paragraph, which the math module typeset and the paragraph's lines hold
/// as the formula's pieces.
///
/// A line can break between two pieces, after a bin or rel atom, as [`FormulaLayout::pieces`]
/// tells. The line breaks before the formula rather than inside it unless the formula is wider
/// than a line that starts with it. The space between two pieces drops out where a line breaks
/// between them, as TeX discards glue after a break, and belongs to the box of the piece after it
/// where they share a line, so the formula's boxes leave no gap there. Each line grows to the
/// height and depth of its pieces, rounded up to whole points. A piece wider than its line takes a
/// line of its own, which starts at the left edge of the line's box in either direction, and
/// scrolls sideways there, so the line's content edges stay inside its box.
#[derive(Clone, Debug)]
pub struct InlineFormula<'a> {
    /// The formula's bytes in the text, which start with U+2066 and end after U+2069, or at the
    /// end of the text while the formula is open. A formula with nothing between them lays out as
    /// text and has no pieces.
    pub range: Range<u32>,
    /// Whether the formula's closing delimiter has arrived, so that `range` ends with the U+2069
    /// that closes the isolate. An open formula ends the text, and its source can end with a
    /// U+2069 of its own.
    pub closed: bool,
    /// The formula's identity, which is the offset of its opening delimiter in the reply's
    /// source, in UTF-16 code units, and which its pieces in the display list keep.
    pub identity: u32,
    /// The formula typeset from the text between U+2066 and U+2069, whose source offsets count
    /// from the end of U+2066.
    pub layout: &'a FormulaLayout,
    /// The index in the fonts of the instance that draws each glyph of `layout`, at the glyph's
    /// point size.
    pub glyph_fonts: &'a [u16],
    /// The index of the text style of the formula's glyphs in the theme.
    pub style: u16,
    /// The index of the text style of the glyphs that show source which could not be typeset.
    pub error_style: u16,
    /// The index of the color role of the formula's rules in the theme.
    pub rule_color: u16,
}

/// A display formula, which the math module typeset and which is a paragraph of its own.
///
/// The paragraph's text is the formula's content, which can span several lines of source, and
/// the formula lies on one line as one piece, which never breaks. Once the formula closes, the
/// line is centered in its box. While it is open, the line starts at the start edge of its box,
/// so the formula keeps that edge as it grows rather than moving by half of each append. A
/// formula wider than the line's box starts at the box's left edge in either direction and
/// scrolls sideways there, as a piece wider than its line does in [`InlineFormula`].
///
/// The formula's tags lie in its piece at the right edge of the line's box, each beside its row or
/// below it, as [`FormulaRow`] describes. In a closed formula, a row that centers by itself moves
/// left by half its tag when the room beside the row is less than four times the tag's width, and
/// the rows of an `align` move left together when one of them ends within its tag's width of the
/// tag, as amsmath moves them. An open formula in a right-to-left paragraph ends before a tag
/// beside it and the tag's separation. On a line of infinite width, the tags follow the formula at
/// twice their separation.
#[derive(Clone, Debug)]
pub struct DisplayFormula<'a> {
    /// Whether the formula's closing delimiter has arrived.
    pub closed: bool,
    /// The formula's identity, which is the offset of its opening delimiter in the reply's
    /// source, in UTF-16 code units, and which its piece in the display list keeps.
    pub identity: u32,
    /// The formula typeset from the paragraph's text in display style, as one piece.
    pub layout: &'a FormulaLayout,
    /// The index in the fonts of the instance that draws each glyph of `layout`, at the glyph's
    /// point size.
    pub glyph_fonts: &'a [u16],
    /// The index of the text style of the formula's glyphs in the theme.
    pub style: u16,
    /// The index of the text style of the glyphs that show source which could not be typeset.
    pub error_style: u16,
    /// The index of the color role of the formula's rules in the theme.
    pub rule_color: u16,
}

/// Why a paragraph cannot be laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The text is 4 GiB or longer, so a 32-bit byte offset cannot reach all of it.
    TextTooLong,
    /// The style runs do not cover the text in order without gaps, a run is empty or does not end
    /// on a character boundary, or a run names a font that the fonts do not hold.
    InvalidRuns,
    /// The width is negative or not a number, an indent or the location of a tab stop is not
    /// finite, or the default tab interval, the minimum line height or the line spacing is
    /// negative or not finite.
    InvalidStyle,
    /// A font instance's point size is negative or not finite, or a position or an advance in
    /// the layout is not finite, which a large point size or a large value in the style can
    /// cause.
    InvalidPointSize,
    /// A font instance's matrix is one that [`FontMatrix::is_supported`] rejects.
    InvalidMatrix,
    /// A font instance that a grapheme cluster takes has metrics that
    /// [`FontMetrics::is_finite`](shape::FontMetrics::is_finite) rejects.
    InvalidMetrics,
    /// HarfRust could not shape the text with one of the fonts, as for
    /// [`shape::Error::Shaping`].
    Shaping,
    /// The inline formulas are out of order or overlap, one does not start with U+2066 on a
    /// character boundary of the text or lies across two style runs, or one does not match its
    /// layout, as a glyph without a font or a piece that starts outside the formula's text does,
    /// or a layout holds a position, an advance or a size that is not finite. A display formula
    /// fails the same way when its text lies across two style runs, its layout does not match it,
    /// or its layout has more than one piece.
    InvalidFormulas,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TextTooLong => "the text is 4 GiB or longer",
            Self::InvalidRuns => {
                "the style runs do not cover the text on character boundaries, or name a missing \
                 font"
            }
            Self::InvalidStyle => {
                "the width is negative or not a number, an indent or tab stop is not finite, or \
                 the tab interval, a line height or the spacing is negative or not finite"
            }
            Self::InvalidPointSize => {
                "a point size is negative or not finite, or a position in the layout is not finite"
            }
            Self::InvalidMatrix => "shaping does not support one of the fonts' matrices",
            Self::InvalidMetrics => "the metrics of one of the fonts are not finite",
            Self::Shaping => "the text could not be shaped with one of the fonts",
            Self::InvalidFormulas => {
                "the formulas overlap, split a style run or do not match their layouts"
            }
        })
    }
}

impl std::error::Error for Error {}

/// Lays out paragraphs into display lists, keeping its memory from one paragraph to the next.
///
/// # Examples
///
/// A font with only a character map gives each glyph half an em, so at 10 points each character
/// of `"ab cd"` is 5 points wide. At a width of 12 points, the line breaks after the space.
///
/// ```
/// use rork_markdown_layout::font::{Font, TableData};
/// use rork_markdown_layout::shape::FontInstance;
/// use rork_markdown_layout::typesetter::{ParagraphStyle, StyleRun, Typesetter};
///
/// let cmap = TableData::from_owner(vec![0_u8, 0, 0, 0]);
/// let font = Font::from_tables(move |tag| (&tag == b"cmap").then(|| cmap.clone()))?;
/// let fonts = [FontInstance::with_point_size(font, 10.0)];
/// let runs = [StyleRun { range: 0..5, font: 0, style: 0 }];
/// let style = ParagraphStyle { width: 12.0, ..ParagraphStyle::default() };
/// let mut line_groups = Vec::new();
/// Typesetter::new().lay_out("ab cd", &runs, &[], &fonts, &style, &mut line_groups)?;
/// let lines = &line_groups[0].lines;
/// assert_eq!(lines.len(), 2);
/// assert_eq!((lines[0].text_start, lines[0].text_length), (0, 3));
/// assert_eq!((lines[0].left, lines[0].right), (0.0, 10.0));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Default)]
pub struct Typesetter {
    analyzer: Analyzer,
    analysis: Analysis,
    content_ends: Vec<(u32, u32)>,
    items: Vec<Item>,
    line_end_marks: Vec<(u32, u32)>,
    glyphs: Vec<ShapedGlyph>,
    boundaries: Vec<Boundary>,
    endable: Vec<usize>,
    end_widths: BTreeMap<(u32, u32), EndWidth>,
    window: Option<StartWindow>,
    window_glyphs: Vec<ShapedGlyph>,
    window_widths: Vec<(u32, Advance)>,
    candidates: Vec<(LineEnd, Measured)>,
    space_candidates: Vec<(LineEnd, Measured)>,
    checked: u64,
    too_wide_checked: u64,
    space_checked: u64,
    space_too_wide_checked: u64,
    soft_hyphen_checked: u64,
    measured_to: u32,
    line_checks: u64,
    lowest_ink: f64,
    edge_glyphs: Vec<ShapedGlyph>,
    hyphens: Vec<Option<Vec<ShapedGlyph>>>,
    portions: Vec<Portion>,
    reshaped: Vec<ShapedGlyph>,
    separators: Vec<Range<u32>>,
    segments: Vec<Segment>,
    order: Vec<usize>,
    after_content: Vec<bool>,
    visual_clusters: Vec<usize>,
    clusters: Vec<(u32, usize)>,
    staged_runs: Vec<StagedRun>,
    staged_glyphs: Vec<StagedGlyph>,
    utf16: Vec<u32>,
    line_start: u32,
    glyph_info: HashMap<u32, GlyphInfo, BuildHasherDefault<GlyphKeyHasher>>,
    tabs: Vec<u32>,
    no_break_space_ends: Vec<(u32, [u32; 2])>,
    same_content_ends: Vec<usize>,
    hidden_before_tabs: Vec<u32>,
    tab_stops: Vec<TabStop>,
    tab_stop_maxima: Vec<f64>,
    tab_interval: f64,
    advances_back: bool,
    indents: Indents,
    tab_cuts: Vec<u32>,
    tab_before: Vec<Advance>,
    tab_pen_fields: Vec<Advance>,
    tab_pen_advances: Vec<f64>,
    tab_fields: Vec<Advance>,
    tab_widths: Vec<f64>,
    tab_advances: Vec<(u32, f64)>,
    next_mandatory: u32,
    next_hanging: u32,
    suffix: Suffix,
    following: Option<Following>,
    runs: Vec<StyleRun>,
    refits: Vec<(Range<u32>, u16)>,
    formulas: Formulas,
    formula_breaks: Vec<u32>,
    formula_glyphs: Vec<usize>,
    staged_pieces: Vec<StagedPiece>,
    staged_rules: Vec<StagedRule>,
    /// The x from the left edge of the line's box where the staged line of a display formula with
    /// a tag starts, which [`place_rows`] gives, or `None` when the line's alignment places the
    /// line.
    staged_origin: Option<f64>,
    /// Whether lines take the metrics of every font from its tables and leave out
    /// [`FontInstance::metrics`]. The text of a formula does, because the formula measures it by
    /// its ink, and the rounding of ink positions around a baseline that falls between whole
    /// points would change the formula's box.
    pub(crate) table_metrics: bool,
    /// The furthest offset that laying out the current line has read, which [`Self::read`]
    /// records.
    reach: AtomicU32,
    /// Whether [`Self::write_lines`] records the state that each line starts from in
    /// [`Self::line_states`], as a [`ParagraphLayout`] needs it.
    records_lines: bool,
    /// The state that each line of the last layout started from, when [`Self::records_lines`]
    /// holds. The last entry is where [`Self::write_lines`] starts again when it lays out a
    /// changed paragraph.
    line_states: Vec<LineState>,
}

impl Typesetter {
    /// Creates a typesetter with empty buffers, which then grow to fit the longest paragraph that
    /// it lays out.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Gives the typesetter the platform's break iterator, in place of any earlier one, or takes
    /// it away with `None`. Later layouts break lines inside text such as Thai where it tells, and
    /// without one such text breaks only as the [`analysis`](crate::analysis) module describes.
    pub fn set_break_iterator(&mut self, break_iterator: Option<Arc<dyn BreakIterator>>) {
        self.analyzer.set_break_iterator(break_iterator);
    }

    /// Lays out a paragraph and replaces what `line_groups` held with its display list.
    ///
    /// `runs` gives each byte of `text` its font instance and text style, and each run's font is
    /// an index into `fonts`. A run that ends inside a grapheme cluster ends at the cluster's end
    /// instead, so the cluster takes the font and the style of its first character, and a run that
    /// this leaves without text drops out. A host can find clusters by another rule, as Swift's
    /// `Character` ends one inside the Balinese conjunct U+1B13 U+1B44 U+1B31, which the layout
    /// keeps whole (iOS 27.2 simulator, 2026-12-20).
    /// `formulas` gives the inline formulas in the order of the text, which
    /// [`InlineFormula`] describes. `style` sets the width and how the lines stack. Lines stack
    /// from y = 0, and each one starts `style.line_spacing` below the bottom of the line before.
    /// Empty text has no lines. When the last character of `text` ends a line, such as a line
    /// feed, an empty line follows it, as in TextKit 2. U+000B ends a line inside the text, but a
    /// final U+000B adds no empty line, because TextKit 2 ends no line at U+000B. The line of a
    /// paragraph that holds nothing but a line end of one character holds the line spacing
    /// before it at its bottom instead. When the last paragraph is such a paragraph, the empty
    /// line after it is 14 points high and starts 14 points below the top of the line before it,
    /// whatever the minimum line height and line spacing, as the module docs describe. That
    /// empty line can overlap the line before it, but no line ever starts above the one before
    /// it.
    ///
    /// Each line group holds at most 32 lines and 4,096 glyphs, and a line with more glyphs
    /// continues into the next line groups. The text ranges of its entries together cover the
    /// line's text, including text without glyphs, and no two of them overlap, except that a shaped
    /// cluster with more than 4,096 glyphs splits across line groups whose entries share its text.
    /// Such a cluster is a grapheme cluster with that many marks, or a ligature or another cluster
    /// that shaping formed across grapheme clusters. A glyph run ends where its glyphs change
    /// between color and outline glyphs, which can happen inside a grapheme cluster, and before it
    /// would hold more than 65,535 UTF-16 code units. A single shaped cluster longer than that
    /// does not split into more runs for its length. The text range of each of its runs holds the
    /// cluster's first 65,535 code units or fewer, and ends between grapheme clusters, or between
    /// characters when no grapheme cluster ends within them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TextTooLong`] when `text` is 4 GiB or longer, [`Error::InvalidRuns`] when
    /// `runs` leave a gap, end inside a character or name a missing font, and
    /// [`Error::InvalidStyle`] when a value in `style` cannot be laid out. Returns
    /// [`Error::InvalidPointSize`] when a point size is negative or not finite, or a position or an
    /// advance in the layout is not finite, [`Error::InvalidMatrix`] when shaping does not support
    /// a font's matrix, [`Error::InvalidMetrics`] when a font has metrics that are not finite, and
    /// [`Error::Shaping`] when a font instance cannot shape the text, as [`shape::shape`]
    /// describes. Returns [`Error::InvalidFormulas`] when `formulas` do not fit the text or their
    /// layouts. `line_groups` is empty after an error.
    pub fn lay_out(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        formulas: &[InlineFormula<'_>],
        fonts: &[FontInstance],
        style: &ParagraphStyle<'_>,
        line_groups: &mut Vec<LineGroupContents>,
    ) -> Result<(), Error> {
        let mut fonts = FixedFonts(fonts);
        let mut fallback = Fallback {
            provider: &mut fonts,
            cache: None,
            language: style.language,
        };
        let formulas = (formulas, Mode::Inline);
        self.lay_out_runs(text, runs, formulas, &mut fallback, style, line_groups)
    }

    /// Lays out a paragraph as [`Self::lay_out`] does, but gives each grapheme cluster that the
    /// font of its style run cannot show a font that `provider` picks.
    ///
    /// The fonts are those that `provider` holds. Clusters take their fonts in order, as TextKit's
    /// font fixing gives them, and the [`fallback`](crate::fallback) module defines when a font
    /// covers a cluster or fits its presentation, and what more a font that a cluster keeps
    /// needs. A cluster keeps the font of its run when that font covers it. Otherwise it keeps the
    /// font of the cluster before it when all of these hold.
    ///
    /// - Both clusters have the same font in their runs.
    /// - The run's font has no glyph for the cluster's first character.
    /// - The cluster holds no variation selector, and the earlier cluster does not end with one.
    /// - The earlier cluster took a fallback font that covers this one.
    ///
    /// Otherwise the cluster takes the font for it on its own, which `cache` keeps for the run's
    /// font, `style.language` and the cluster's text, unless the cluster is longer than 64 bytes.
    /// That font is the first of these that exists. Finding it asks the provider for its pick at
    /// most once, so a cluster that `cache` does not keep asks again each time the layout needs
    /// its font.
    ///
    /// 1. For a cluster with a variation selector other than U+FE0E and U+FE0F after its first
    ///    character, which the run's font does not cover with each of its selectors, the first
    ///    font among the first 256 of the run font's cascade list that covers it with each such
    ///    selector, as the [`fallback`](crate::fallback) module defines.
    /// 2. For such a cluster, the run's font, when it covers the cluster apart from those
    ///    selectors.
    /// 3. The font that the provider picks, when it covers the whole cluster or is a last-resort
    ///    font.
    /// 4. The first font that covers the cluster among the first 256 of the run font's cascade
    ///    list.
    /// 5. The font that the provider picked in the third step, although it does not cover the
    ///    whole cluster.
    /// 6. The run's font.
    ///
    /// After shaping, a cluster whose glyphs hold the missing glyph, glyph 0, or do not fit its
    /// presentation takes the font for it on its own, and keeps it whatever its glyphs in that
    /// font are. When that changes a font, the other clusters take their fonts again by the rules
    /// above, so that a cluster keeps a font from the cluster before it only when that cluster
    /// ends up with it, and the text is shaped and checked again. When that check finds more such
    /// clusters, only they take the fonts for them on their own, and the text is shaped a third
    /// and last time, so the work stays linear in the length of the text. The glyph runs of the
    /// display list name the fonts that the clusters took, and a line box holds the metrics of
    /// those fonts.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::lay_out`], for the fonts that the clusters took. A point size
    /// that is negative or not finite in the font of a run returns [`Error::InvalidPointSize`]
    /// even when every cluster of the run takes another font.
    #[expect(
        clippy::too_many_arguments,
        reason = "the text, runs, formulas, provider, cache and style are separate inputs"
    )]
    pub fn lay_out_with_fallback(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        formulas: &[InlineFormula<'_>],
        provider: &mut dyn FallbackProvider,
        cache: &FallbackCache,
        style: &ParagraphStyle<'_>,
        line_groups: &mut Vec<LineGroupContents>,
    ) -> Result<(), Error> {
        let mut fallback = Fallback {
            provider,
            cache: Some(cache),
            language: style.language,
        };
        let formulas = (formulas, Mode::Inline);
        self.lay_out_runs(text, runs, formulas, &mut fallback, style, line_groups)
    }

    /// Lays out a paragraph that holds nothing but a display formula, which [`DisplayFormula`]
    /// describes, and replaces what `line_groups` held with its display list.
    ///
    /// `text` is the formula's content, and `runs` give it the font instance whose metrics the
    /// line box holds and its text style, as in [`Self::lay_out`]. The line box grows to the
    /// height and depth of the formula, rounded up to whole points. Empty text has no lines and
    /// no piece, as for a formula whose content has not arrived.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::lay_out`], and [`Error::InvalidFormulas`] when the text lies
    /// across two style runs or `formula` does not match its layout.
    pub fn lay_out_display(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        formula: &DisplayFormula<'_>,
        fonts: &[FontInstance],
        style: &ParagraphStyle<'_>,
        line_groups: &mut Vec<LineGroupContents>,
    ) -> Result<(), Error> {
        let whole = InlineFormula {
            range: 0..u32::try_from(text.len()).unwrap_or(u32::MAX),
            closed: formula.closed,
            identity: formula.identity,
            layout: formula.layout,
            glyph_fonts: formula.glyph_fonts,
            style: formula.style,
            error_style: formula.error_style,
            rule_color: formula.rule_color,
        };
        let formulas = if text.is_empty() {
            &[]
        } else {
            std::slice::from_ref(&whole)
        };
        let mut fonts = FixedFonts(fonts);
        let mut fallback = Fallback {
            provider: &mut fonts,
            cache: None,
            language: style.language,
        };
        let formulas = (formulas, Mode::Display);
        self.lay_out_runs(text, runs, formulas, &mut fallback, style, line_groups)
    }

    /// Lays out a paragraph with the fonts of `fallback`, and empties `line_groups` after an
    /// error. The formulas lie among the paragraph's text when their mode is
    /// [`Mode::Inline`], and one formula is the whole paragraph when it is [`Mode::Display`].
    pub(crate) fn lay_out_runs(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        (formulas, mode): (&[InlineFormula<'_>], Mode),
        fallback: &mut Fallback<'_>,
        style: &ParagraphStyle<'_>,
        line_groups: &mut Vec<LineGroupContents>,
    ) -> Result<(), Error> {
        line_groups.clear();
        let mut taken = mem::take(&mut self.runs);
        let mut layout_text = mem::take(&mut self.formulas.layout_text);
        let fonts = fallback.provider.fonts().len();
        let laid_out = self
            .formulas
            .hold(text, runs, (formulas, mode), fonts, &mut layout_text)
            .and_then(|held| {
                let text = if held { layout_text.as_str() } else { text };
                self.lay_out_lines(
                    text,
                    (runs, &mut taken),
                    formulas,
                    fallback,
                    style,
                    line_groups,
                )
            });
        self.formulas.layout_text = layout_text;
        self.runs = taken;
        self.release_tab_stops();
        if laid_out.is_err() {
            line_groups.clear();
        }
        laid_out
    }

    /// Gives each grapheme cluster of `text` that two of `runs` share the font and style of its
    /// first character, by moving each run's end to the end of its last cluster, and drops the
    /// runs left empty.
    ///
    /// `runs` cover `text` in order without gaps.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TextTooLong`] when `text` is 4 GiB or longer.
    pub(crate) fn align_runs_to_clusters(
        &mut self,
        text: &str,
        runs: &mut Vec<StyleRun>,
    ) -> Result<(), Error> {
        let length = u32::try_from(text.len()).map_err(|_| Error::TextTooLong)?;
        self.analyzer
            .analyze(text, None, &mut self.analysis)
            .map_err(|_| Error::TextTooLong)?;
        end_runs_with_clusters(runs, &self.analysis, length);
        Ok(())
    }

    /// Drops the copies of the paragraph style's tab stops when they hold more than
    /// [`MAX_LINE_TABS`] stops, so that a typesetter kept for reuse holds a few kilobytes for them
    /// at most, whatever the number of stops it laid out with.
    fn release_tab_stops(&mut self) {
        if self.tab_stops.capacity() > MAX_LINE_TABS {
            self.tab_stops = Vec::new();
            self.tab_stop_maxima = Vec::new();
        }
    }

    /// Records where the paragraph's tabs lie and where the invisible characters right before each
    /// one start, and the tab stops, the default tab interval and the indents of `style`.
    fn set_tabs_and_indents(&mut self, text: &str, style: &ParagraphStyle<'_>) {
        self.tabs.clear();
        self.hidden_before_tabs.clear();
        for (tab, _) in text.match_indices('\t') {
            let hidden = text[..tab]
                .char_indices()
                .rev()
                .take_while(|&(_, character)| hangs_invisibly(character))
                .last()
                .map_or(tab, |(hidden, _)| hidden);
            self.tabs.push(offset_of(tab));
            self.hidden_before_tabs.push(offset_of(hidden));
        }
        self.tab_stops.clear();
        self.tab_stops.extend_from_slice(style.tab_stops);
        self.tab_stop_maxima.clear();
        self.tab_stop_maxima.extend(style.tab_stops.iter().scan(
            f64::NEG_INFINITY,
            |largest, stop| {
                *largest = largest.max(stop.location);
                Some(*largest)
            },
        ));
        self.tab_interval = style.default_tab_interval;
        self.indents = Indents::new(style);
    }

    /// Takes each formula that [`Self::formulas`] holds as one word and one grapheme cluster at
    /// the bidi level of its content in the analysis, which is a left-to-right isolate, except
    /// that a line can start at each of its pieces when the formula is wider than a line that
    /// starts with it.
    fn hold_formulas_in_analysis(&mut self, text: &str) {
        if self.formulas.held.is_empty() {
            return;
        }
        self.formula_breaks.clear();
        for index in 0..self.formulas.held.len() {
            let formula = &self.formulas.held[index];
            if !fits_width(formula.width, self.frame(text, formula.range.start).width) {
                let pieces = &self.formulas.pieces[formula.pieces.clone()];
                let starts = pieces.iter().skip(1).map(|piece| piece.range.start);
                self.formula_breaks.extend(starts);
            }
            let level = self.level_at(formula.content.start);
            self.formulas.held[index].level = level + level % 2;
        }
        let ranges = self
            .formulas
            .held
            .iter()
            .map(|formula| formula.range.clone());
        self.analysis.hold_formulas(ranges, &self.formula_breaks);
    }

    /// Returns the bidi level that the analysis resolved for the character at `offset`.
    fn level_at(&self, offset: u32) -> u8 {
        let runs = self.analysis.level_runs();
        runs.get(runs.partition_point(|run| run.range.end <= offset))
            .map_or(0, |run| run.level)
    }

    /// Lays out a paragraph whose style runs are `given`, after writing to `runs` the runs with
    /// the fonts that its grapheme clusters take. `text` holds a stand-in character for each
    /// character of a formula that [`Self::formulas`] holds, as [`Formulas::hold`] writes it.
    fn lay_out_lines(
        &mut self,
        text: &str,
        (given, runs): (&[StyleRun], &mut Vec<StyleRun>),
        formulas: &[InlineFormula<'_>],
        fallback: &mut Fallback<'_>,
        style: &ParagraphStyle<'_>,
        line_groups: &mut Vec<LineGroupContents>,
    ) -> Result<(), Error> {
        let length = check_input(text, given, fallback.provider.fonts(), style)?;
        let analyzed = if self.formulas.held.is_empty() {
            text
        } else {
            self.formulas.analysis_text.as_str()
        };
        self.analyzer
            .analyze(analyzed, style.direction, &mut self.analysis)
            .map_err(|_| Error::TextTooLong)?;
        let given = &*runs_ending_with_clusters(given, &self.analysis, length);
        self.set_tabs_and_indents(text, style);
        self.hold_formulas_in_analysis(text);
        self.find_no_break_space_ends(text);
        self.find_content_ends(text, length);
        self.glyph_info.clear();
        runs.clear();
        if fallback.cache.is_some() {
            self.fall_back(text, given, &[], runs, fallback);
        } else {
            runs.extend_from_slice(given);
        }
        self.itemize(
            text,
            runs,
            fallback.provider.fonts(),
            style.direction.is_none(),
            length,
        );
        self.shape_items(text, fallback.provider.fonts(), length)?;
        self.refits.clear();
        let refitted = fallback.cache.is_some() && self.refit(text, given, 0, fallback);
        if refitted {
            runs.clear();
            self.fall_back(text, given, &self.refits, runs, fallback);
            self.itemize(
                text,
                runs,
                fallback.provider.fonts(),
                style.direction.is_none(),
                length,
            );
            self.shape_items(text, fallback.provider.fonts(), length)?;
            if self.refit(text, given, 0, fallback) {
                give_fixed_fonts(runs, &self.refits);
                self.itemize(
                    text,
                    runs,
                    fallback.provider.fonts(),
                    style.direction.is_none(),
                    length,
                );
                self.shape_items(text, fallback.provider.fonts(), length)?;
            }
        } else {
            self.refits.clear();
        }
        let fonts = fallback.provider.fonts();
        let runs: &[StyleRun] = runs;
        check_metrics(runs, fonts)?;
        self.advances_back = self.glyphs.iter().any(|glyph| glyph.x_advance < 0.0);
        self.find_endable(text);
        self.end_widths.clear();
        self.next_mandatory = 0;
        self.following = None;
        self.checked = 0;
        self.too_wide_checked = 0;
        self.space_checked = 0;
        self.space_too_wide_checked = 0;
        self.soft_hyphen_checked = 0;
        self.measured_to = 0;
        self.lowest_ink = f64::NEG_INFINITY;
        self.window = None;
        self.hyphens.clear();
        self.hyphens.resize(fonts.len(), None);
        self.line_states.clear();
        let mut writer = Writer {
            groups: line_groups,
            text_start: 0,
            held_before: Vec::new(),
        };
        self.write_lines(text, runs, (fonts, formulas), style, &mut writer)
    }

    /// Breaks the shaped paragraph in `text` into lines, stacks them as the module docs describe
    /// and writes them, followed by the empty line that a final line end adds.
    fn write_lines(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        (fonts, formulas): (&[FontInstance], &[InlineFormula<'_>]),
        style: &ParagraphStyle,
        writer: &mut Writer<'_>,
    ) -> Result<(), Error> {
        let length = offset_of(text.len());
        let spacing = style.line_spacing;
        let LineState {
            mut start,
            mut top,
            mut bottom,
            mut last_top,
            mut last_line,
            ..
        } = match self.line_states.pop() {
            Some(state) => self.restore(state, writer),
            None => LineState::default(),
        };
        while start < length {
            if self.records_lines {
                let state = self.line_state(start, (top, bottom, last_top, last_line), writer);
                self.line_states.push(state);
            }
            self.reach.store(start, Ordering::Relaxed);
            let width = self.frame(text, start).width;
            let (end, hyphenated) = self.line_end(text, fonts, width, start, length)?;
            let metrics = metrics_range(text, start..end);
            let (line_top, height) = if start > 0 && holds_empty_paragraph(text, start..end) {
                (bottom, LineHeight::EmptyParagraph(metrics))
            } else {
                (top, LineHeight::Fonts(metrics))
            };
            let line = (start..end, hyphenated, height);
            let (line_bottom, content) =
                self.write_line(text, runs, (fonts, formulas), style, line, line_top, writer)?;
            last_line = (start, fits_width(content, width));
            last_top = line_top;
            bottom = line_bottom;
            top = line_bottom + spacing;
            if self.records_lines {
                let read_to = self.read_end(text, self.reach.load(Ordering::Relaxed).max(end));
                if let Some(state) = self.line_states.last_mut() {
                    state.read_to = read_to;
                }
            }
            start = end;
        }
        if text.chars().next_back().is_some_and(adds_empty_line) {
            let (top, height) = if holds_empty_paragraph(text, last_start(text)..length) {
                (
                    last_top + f64::from(EMPTY_PARAGRAPH_LINE_HEIGHT),
                    LineHeight::AfterEmptyParagraph,
                )
            } else {
                let font_before =
                    self.empty_line_takes_font_before(text, runs, fonts, style, last_line);
                (
                    top,
                    LineHeight::Fonts(empty_line_metrics(text, font_before)),
                )
            };
            let line = (length..length, false, height);
            self.write_line(text, runs, (fonts, formulas), style, line, top, writer)?;
        }
        Ok(())
    }

    /// Records that laying out the current line read the text and its layout at `offset`.
    fn read(&self, offset: u32) {
        self.reach.fetch_max(offset, Ordering::Relaxed);
    }

    /// Returns the furthest offset whose text or layout a line could depend on when laying it out
    /// read as far as `read`, as [`context_end`] finds it after the shaped cluster at `read`,
    /// whose glyphs a read there takes.
    fn read_end(&self, text: &str, read: u32) -> u32 {
        if index(read) >= text.len() {
            return u32::MAX;
        }
        let next = self.boundaries[self
            .boundaries
            .partition_point(|boundary| boundary.offset <= read)..]
            .first()
            .map_or(offset_of(text.len()), |boundary| boundary.offset);
        context_end(text, next)
    }

    /// Returns the state that the line from `start` starts from, given where it and the lines
    /// before it lie as [`Self::write_lines`] keeps it, and the line groups that `writer` has
    /// written so far.
    fn line_state(
        &self,
        start: u32,
        (top, bottom, last_top, last_line): (f64, f64, f64, (u32, bool)),
        writer: &Writer<'_>,
    ) -> LineState {
        LineState {
            start,
            read_to: u32::MAX,
            top,
            bottom,
            last_top,
            last_line,
            checked: [
                self.checked,
                self.too_wide_checked,
                self.space_checked,
                self.space_too_wide_checked,
                self.soft_hyphen_checked,
            ],
            measured_to: self.measured_to,
            lowest_ink: self.lowest_ink,
            groups: writer.groups.len(),
            group: writer.groups.last().map_or_default(GroupLengths::of),
            text_start: writer.text_start,
            boundary: self
                .boundaries
                .partition_point(|boundary| boundary.offset < start)
                .checked_sub(1)
                .and_then(|index| self.boundaries.get(index))
                .map_or((0, Advance::default()), |boundary| {
                    (boundary.offset, boundary.advance)
                }),
        }
    }

    /// Brings the line search and `writer` back to `state`, the state that a line of the last
    /// layout started from, and returns it, so that [`Self::write_lines`] lays out the lines from
    /// that line on again.
    fn restore(&mut self, state: LineState, writer: &mut Writer<'_>) -> LineState {
        [
            self.checked,
            self.too_wide_checked,
            self.space_checked,
            self.space_too_wide_checked,
            self.soft_hyphen_checked,
        ] = state.checked;
        self.measured_to = state.measured_to;
        self.lowest_ink = state.lowest_ink;
        writer.groups.truncate(state.groups);
        if let Some(group) = writer.groups.last_mut() {
            state.group.truncate(group);
        }
        writer.text_start = state.text_start;
        state
    }

    /// Records where the content of a line would end if the line ended at each break
    /// opportunity, and then at the end of the text, leaving out the grapheme clusters at its end
    /// that hang there, as [`Self::content_end`] tells. Each record also holds where the content
    /// ends on a line that starts at a mandatory break, which differs at a mandatory break and at
    /// the end of the text. A soft hyphen right before the opportunity counts as content, because
    /// the line draws it as a hyphen. At an opportunity inside a composed character sequence, as
    /// [`Analysis::joins_cluster_before`] tells, the content ends where the sequence does, past the
    /// opportunity, because a line ends there only when the whole sequence fits.
    fn find_content_ends(&mut self, text: &str, length: u32) {
        self.content_ends.clear();
        let opportunities = self.analysis.break_opportunities();
        let record = |offset: u32,
                      (soft, whole): (u32, u32),
                      content_ends: &mut Vec<(u32, u32)>| {
            while let Some(opportunity) = opportunities
                .get(content_ends.len())
                .filter(|opportunity| opportunity.offset <= offset)
            {
                let whole = if opportunity.mandatory { whole } else { soft };
                content_ends.push((soft.min(opportunity.offset), whole.min(opportunity.offset)));
            }
        };
        let (mut content_end, mut spaces_start, mut mandatory_end) = (0, 0, 0);
        let (mut hanging, mut space, mut hanging_at_mandatory) = (true, true, true);
        let mut soft_hyphen = false;
        let mut whole_sequences = 0;
        for (index, character) in text.char_indices() {
            let offset = offset_of(index);
            let opportunity = opportunities
                .get(self.content_ends.len())
                .is_some_and(|opportunity| opportunity.offset == offset);
            if opportunity || self.analysis.is_grapheme_boundary(offset) {
                if !hanging {
                    content_end = offset;
                }
                if !space {
                    spaces_start = offset;
                }
                if !hanging_at_mandatory {
                    mandatory_end = offset;
                }
                let ends = if soft_hyphen {
                    (offset, offset)
                } else {
                    (content_end.min(spaces_start), mandatory_end)
                };
                let sequence_end = !self.analysis.joins_cluster_before(offset);
                if sequence_end {
                    self.content_ends[whole_sequences..].fill((offset, offset));
                }
                record(offset, ends, &mut self.content_ends);
                if sequence_end {
                    whole_sequences = self.content_ends.len();
                }
                (hanging, space, hanging_at_mandatory) = (true, true, true);
                soft_hyphen = true;
            }
            hanging &= hangs(character);
            space &= hangs_as_space(character);
            hanging_at_mandatory &= can_hang(character);
            soft_hyphen &= character == SOFT_HYPHEN;
        }
        if !hanging {
            content_end = length;
        }
        if !space {
            spaces_start = length;
        }
        if !hanging_at_mandatory {
            mandatory_end = length;
        }
        self.content_ends[whole_sequences..].fill((length, length));
        let ends = (content_end.min(spaces_start), mandatory_end);
        record(length, ends, &mut self.content_ends);
        self.content_ends.push(ends);
    }

    /// Records the end of each no-break space that ends a grapheme cluster, with two offsets that
    /// tell where the content of a line from the start of the text to that end would end under
    /// two rules. The first offset leaves out the grapheme clusters at the end that hang by
    /// [`hangs`], and the second those that hang by [`hangs_as_space`]. A line that ends right
    /// after a no-break space leaves out both kinds, so its content ends at the smaller offset,
    /// and the search reads that here without reading the line's text again.
    fn find_no_break_space_ends(&mut self, text: &str) {
        let mut ends = std::mem::take(&mut self.no_break_space_ends);
        ends.clear();
        let (mut content_ends, mut read_to) = ([0; 2], 0);
        for (index, space) in text.match_indices(NO_BREAK_SPACE) {
            let end = offset_of(index + space.len());
            if self.analysis.is_grapheme_boundary(end) {
                self.extend_content_ends(text, read_to..end, &mut content_ends);
                read_to = end;
                ends.push((end, content_ends));
            }
        }
        self.no_break_space_ends = ends;
    }

    /// Writes to `runs` the runs of `given` with the fonts that their grapheme clusters take before
    /// shaping, as [`Self::lay_out_with_fallback`] describes, except that each grapheme cluster
    /// in `fixed` takes the font given with it. `fixed` holds whole grapheme clusters in the order
    /// of the text.
    fn fall_back(
        &self,
        text: &str,
        given: &[StyleRun],
        fixed: &[(Range<u32>, u16)],
        runs: &mut Vec<StyleRun>,
        fallback: &mut Fallback<'_>,
    ) {
        self.fall_back_from(text, given, fixed, (0, None), runs, fallback);
    }

    /// Writes to `runs` the runs that [`Self::fall_back`] writes for the text from `from`, a
    /// grapheme cluster boundary, on. `previous` holds the font of the style run of the cluster
    /// before `from` and the font that the cluster took, or `None` at the start of the text.
    fn fall_back_from(
        &self,
        text: &str,
        given: &[StyleRun],
        fixed: &[(Range<u32>, u16)],
        (from, mut previous): (u32, Option<(u16, u16)>),
        runs: &mut Vec<StyleRun>,
        fallback: &mut Fallback<'_>,
    ) {
        let mut fixed = fixed.iter().peekable();
        while fixed.next_if(|(range, _)| range.start < from).is_some() {}
        let first = given.partition_point(|run| run.range.end <= from);
        for run in &given[first..] {
            let mut start = run.range.start.max(from);
            while start < run.range.end {
                if let Some(formula) = self.formulas.starting_at(start) {
                    let end = self.formulas.held[formula].range.end;
                    push_run(runs, start..end, run.font, run.style);
                    previous = None;
                    start = end;
                    continue;
                }
                if let Some((range, font)) = fixed.next_if(|(range, _)| range.start == start) {
                    push_run(runs, range.clone(), *font, run.style);
                    previous = Some((run.font, *font));
                    start = range.end;
                    continue;
                }
                let limit = fixed
                    .peek()
                    .map_or(run.range.end, |(range, _)| range.start.min(run.range.end))
                    .min(self.formulas.next_start(start, run.range.end));
                let covered =
                    self.covered_ascii_end(text, start, limit, fallback.instance(run.font));
                if covered > start {
                    push_run(runs, start..covered, run.font, run.style);
                    previous = Some((run.font, run.font));
                    start = covered;
                    continue;
                }
                let end = self.next_grapheme_boundary(start, run.range.end);
                let cluster = &text[bytes(&(start..end))];
                let base_font = &fallback.instance(run.font).font;
                let font = if covers_with_selectors(base_font, cluster) {
                    run.font
                } else {
                    let may_keep = cluster.chars().next().is_some_and(|c| !maps(base_font, c))
                        && !cluster.chars().any(is_variation_selector)
                        && !ends_with_selector(text, start);
                    match previous {
                        Some((base, font))
                            if base == run.font
                                && may_keep
                                && covers(&fallback.instance(font).font, cluster) =>
                        {
                            font
                        }
                        _ => fallback.alone(run.font, cluster),
                    }
                };
                previous = Some((run.font, font));
                push_run(runs, start..end, font, run.style);
                start = end;
            }
        }
    }

    /// Returns the end of the grapheme clusters from `start` that hold only ASCII characters that
    /// `instance` covers, before `limit`.
    fn covered_ascii_end(
        &self,
        text: &str,
        start: u32,
        limit: u32,
        instance: &FontInstance,
    ) -> u32 {
        let mut end = start;
        for &byte in &text.as_bytes()[bytes(&(start..limit))] {
            if !byte.is_ascii() || !covers_character(&instance.font, char::from(byte)) {
                break;
            }
            end += 1;
        }
        while end > start && !self.analysis.is_grapheme_boundary(end) {
            end -= 1;
        }
        end
    }

    /// Adds to `self.refits` each grapheme cluster that ends after `from`, that it does not hold
    /// yet and whose glyphs hold the missing glyph or do not fit its presentation, with the font
    /// for it on its own, and returns whether one of them takes a font that it was not shaped in.
    ///
    /// Shaping can split a grapheme cluster, as it keeps a zero width non-joiner in a cluster of
    /// its own, so the glyphs of a grapheme cluster count together.
    fn refit(
        &mut self,
        text: &str,
        given: &[StyleRun],
        from: u32,
        fallback: &mut Fallback<'_>,
    ) -> bool {
        let found = self.refits.len();
        let fonts = fallback.provider.fonts();
        let starts = GraphemeStarts::new(&self.analysis);
        for item in &self.items {
            let instance = &fonts[usize::from(item.font)];
            if item.formula.is_some() || item.range.end <= from {
                continue;
            }
            let right_to_left = is_right_to_left(item.level);
            let (glyphs, first) = glyphs_from(
                &self.glyphs[item.glyphs.clone()],
                from,
                right_to_left,
                &starts,
            );
            let start = first.unwrap_or(item.range.start);
            if !instance.font.has_color_tables()
                && text.as_bytes()[bytes(&(start..item.range.end))].is_ascii()
                && glyphs.iter().all(|glyph| glyph.id != 0)
            {
                continue;
            }
            let shaped_end = line_break_start(text, &item.range);
            let mut clusters = glyphs
                .chunk_by(|a, b| {
                    a.cluster == b.cluster
                        || starts.of(a.cluster.max(b.cluster)) <= a.cluster.min(b.cluster)
                })
                .peekable();
            let mut after = shaped_end;
            while let Some(glyphs) = clusters.next() {
                let start = glyphs
                    .first()
                    .map_or(item.range.start, |glyph| starts.of(glyph.cluster));
                let end = if right_to_left {
                    after
                } else {
                    clusters
                        .peek()
                        .and_then(|next| next.first())
                        .map_or(shaped_end, |glyph| starts.of(glyph.cluster))
                };
                after = start;
                if end <= from {
                    continue;
                }
                let missing = glyphs.iter().any(|glyph| glyph.id == 0);
                let color = instance.font.has_color_tables()
                    && glyphs.iter().any(|glyph| {
                        glyph_info(&mut self.glyph_info, instance, item.font, glyph.id).color
                    });
                if !missing && !color && text.as_bytes()[bytes(&(start..end))].is_ascii() {
                    continue;
                }
                let mut grapheme = start;
                while grapheme < end {
                    let grapheme_end = (grapheme + 1..end)
                        .find(|&offset| self.analysis.is_grapheme_boundary(offset))
                        .unwrap_or(end);
                    let cluster = &text[bytes(&(grapheme..grapheme_end))];
                    let fixed = self.refits[..found]
                        .binary_search_by_key(&grapheme, |(range, _)| range.start)
                        .is_ok();
                    if !fixed && (missing || !fits(color, cluster)) {
                        self.refits.push((grapheme..grapheme_end, item.font));
                    }
                    grapheme = grapheme_end;
                }
            }
        }
        let mut changed = false;
        for (range, font) in &mut self.refits[found..] {
            let base = given[given.partition_point(|run| run.range.end <= range.start)].font;
            let alone = fallback.alone(base, &text[bytes(range)]);
            changed |= alone != *font;
            *font = alone;
        }
        self.refits.sort_unstable_by_key(|(range, _)| range.start);
        self.refits.dedup_by_key(|(range, _)| range.start);
        changed
    }

    /// Splits the text into items, each with one style run, one level run and one script run,
    /// and ends an item at every mandatory break and after every segment or paragraph separator
    /// of UAX #9, such as a tab. Adjacent style runs with the same font and style count as one,
    /// so that a boundary between them changes no glyphs. Shaping then never joins a mark to the
    /// separator before it, which would put the mark in the separator's cluster although a
    /// grapheme cluster ends after the separator. Each item takes the direction of its lines, as
    /// [`Self::line_part`] resolves it for a paragraph whose direction is `natural`.
    fn itemize(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        fonts: &[FontInstance],
        natural: bool,
        length: u32,
    ) {
        self.items.clear();
        self.line_end_marks.clear();
        let levels = self.analysis.level_runs();
        let scripts = self.analysis.script_runs();
        let mut mandatory = self
            .analysis
            .break_opportunities()
            .iter()
            .filter(|opportunity| opportunity.mandatory)
            .map(|opportunity| opportunity.offset)
            .peekable();
        let mut separators = text
            .match_indices(['\t', '\u{0B}', '\u{1C}', '\u{1D}', '\u{1E}', '\u{1F}'])
            .map(|(index, separator)| offset_of(index + separator.len()))
            .peekable();
        let (mut run, mut level, mut script) = (0, 0, 0);
        let (mut start, mut style_end, mut font_end) = (0, 0, 0);
        let (mut style_start, mut font_start) = (0, 0);
        let mut font = Default::default();
        let mut before = TextBeforeFontRun::new();
        let mut part = LinePart::default();
        while start < length {
            while runs.get(run).is_some_and(|run| run.range.end <= start) {
                run += 1;
            }
            while levels.get(level).is_some_and(|run| run.range.end <= start) {
                level += 1;
            }
            while scripts
                .get(script)
                .is_some_and(|run| run.range.end <= start)
            {
                script += 1;
            }
            while mandatory.next_if(|&offset| offset <= start).is_some() {}
            while separators.next_if(|&offset| offset <= start).is_some() {}
            let (Some(style_run), Some(level_run), Some(script_run)) =
                (runs.get(run), levels.get(level), scripts.get(script))
            else {
                break;
            };
            if style_end <= start {
                style_start = start;
                style_end = runs[run..]
                    .iter()
                    .take_while(|next| (next.font, next.style) == (style_run.font, style_run.style))
                    .last()
                    .map_or(length, |last| last.range.end);
            }
            if font_end <= start {
                if start > 0 {
                    before.push_run(
                        &fonts[usize::from(font)].font,
                        &text[index(font_start)..index(start)],
                    );
                }
                font_start = start;
                font = style_run.font;
                font_end = runs[run..]
                    .iter()
                    .take_while(|next| next.font == style_run.font)
                    .last()
                    .map_or(length, |last| last.range.end);
            }
            let formula = self.formulas.starting_at(start);
            let end = match formula {
                Some(formula) => self.formulas.held[formula].range.end,
                None => style_end
                    .min(level_run.range.end)
                    .min(script_run.range.end)
                    .min(mandatory.peek().copied().unwrap_or(length))
                    .min(separators.peek().copied().unwrap_or(length))
                    .min(self.formulas.next_start(start, length)),
            };
            if start >= part.end {
                part = self.line_part(text, start, natural, part);
            }
            let line_end_mark = (formula.is_none()
                && is_right_to_left(level_run.level)
                && part.direction == WritingDirection::RightToLeft)
                .then(|| line_end_mark(&fonts[usize::from(style_run.font)].font, text, start..end))
                .flatten();
            self.line_end_marks.extend(line_end_mark);
            self.items.push(Item {
                range: start..end,
                font: style_run.font,
                font_run_start: font_start,
                font_run_follows_mark: before.ends_with_mark(),
                style: style_run.style,
                style_run_start: style_start,
                level: formula.map_or(level_run.level, |formula| self.formulas.held[formula].level),
                paragraph_direction: part.direction,
                script: script_run.script,
                line_end_mark,
                formula,
                glyphs: 0..0,
            });
            start = end;
        }
    }

    /// Shapes every item, leaving out the characters at its end that end a line, and records the
    /// advance before each shaped cluster and before those characters. The advance counts from
    /// the last mandatory break, which no line crosses, so that the text before it costs a
    /// line's width no precision.
    fn shape_items(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        length: u32,
    ) -> Result<(), Error> {
        self.glyphs.clear();
        self.boundaries.clear();
        self.shape_items_from(text, fonts, length, (0, Advance::default()))?;
        self.find_last_ends(0);
        Ok(())
    }

    /// Shapes the items from the item at `first` on after the glyphs and boundaries of the items
    /// before it, as [`Self::shape_items`] shapes them, given the `advance` before that item, and
    /// leaves the last ends of the new boundaries to [`Self::find_last_ends`].
    fn shape_items_from(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        length: u32,
        (first, mut advance): (usize, Advance),
    ) -> Result<(), Error> {
        for item in &mut self.items[first..] {
            let start = self.glyphs.len();
            if let Some(formula) = item.formula {
                self.formulas
                    .shape(formula, item.range.clone(), false, &mut self.glyphs);
            } else {
                shape_text(
                    &fonts[usize::from(item.font)],
                    text,
                    item.range.clone(),
                    (&item.properties(), &item.line((None, None), false)),
                    &mut self.glyphs,
                )?;
            }
            item.glyphs = start..self.glyphs.len();
            self.boundaries
                .push(Boundary::edge(item.range.start, advance));
            let glyphs = &self.glyphs[item.glyphs.clone()];
            add_cluster_boundaries(&mut self.boundaries, glyphs, item, &mut advance);
            end_item(&mut self.boundaries, text, item, &mut advance);
        }
        self.boundaries.push(Boundary::edge(length, advance));
        Ok(())
    }

    /// Records the last end of each boundary from the one before the boundary at `first` on, as
    /// [`Boundary::last_end`] describes it.
    fn find_last_ends(&mut self, first: usize) {
        for index in first.max(1)..self.boundaries.len() {
            let (start, end) = (
                self.boundaries[index - 1].offset,
                self.boundaries[index].offset,
            );
            self.boundaries[index - 1].last_end = (start + 1..end)
                .filter(|&offset| self.analysis.is_grapheme_boundary(offset))
                .nth(MAX_REACH - 1)
                .unwrap_or(end);
        }
    }

    /// Records for each break opportunity, and for the end of the text after the last one, the
    /// index of the first opportunity at or after it where a line can end, as
    /// [`Self::can_end_at`] tells, and keeps only the ends after no-break spaces where a line can
    /// end. Of the ends after no-break spaces in a row, it keeps only the last, where TextKit 2
    /// ends a line that fits up to any of them, because the spaces before that end hang.
    ///
    /// It then records for each kept end the index after the last of the ends from it on that hold
    /// the same content as it does on a line from the start of the text, which ends at the smaller
    /// of their two offsets. The whole text's glyphs can be cut at each of these ends, as
    /// [`Self::is_safe`] tells, and no line must end at any of them but the first, as
    /// [`Self::must_break`] tells. On a line that starts later, they still hold the same content
    /// unless the line starts inside a grapheme cluster, and their content never shrinks from one
    /// end to the next, so [`Self::check_no_break_space_ends`] finds the last of them whose content
    /// matches the first by halving the range instead of reading each end of a long row of spaces.
    fn find_endable(&mut self, text: &str) {
        let mut endable = std::mem::take(&mut self.endable);
        let opportunities = self.analysis.break_opportunities();
        endable.clear();
        endable.resize(opportunities.len() + 1, opportunities.len());
        for (index, opportunity) in opportunities.iter().enumerate().rev() {
            if self.can_end_at(opportunity.offset) {
                endable[index] = index;
            } else {
                endable[index] = endable[index + 1];
            }
        }
        self.endable = endable;
        let mut ends = std::mem::take(&mut self.no_break_space_ends);
        ends.retain(|&(end, _)| self.can_end_at(end));
        let space = offset_of(NO_BREAK_SPACE.len_utf8());
        let mut kept = 0;
        for index in 0..ends.len() {
            let end = ends[index];
            if ends
                .get(index + 1)
                .is_none_or(|&(next, _)| next - space != end.0)
            {
                ends[kept] = end;
                kept += 1;
            }
        }
        ends.truncate(kept);
        let mut same_content_ends = std::mem::take(&mut self.same_content_ends);
        same_content_ends.clear();
        same_content_ends.resize(ends.len(), ends.len());
        for index in (0..ends.len()).rev() {
            let (end, content_ends) = ends[index];
            let joins = ends.get(index + 1).is_some_and(
                |&(next, [next_content_end, next_spaces_start])| {
                    next_content_end.min(next_spaces_start) == content_ends[0].min(content_ends[1])
                        && self.is_safe(end)
                        && self.is_safe(next)
                        && !self.must_break(text, next)
                },
            );
            same_content_ends[index] = if joins {
                same_content_ends[index + 1]
            } else {
                index + 1
            };
        }
        self.same_content_ends = same_content_ends;
        self.no_break_space_ends = ends;
    }

    /// Returns where the line that starts at `start` ends, and whether it ends at a soft hyphen
    /// that it draws as a hyphen, when the line's box is `width` wide.
    ///
    /// The line ends at the last break opportunity whose content fits, looking no further than
    /// [`MAX_REACH`] opportunities in a row whose content is too wide, as [`Self::check`] counts
    /// them. It skips an opportunity before a tab that UAX #14 does not have when the tab's stop
    /// fits after the line, as [`before_tab`](crate::analysis::BreakOpportunity::before_tab)
    /// tells. When none fits, the line breaks inside the word that ends at the first opportunity
    /// it looked at. A soft hyphen whose hyphen alone keeps the content from fitting does not end
    /// that word, as in TextKit 2. The line's own glyphs tell whether only the hyphen keeps it from
    /// fitting when the whole text's glyphs measured it. A line that breaks inside the word right
    /// after a soft hyphen draws it as a hyphen when the hyphen fits, and a line that holds all of
    /// the word also holds the text that hangs after it. Last, [`Self::push_out`] can end the line
    /// one opportunity earlier, as TextKit 2's push-out does.
    ///
    /// A line that breaks inside that word ends right after the last no-break space in it that
    /// fits, as TextKit 2 ends it before it breaks between grapheme clusters, and the spaces before
    /// that end hang as at a break opportunity. In Arial at 17 points and 60 points wide,
    /// `"aaaa\u{A0}bbbbbbbbbbbb"` ends its first line after the no-break space though a `b` still
    /// fits, as on macOS 27.0.1 (2026-12-18). Other characters that forbid a break there, such as
    /// the figure space and the word joiner, give no such end. The search checks these ends as
    /// candidates in the text's order with the opportunities before the end of that word, as
    /// [`Self::check_no_break_space_ends`] does, so an opportunity that fits always ends the line
    /// past them. When the last of them that fits comes after a soft hyphen whose hyphen alone
    /// keeps the content from fitting, the line breaks between grapheme clusters instead, as
    /// [`Self::cluster_break`] describes, unless the search checked far more candidates than that
    /// line holds, as [`Self::end_after_search`] tells.
    ///
    /// At an infinite width, the line ends at the next break opportunity where a line must end, or
    /// before the first tab on the way that no tab stop lies past. That opportunity stays in
    /// [`Self::next_mandatory`], and where the tabs and whitespace at the end of the content before
    /// it start in [`Self::next_hanging`], so that the lines before it do not search for them
    /// again. At a finite width, when the line fits up to that opportunity with those tabs and
    /// whitespace hanging, as [`Self::hanging_skip`] tells, and the line holds no more tabs up to
    /// that opportunity than [`Self::most_placed_tabs`], the search skips the opportunities among
    /// them, which could only use up the opportunities that the search looks at before it gets
    /// there.
    ///
    /// A line with tabs that starts the text or follows a break where a line must end first checks
    /// whether it fits up to the next such break, as [`Self::tabs_fit`] describes, because that
    /// check measures the tabs differently, so the content that ends at an earlier opportunity can
    /// be too wide when the whole line fits.
    fn line_end(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        width: f64,
        start: u32,
        length: u32,
    ) -> Result<(u32, bool), Error> {
        let opportunities = self.analysis.break_opportunities();
        let first = opportunities.partition_point(|opportunity| opportunity.offset <= start);
        if self.next_mandatory <= start {
            self.next_mandatory = opportunities[first..]
                .iter()
                .find(|opportunity| opportunity.mandatory)
                .map_or(length, |opportunity| opportunity.offset);
            let last = opportunities
                .partition_point(|opportunity| opportunity.offset < self.next_mandatory);
            let (mandatory_end, _) = self.end_at(last, start, length);
            self.next_hanging =
                self.trim_end(text, start, mandatory_end.content_end, is_tab_whitespace);
        }
        let last =
            opportunities.partition_point(|opportunity| opportunity.offset < self.next_mandatory);
        let (mandatory_end, _) = self.end_at(last, start, length);
        let tabs = self.tabs[self.tabs.partition_point(|&tab| tab < start)..]
            .partition_point(|&tab| tab < mandatory_end.content_end);
        if width == f64::INFINITY {
            return self.unbounded_line_end(text, fonts, start, mandatory_end, tabs);
        }
        if tabs > 0
            && self.must_break(text, start)
            && self.fits(
                text,
                fonts,
                start,
                mandatory_end,
                width,
                EndKind::Opportunity,
            )? == (Fit::Fits, true)
        {
            return Ok((mandatory_end.end, false));
        }
        let hanging = if tabs <= self.most_placed_tabs() {
            self.hanging_skip(text, fonts, start, mandatory_end, width)?
        } else {
            None
        };
        self.candidates.clear();
        self.space_candidates.clear();
        self.line_checks = 0;
        let (mut word, mut hyphen_break) = (None, None);
        let mut scan = Scan::default();
        let mut index = first;
        let mut spaces = NoBreakSpaces {
            next: self
                .no_break_space_ends
                .partition_point(|&(end, _)| end <= start),
            partial: self.partial_cluster(text, start),
            scan: Scan::default(),
        };
        loop {
            let (candidate, mandatory) = self.candidate(index, start, length);
            if word.is_none() {
                let ends = (candidate, mandatory_end, hanging);
                self.check_no_break_space_ends(text, fonts, start, ends, width, &mut spaces)?;
            }
            if index < last && hanging.is_some_and(|hanging| candidate.end > hanging) {
                index = last;
                continue;
            }
            if !self.can_end_at(candidate.end) {
                word.get_or_insert(index);
                index = self.endable[index];
                continue;
            }
            if self.ends_before_fitting_tab(text, fonts, start, (index, length), width)? {
                index += 1;
                continue;
            }
            let fit = self.check(
                text,
                fonts,
                start,
                candidate,
                width,
                (EndKind::Opportunity, &mut scan),
            )?;
            spaces.pass(&self.no_break_space_ends, candidate.end);
            if word.is_none()
                && self.hyphen_alone(text, fonts, start, candidate, width, (fit, &mut scan))?
            {
                hyphen_break.get_or_insert(candidate.end);
            } else {
                word.get_or_insert(index);
            }
            if mandatory || scan.ended() {
                break;
            }
            index += 1;
        }
        let fitting = self.fitting_end(text, fonts, start, width)?;
        let found = (fitting, word.unwrap_or(index), hyphen_break);
        self.end_after_search(text, fonts, (start, length), width, found)
    }

    /// Returns the end of the last candidate of the line from `start` that fits `width`, as
    /// [`Self::last_fitting`] finds it among the break opportunities, and then among the ends
    /// right after no-break spaces that lie past the one that it found there, with the kind of
    /// candidate that it is, or `None` when none fits. The line thus ends right after a no-break
    /// space only past the last break opportunity that fits.
    fn fitting_end(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        width: f64,
    ) -> Result<Option<(u32, EndKind)>, Error> {
        let fitting = self.last_fitting(text, fonts, start, width, EndKind::Opportunity)?;
        self.space_candidates
            .retain(|&(space, _)| fitting.is_none_or(|end| space.end > end));
        Ok(self
            .last_fitting(text, fonts, start, width, EndKind::NoBreakSpace)?
            .map(|end| (end, EndKind::NoBreakSpace))
            .or(fitting.map(|end| (end, EndKind::Opportunity))))
    }

    /// Returns where the line from `start` ends at an infinite width, given `mandatory_end`, the
    /// end of the line where it must end, and the number of `tabs` before that end's content
    /// ends. The line ends there, or before the first of those tabs that no tab stop lies past.
    fn unbounded_line_end(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        mandatory_end: LineEnd,
        tabs: usize,
    ) -> Result<(u32, bool), Error> {
        if tabs == 0 {
            return Ok((mandatory_end.end, false));
        }
        let LineEnd { end, content_end } = mandatory_end;
        let plain = self.measure(text, fonts, start, end, content_end)?.width;
        let pen = self.tab_pen(
            text,
            fonts,
            start,
            mandatory_end,
            plain,
            f64::INFINITY,
            TabOrigin::LineBox,
            Glyphs::Measured,
        )?;
        Ok(match pen {
            TabPen::Placed(_) | TabPen::Hanging(_) => (end, false),
            TabPen::Unplaced(tab) => (tab, false),
        })
    }

    /// Returns where the line from `start` ends and whether it ends at a soft hyphen that it draws
    /// as a hyphen, given what the search of [`Self::line_end`] found. That is the end of the last
    /// candidate that fits, as [`Self::fitting_end`] returns it, the index of the break
    /// opportunity that ends the word that the line breaks inside when no break opportunity fits,
    /// and the first soft hyphen whose hyphen alone keeps the line from fitting.
    ///
    /// An end counts as one right after a no-break space when it fits as a candidate of that kind,
    /// as [`Self::fitting_end`] tells. An end that is also a break opportunity before a tab is one
    /// only when the search skipped that opportunity, as [`Self::ends_before_fitting_tab`] told it.
    ///
    /// When the last end after a no-break space that fits comes after such a soft hyphen, the line
    /// breaks between grapheme clusters, unless the search checked more than twice [`MAX_REACH`]
    /// candidates for each byte of the line that this break gives. The line then ends after that
    /// no-break space. Many candidates fit that far past where such a line breaks only when their
    /// content grows without growing wider, as it does with glyphs of no advance or with a large
    /// negative kerning. Without the bound, each of the short lines that such text breaks into
    /// would check them all again, and the layout would take time quadratic in the length of the
    /// text.
    fn end_after_search(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        (start, length): (u32, u32),
        width: f64,
        (fitting, word_index, hyphen_break): (Option<(u32, EndKind)>, usize, Option<u32>),
    ) -> Result<(u32, bool), Error> {
        let after_space = fitting
            .filter(|&(end, kind)| kind == EndKind::NoBreakSpace && end < length)
            .map(|(end, _)| end);
        if let Some((end, _)) = fitting
            && after_space.is_none()
        {
            let hyphenated = self.hyphenates(text, start, end)
                && !self.ends_before_unplaced_tab(text, fonts, start, end, Glyphs::Own)?;
            return self.push_out(text, fonts, (start, length), (end, hyphenated), width);
        }
        let (word, _) = self.candidate(word_index, start, length);
        let mut end = match after_space {
            Some(end) if hyphen_break.is_none_or(|hyphen_break| end < hyphen_break) => end,
            _ => {
                let checks = self.line_checks;
                let spaces_hang = hyphen_break.is_none();
                let broken =
                    self.cluster_break(text, fonts, start, length, word, width, spaces_hang)?;
                after_space
                    .filter(|_| checks > u64::from(broken - start) * 2 * MAX_REACH as u64)
                    .unwrap_or(broken)
            }
        };
        if end == word.end {
            end = self.hanging_end(text, word_index, start, length);
        }
        let hyphenated = self.hyphen_fits(text, fonts, start, end, width)?;
        self.push_out(text, fonts, (start, length), (end, hyphenated), width)
    }

    /// Returns where the line from `start` ends once TextKit 2's push-out has moved a word to
    /// the next line, and whether it ends at a soft hyphen that it draws as a hyphen, given the
    /// end that `chosen` holds when no word moves.
    ///
    /// A word moves only on a line that starts the text or follows a break where a line must end,
    /// and that does not end at a soft hyphen drawn as a hyphen. It moves only when the rest of the
    /// text up to the next such break, which the next line would hold alone, holds a single short
    /// word, as [`Self::holds_one_short_word`] tells. The line then ends at the break opportunity
    /// before its end, where an opportunity before a tab counts only when the tab ends the line, as
    /// in TextKit 2 on macOS 27.0.1 and on the iOS 26.5 and 27.2 simulators (2026-12-18). After a
    /// tab followed by a character that UAX #14 keeps with it, such as U+0301 or U+200F, the line
    /// so ends at the opportunity before that one. The word moves only when the line up to that
    /// opportunity fits `width` with its own glyphs and any hyphen that it draws at a soft hyphen
    /// there, as TextKit 2 checked on macOS 27.0.1 (2026-12-18), and when two bounds on widths
    /// hold. The line up to that opportunity is at least three fifths as wide as the text from that
    /// opportunity to the next break where a line must end. The rest is no wider than the line up
    /// to that opportunity, or wider by less than 24/25 of the square of the width that moves to
    /// the next line, divided by the width of both lines together. The width that moves is that of
    /// the text between the two opportunities as a line of its own, so a tab after it does not
    /// count. Where the rest was wider by exactly that much, as Courier's equal advances allow,
    /// TextKit 2 kept the word on macOS 27.0.1 (2026-12-18).
    ///
    /// That second bound is a fit to measurements in Lucida Grande on macOS 27.0.1, taken on
    /// 2026-12-17 with the moved text up to half as wide as the line it left. It never moved a word
    /// that TextKit 2 kept, and the widest rest it accepted fell short of the widest that TextKit 2
    /// accepted by at most 9 units of an em of 2048. With tab stops other than TextKit's default
    /// ones, TextKit 2 also takes into account where a moved tab stood on the line it left, which
    /// these bounds do not. In Courier New at 10 points on macOS 27.0.1 (2026-12-18), it kept
    /// `abcdef` and a tab on a line 80 points wide with stops at 18 and 46, and moved them with
    /// stops at 18 and 52, where the bounds move both. The widths are those of
    /// [`Self::own_line_advance`]. Nothing checks that the new next line fits, so it can break
    /// again. Measuring the rest reads at most [`PUSH_OUT_UNITS`] UTF-16 code units and
    /// [`Self::most_placed_tabs`] placed tabs, and the fit check measures the shortened line once
    /// more with its own glyphs, so push-out adds work in proportion to the line and the layout
    /// stays linear in the text.
    fn push_out(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        (start, length): (u32, u32),
        chosen: (u32, bool),
        width: f64,
    ) -> Result<(u32, bool), Error> {
        let (end, hyphenated) = chosen;
        if hyphenated || end >= self.next_mandatory || !self.must_break(text, start) {
            return Ok(chosen);
        }
        let opportunities = self.analysis.break_opportunities();
        let Ok(at_end) = opportunities.binary_search_by_key(&end, |opportunity| opportunity.offset)
        else {
            return Ok(chosen);
        };
        let Some(index) = opportunities[..at_end]
            .iter()
            .rposition(|opportunity| !opportunity.before_tab || opportunity.offset + 1 == end)
            .filter(|&index| {
                let earlier = opportunities[index].offset;
                earlier > start && self.can_end_at(earlier)
            })
        else {
            return Ok(chosen);
        };
        let (candidate, _) = self.candidate(index, start, length);
        let earlier = candidate.end;
        let rest_end = line_break_start(text, &(end..self.next_mandatory));
        let holds_one_short_word = self.holds_one_short_word(text, end, rest_end);
        if self.reach.load(Ordering::Relaxed) >= rest_end {
            self.read(self.next_mandatory);
        }
        if !holds_one_short_word {
            return Ok(chosen);
        }
        let widths = (
            self.own_line_advance(start, earlier),
            self.own_line_advance(earlier, rest_end),
            self.own_line_advance(end, rest_end),
            self.own_line_advance(earlier, end),
        );
        let (Some(first), Some(last), Some(rest), Some(moved)) = widths else {
            return Ok(chosen);
        };
        if 3.0 * last > 5.0 * first
            || 25.0 * (rest - first) * (first + last) >= 24.0 * moved * moved
        {
            return Ok(chosen);
        }
        let hyphenated = self.hyphenates(text, start, earlier)
            && !self.ends_before_unplaced_tab(text, fonts, start, earlier, Glyphs::Own)?;
        let hyphen = if hyphenated {
            Some(self.hyphen_width(text, fonts, start, earlier)?)
        } else {
            None
        };
        if !self.fits_own(text, fonts, start, candidate, hyphen, width)? {
            return Ok(chosen);
        }
        Ok((earlier, hyphenated))
    }

    /// Returns whether the text from `start` to `end` holds at most [`PUSH_OUT_UNITS`] UTF-16
    /// code units and one word, as TextKit 2's push-out asks of the word it leaves alone on a
    /// last line.
    ///
    /// TextKit 2 looks for words in that text as if it stood alone, so a word starts at `start`
    /// even where the text before it continues the word, as after ペ in ペン. The word starts with
    /// a letter, a number or a mark in the Basic Multilingual Plane, so a word that starts with a
    /// character such as U+1D423 does not count and a lone U+0301 does, as in TextKit 2 on macOS
    /// 27.0.1 (2026-12-18). Only characters other than letters, numbers and marks, such as
    /// punctuation, whitespace and emoji, can follow it, so the variation selector in ❤️ after
    /// the word makes a second word. The word ends at the next word boundary that the analysis
    /// finds. The analysis carries no dictionary, so
    /// two Han or Hiragana characters count as two words even where TextKit 2 finds one, as in
    /// 日本語, and a run of Katakana counts as one word even where TextKit 2 finds two, as in ンゴ.
    fn holds_one_short_word(&self, text: &str, start: u32, end: u32) -> bool {
        let categories = CodePointMapData::<GeneralCategory>::new();
        let mut units = 0;
        let mut after_word = false;
        for (index, character) in text[bytes(&(start..end))].char_indices() {
            self.read(start + offset_of(index + character.len_utf8()));
            units += character.len_utf16();
            let category = categories.get(character);
            let word_like = GeneralCategoryGroup::Letter.contains(category)
                || GeneralCategoryGroup::Number.contains(category)
                || GeneralCategoryGroup::Mark.contains(category);
            if units > PUSH_OUT_UNITS {
                return false;
            }
            if index == 0 {
                if !word_like || character.len_utf16() > 1 {
                    return false;
                }
                continue;
            }
            after_word |= self.analysis.is_word_boundary(start + offset_of(index));
            if after_word && word_like {
                return false;
            }
        }
        self.read(end);
        start < end
    }

    /// Returns the advance of the text from `start` to `end` laid out as a line of its own, with
    /// the whole text's glyphs and with its tabs at their tab stops as [`tab_advances`] places
    /// them, or `None` when a tab lies past the last tab stop. A shaped cluster that `start` or
    /// `end` falls inside counts as before it, as the space before a mark that starts the next
    /// line belongs to the line that it ends. The tab stops lie as they do on a line that starts
    /// at the left edge of the width, whatever the indents, because TextKit 2 measures the lines
    /// that push-out compares that way.
    fn own_line_advance(&self, start: u32, end: u32) -> Option<f64> {
        let first = self.tabs.partition_point(|&tab| tab < start);
        let count = self.tabs[first..].partition_point(|&tab| tab < end);
        if count > self.most_placed_tabs() {
            return None;
        }
        let mut fields = Vec::with_capacity(count + 1);
        let mut field_start = start;
        for &tab in &self.tabs[first..first + count] {
            fields.push(
                self.content_advance(tab)
                    .minus(self.content_advance(field_start)),
            );
            field_start = tab;
        }
        fields.push(
            self.content_advance(end)
                .minus(self.content_advance(field_start)),
        );
        let right_to_left = self.direction_at(start) == WritingDirection::RightToLeft;
        let mut advances = vec![0.0; count];
        let tabs = LineTabs {
            stops: &self.tab_stops,
            maxima: &self.tab_stop_maxima,
            interval: self.tab_interval,
            origin: 0.0,
            opens_line: false,
        };
        tab_advances(tabs, &fields, 0.0, right_to_left, &mut advances).ok()
    }

    /// Returns the offset past which the search for the end of the line from `start` goes straight
    /// to `mandatory_end`, or `None` for none. That offset is where the tabs and whitespace before
    /// `mandatory_end` start, when the line fits `width` up to there with them hanging, as the
    /// check of whether the line holds the rest of the paragraph places its tabs with
    /// [`TabOrigin::Width`]. Nothing inside them then ends the line further. When the line does
    /// not fit that way, they do not hang, so the search keeps every opportunity among them.
    fn hanging_skip(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        mandatory_end: LineEnd,
        width: f64,
    ) -> Result<Option<u32>, Error> {
        let Some(hanging) = self.hanging_tabs(text, start, mandatory_end) else {
            return Ok(None);
        };
        let LineEnd { end, content_end } = mandatory_end;
        let plain = self.measure(text, fonts, start, end, content_end)?.width;
        let pen = self.tab_pen(
            text,
            fonts,
            start,
            mandatory_end,
            plain,
            width,
            TabOrigin::Width,
            Glyphs::Measured,
        )?;
        Ok(match pen {
            TabPen::Hanging(pen) if pen.abs() <= width => Some(hanging),
            TabPen::Hanging(_) | TabPen::Placed(_) | TabPen::Unplaced(_) => None,
        })
    }

    /// Returns whether the line from `start` ends at the break opportunity at `index` before a
    /// tab whose stop fits `width` after the line, together with the marks that stay with the tab,
    /// as [`Analysis::keeps_with_tab`] tells, where TextKit 2 does not end a line unless UAX #14
    /// lets it. The text is `length` long. The marks are looked for only once the tab fits, which
    /// it does for at most one line before it.
    fn ends_before_fitting_tab(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        (index, length): (usize, u32),
        width: f64,
    ) -> Result<bool, Error> {
        let Some(&opportunity) = self.analysis.break_opportunities().get(index) else {
            return Ok(false);
        };
        if !opportunity.before_tab || width == f64::INFINITY {
            return Ok(false);
        }
        let tab_end = opportunity.offset + 1;
        if !self.fits_through(text, fonts, start, tab_end, width)? {
            return Ok(false);
        }
        if !self.analysis.keeps_with_tab(tab_end) {
            return Ok(true);
        }
        let marks_end = self.next_cluster_end(tab_end, length);
        self.fits_through(text, fonts, start, marks_end, width)
    }

    /// Returns whether the content of the line from `start` to `content_end` fits `width`. A line
    /// whose measured width is not exact is checked again with its own glyphs, as
    /// [`Self::fits_by_own_glyphs`] checks it.
    fn fits_through(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        content_end: u32,
        width: f64,
    ) -> Result<bool, Error> {
        let through = LineEnd {
            end: content_end,
            content_end,
        };
        let (fit, exact) = self.fits(text, fonts, start, through, width, EndKind::Opportunity)?;
        if exact {
            return Ok(fit == Fit::Fits);
        }
        let measured = if fit == Fit::Fits {
            Measured::Fits
        } else {
            Measured::TooWide
        };
        self.fits_by_own_glyphs(
            text,
            fonts,
            start,
            (through, measured),
            width,
            EndKind::Opportunity,
        )
    }

    /// Returns whether the line from `start` to `end` ends right before a tab that no tab stop
    /// lies past once `glyphs` move the pen, where TextKit 2 draws no hyphen at a soft hyphen, as
    /// it draws none at an infinite width. [`Glyphs::Own`] shapes the line again, so only a line
    /// whose end is chosen or whose check is budgeted measures it that way.
    fn ends_before_unplaced_tab(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        end: u32,
        glyphs: Glyphs,
    ) -> Result<bool, Error> {
        if !text[index(end)..].starts_with('\t') {
            return Ok(false);
        }
        let candidate = LineEnd {
            end: end + 1,
            content_end: end + 1,
        };
        let plain = match glyphs {
            Glyphs::Measured => {
                let measure = self.measure(text, fonts, start, end + 1, end + 1)?;
                measure.width - measure.hyphen
            }
            Glyphs::Own => self.line_width(text, fonts, start, candidate, false)?,
        };
        let pen = self.tab_pen(
            text,
            fonts,
            start,
            candidate,
            plain,
            f64::INFINITY,
            TabOrigin::LineBox,
            glyphs,
        )?;
        Ok(matches!(pen, TabPen::Unplaced(tab) if tab == end))
    }

    /// Returns where a line from `start` that holds all of the word ending at the break
    /// opportunity at `index` ends, which is at the last later opportunity that adds only text
    /// that hangs, up to the first one where the line must end. The text that hangs then stays
    /// with the word, as it does after a word that fits.
    fn hanging_end(&self, text: &str, index: usize, start: u32, length: u32) -> u32 {
        let (word, mut mandatory) = self.candidate(index, start, length);
        let (mut end, mut hanging_to) = (word.end, word.end);
        let mut next = index;
        while !mandatory {
            next += 1;
            let candidate;
            (candidate, mandatory) = self.candidate(next, start, length);
            if !text[bytes(&(hanging_to..candidate.end))].chars().all(hangs) {
                break;
            }
            hanging_to = candidate.end;
            if self.can_end_at(candidate.end) {
                end = candidate.end;
            }
        }
        end
    }

    /// Returns whether the line from `start` to `end`, which breaks between grapheme clusters
    /// inside a word, draws the soft hyphen right before `end` as a hyphen, which it does when
    /// the hyphen fits `width` after the rest of the line.
    fn hyphen_fits(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        end: u32,
        width: f64,
    ) -> Result<bool, Error> {
        if index(end) >= text.len() || !text[bytes(&(start..end))].ends_with(SOFT_HYPHEN) {
            return Ok(false);
        }
        let candidate = LineEnd {
            end,
            content_end: end,
        };
        let hyphen: f64 = self
            .hyphen_glyphs(fonts, end)?
            .iter()
            .map(|glyph| glyph.x_advance)
            .sum();
        self.fits_own(text, fonts, start, candidate, Some(hyphen), width)
    }

    /// Returns where a line from `start` ends at the break opportunity at `index`, or at the end
    /// of the text for the index past the last opportunity, with where the line's content ends,
    /// and whether the line must end there.
    fn candidate(&self, index: usize, start: u32, length: u32) -> (LineEnd, bool) {
        let found = self.end_at(index, start, length);
        self.read(found.0.end.max(found.0.content_end));
        found
    }

    /// Returns the end of the line from `start` at the break opportunity at `index`, as
    /// [`Self::candidate`] does, without counting it as read.
    fn end_at(&self, index: usize, start: u32, length: u32) -> (LineEnd, bool) {
        let (end, mandatory) = self
            .analysis
            .break_opportunities()
            .get(index)
            .map_or((length, true), |opportunity| {
                (opportunity.offset, opportunity.mandatory)
            });
        let content_end =
            self.content_ends
                .get(index)
                .map_or(start, |&(content_end, mandatory_end)| {
                    if mandatory && self.must_start_line(start) {
                        mandatory_end.max(start)
                    } else {
                        content_end.max(start)
                    }
                });
        let candidate = LineEnd { end, content_end };
        (candidate, mandatory)
    }

    /// Checks how the content of the line from `start` to `candidate.end` compares with `width`,
    /// records the candidate among the candidates of its `kind` when the line can end there, counts
    /// it in `scan` and among the checks of the line's search, and returns the result.
    ///
    /// A candidate whose fit check could not join the glyphs that measured it is recorded even
    /// when it measured too wide, because the line's own glyphs can make it fit. After
    /// [`MAX_REACH`] such candidates that measured as fitting since the last one whose width was
    /// exact or checked, the last one is checked with [`Self::fits_by_own_glyphs`], and the
    /// search ends when it does not fit.
    fn check(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        candidate: LineEnd,
        width: f64,
        (kind, scan): (EndKind, &mut Scan),
    ) -> Result<Fit, Error> {
        self.measured_to = self.measured_to.max(candidate.measured().end);
        self.line_checks += 1;
        let (fit, verified) = self.fits(text, fonts, start, candidate, width, kind)?;
        match (fit, verified) {
            (Fit::Fits, true) => {
                self.candidates_of(kind).push((candidate, Measured::Exact));
                *scan = Scan::default();
            }
            (Fit::Fits, false) => {
                scan.too_wide = 0;
                scan.unverified += 1;
                if scan.unverified < MAX_REACH {
                    self.candidates_of(kind).push((candidate, Measured::Fits));
                } else if self.fits_by_own_glyphs(
                    text,
                    fonts,
                    start,
                    (candidate, Measured::Fits),
                    width,
                    kind,
                )? {
                    self.candidates_of(kind).push((candidate, Measured::Exact));
                    scan.unverified = 0;
                } else {
                    scan.stopped = true;
                }
            }
            (Fit::TooWide { .. }, verified) => {
                if !verified {
                    self.candidates_of(kind)
                        .push((candidate, Measured::TooWide));
                }
                scan.too_wide += 1;
            }
        }
        Ok(fit)
    }

    /// Returns the candidates of `kind` that the line's search has recorded.
    fn candidates_of(&mut self, kind: EndKind) -> &mut Vec<(LineEnd, Measured)> {
        match kind {
            EndKind::Opportunity => &mut self.candidates,
            EndKind::NoBreakSpace => &mut self.space_candidates,
        }
    }

    /// Returns whether only the hyphen that the line from `start` to `candidate.end` draws at a
    /// soft hyphen keeps it from fitting `width`, given the `fit` that [`Self::check`] returned for
    /// it and counted in `scan`.
    ///
    /// When the whole text's glyphs measured the line, its own glyphs tell, in one check that
    /// [`Self::spend_at_soft_hyphen`] counts once. They first measure the line with the hyphen that
    /// it draws, as [`Self::own_glyphs_fit`] does. A line that fits stays recorded, as fitting
    /// exactly. A line that draws a hyphen and does not fit is measured again without it, which
    /// tells whether only the hyphen keeps it from fitting.
    ///
    /// A line that fits is recorded as [`Measured::Corrected`] when the whole text's glyphs
    /// measured it too wide, so that [`Self::last_fitting`] still checks the candidates after it.
    /// A line that only its hyphen keeps from fitting is no longer recorded, so that
    /// [`Self::last_fitting`] goes on to the candidates after it. Nor is a line that the whole
    /// text's glyphs measured as fitting and its own glyphs found too wide. Any other line that
    /// does not fit stays recorded as [`Measured::Rejected`], so that [`Self::last_fitting`]
    /// treats it as a check that found it too wide would, without that check. When
    /// [`Self::spend_at_soft_hyphen`] does not allow the check, the whole text's glyphs tell.
    fn hyphen_alone(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        candidate: LineEnd,
        width: f64,
        (fit, scan): (Fit, &mut Scan),
    ) -> Result<bool, Error> {
        let measured = match self.recorded(candidate) {
            Some(measured @ (Measured::Fits | Measured::TooWide))
                if self.hyphenates(text, start, candidate.end) =>
            {
                measured
            }
            _ => return Ok(fit == Fit::TooWide { hyphen_only: true }),
        };
        if !self.spend_at_soft_hyphen(start, candidate.measured().end) {
            return Ok(fit == Fit::TooWide { hyphen_only: true });
        }
        let hyphen = self.drawn_hyphen(text, fonts, start, candidate.end)?;
        if self.fits_own(text, fonts, start, candidate, hyphen, width)? {
            self.measured_last(if measured == Measured::TooWide {
                Measured::Corrected
            } else {
                Measured::Exact
            });
            *scan = Scan::default();
            return Ok(false);
        }
        let alone =
            hyphen.is_some() && self.fits_own(text, fonts, start, candidate, None, width)?;
        if measured == Measured::Fits || alone {
            self.candidates.pop();
        } else {
            self.measured_last(Measured::Rejected);
        }
        Ok(alone)
    }

    /// Records that the last candidate in [`Self::candidates`] measured as `measured`.
    fn measured_last(&mut self, measured: Measured) {
        if let Some((_, recorded)) = self.candidates.last_mut() {
            *recorded = measured;
        }
    }

    /// Returns how [`Self::check`] recorded `candidate` in [`Self::candidates`] when it was the
    /// last one that it checked, or `None` when it did not record it.
    fn recorded(&self, candidate: LineEnd) -> Option<Measured> {
        self.candidates
            .last()
            .filter(|(last, _)| last.end == candidate.end)
            .map(|&(_, measured)| measured)
    }

    /// Returns whether the line from `start` to `candidate.end`, which measured as `measured`,
    /// fits `width` with the glyphs that it holds and the hyphen that it draws at a soft hyphen.
    /// It returns `false` without a check when those glyphs already measured the line too wide,
    /// as [`Measured::Rejected`] records, or when the check would shape too much, as
    /// [`Self::spend`] counts it.
    fn fits_by_own_glyphs(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        (candidate, measured): (LineEnd, Measured),
        width: f64,
        kind: EndKind,
    ) -> Result<bool, Error> {
        let end = candidate.measured().end;
        if measured == Measured::Rejected || !self.spend(start, end, (measured, kind)) {
            return Ok(false);
        }
        self.own_glyphs_fit(text, fonts, start, candidate, width)
    }

    /// Returns whether the line from `start` to `candidate.end` fits `width` with the glyphs that
    /// it holds and the hyphen that it draws at a soft hyphen, whatever the checks have shaped.
    fn own_glyphs_fit(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        candidate: LineEnd,
        width: f64,
    ) -> Result<bool, Error> {
        let hyphen = self.drawn_hyphen(text, fonts, start, candidate.end)?;
        self.fits_own(text, fonts, start, candidate, hyphen, width)
    }

    /// Returns the width of the hyphen that the line from `start` to `end` draws at a soft hyphen
    /// with the glyphs that it holds, or `None` when it draws none.
    fn drawn_hyphen(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        end: u32,
    ) -> Result<Option<f64>, Error> {
        if self.hyphenates(text, start, end)
            && !self.ends_before_unplaced_tab(text, fonts, start, end, Glyphs::Own)?
        {
            return Ok(Some(self.hyphen_width(text, fonts, start, end)?));
        }
        Ok(None)
    }

    /// Counts the check of the line from `start` to `end`, which measured as `measured` and ends
    /// at a candidate of `kind`, and returns whether it may run.
    ///
    /// For a line that ends at a break opportunity, [`Self::too_wide_checked`] counts the length
    /// of every line that measured too wide and was checked so far in the paragraph, and
    /// [`Self::checked`] counts that of every other checked line, except those of
    /// [`Self::hyphen_alone`], which [`Self::spend_at_soft_hyphen`] counts.
    /// [`Self::space_too_wide_checked`] and [`Self::space_checked`] count the lines that end right
    /// after a no-break space in the same way. A check runs only when its count with its own line
    /// stays within twice [`MAX_REACH`] times [`Self::measured_to`], the end of the furthest
    /// candidate that [`Self::check`] has measured. The text after that candidate never changes
    /// which of them run, checks of distant candidates that measured too wide, such as the end of
    /// a long word, never take the checks of the candidates that measured as fitting, and checks
    /// of the ends after no-break spaces never take those of the break opportunities.
    ///
    /// A check shapes its line once, and once more when the line ends at a soft hyphen right
    /// before a tab, to find where the tab goes. The checks of [`Self::hyphen_alone`] also shape
    /// the line without the hyphen. No line that ends right after a no-break space ends at a soft
    /// hyphen, so the checks shape no more than nine times that in all.
    fn spend(&mut self, start: u32, end: u32, (measured, kind): (Measured, EndKind)) -> bool {
        let spent = match (kind, measured == Measured::TooWide) {
            (EndKind::Opportunity, false) => &mut self.checked,
            (EndKind::Opportunity, true) => &mut self.too_wide_checked,
            (EndKind::NoBreakSpace, false) => &mut self.space_checked,
            (EndKind::NoBreakSpace, true) => &mut self.space_too_wide_checked,
        };
        within_checks(spent, end - start, self.measured_to)
    }

    /// Counts the check of [`Self::hyphen_alone`] for the line from `start` to `end` in
    /// [`Self::soft_hyphen_checked`], within the same bound as [`Self::spend`], and returns
    /// whether it may run.
    ///
    /// Each line's search checks the line to its first soft hyphen while the search looks past
    /// it, even when the line is far shorter, as in a long word. Counted on their own, those
    /// checks never take the checks that [`Self::last_fitting`] makes after the search.
    fn spend_at_soft_hyphen(&mut self, start: u32, end: u32) -> bool {
        within_checks(&mut self.soft_hyphen_checked, end - start, self.measured_to)
    }

    /// Returns the end of the last line among the candidates of `kind` that fits `width`, or
    /// `None` when none does, and empties those candidates.
    ///
    /// A candidate whose fit check could not join the glyphs that measured it is checked again
    /// with [`Self::fits_by_own_glyphs`]. The candidates that measured as fitting are checked
    /// from the last, at most [`MAX_REACH`] of them, until one fits. Of the candidates after that
    /// one that measured too wide, the first is checked next, and only when it fits are the rest
    /// checked from the last, until one fits or [`MAX_REACH`] of them have been checked. A
    /// candidate recorded as [`Measured::Rejected`] counts among those that measured too wide and
    /// as a check that found it too wide. One recorded as [`Measured::Corrected`] fits, and when
    /// it is the last that does, it counts as that first one checked, so the rest after it are
    /// checked from the last. Every other candidate counts as too wide.
    fn last_fitting(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        width: f64,
        kind: EndKind,
    ) -> Result<Option<u32>, Error> {
        let mut candidates = std::mem::take(self.candidates_of(kind));
        let end = self.last_fitting_of(text, fonts, start, width, (kind, &candidates))?;
        candidates.clear();
        *self.candidates_of(kind) = candidates;
        Ok(end)
    }

    /// Returns the end of the last line among `candidates`, candidates of `kind`, that fits
    /// `width`, or `None` when none does, as [`Self::last_fitting`] describes.
    fn last_fitting_of(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        width: f64,
        (kind, candidates): (EndKind, &[(LineEnd, Measured)]),
    ) -> Result<Option<u32>, Error> {
        let mut fitting = None;
        let mut checks = 0;
        for index in (0..candidates.len()).rev() {
            let (candidate, measured) = candidates[index];
            let fits = match measured {
                Measured::Exact | Measured::Corrected => true,
                Measured::Fits if checks < MAX_REACH => {
                    checks += 1;
                    self.fits_by_own_glyphs(text, fonts, start, (candidate, measured), width, kind)?
                }
                Measured::Fits | Measured::TooWide | Measured::Rejected => false,
            };
            if fits {
                fitting = Some(index);
                break;
            }
        }
        let corrected = fitting.filter(|&index| candidates[index].1 == Measured::Corrected);
        let after = fitting.map_or(0, |index| index + 1);
        let nearest = corrected.or_else(|| {
            (after..candidates.len()).find(|&index| {
                matches!(candidates[index].1, Measured::TooWide | Measured::Rejected)
            })
        });
        if let Some(nearest) = nearest
            && (corrected.is_some()
                || self.fits_by_own_glyphs(text, fonts, start, candidates[nearest], width, kind)?)
        {
            fitting = Some(nearest);
            let mut checks = 1;
            let mut index = candidates.len();
            while index > nearest + 1 && checks < MAX_REACH {
                index -= 1;
                let (candidate, measured) = candidates[index];
                if matches!(measured, Measured::TooWide | Measured::Rejected) {
                    checks += 1;
                    if self.fits_by_own_glyphs(
                        text,
                        fonts,
                        start,
                        (candidate, measured),
                        width,
                        kind,
                    )? {
                        fitting = Some(index);
                        break;
                    }
                }
            }
        }
        Ok(fitting.map(|index| candidates[index].0.end))
    }

    /// Returns the width of the content of the line from `start` to `candidate.end` with the
    /// glyphs that [`Self::build_portions`] gives it while its end is a candidate, leaving out the
    /// hyphen that it draws at a soft hyphen when it is `hyphenated`.
    fn line_width(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        candidate: LineEnd,
        hyphenated: bool,
    ) -> Result<f64, Error> {
        let LineEnd {
            end, content_end, ..
        } = candidate;
        self.build_portions(
            text,
            fonts,
            start..end,
            (
                self.checked_line_start(text, fonts, (start, content_end), hyphenated),
                hyphenated.then_some(end),
            ),
            hyphenated,
        )?;
        let mut width = 0.0;
        for portion in &self.portions {
            let glyphs = if portion.reshaped {
                &self.reshaped[portion.glyphs.clone()]
            } else {
                &self.glyphs[portion.glyphs.clone()]
            };
            width += content_width(glyphs, content_end);
        }
        Ok(width)
    }

    /// Decides whether a fit check shapes the line from `start` with the mark there as the first
    /// character of a line, and returns `start` when it does. That check gives shaping the line's
    /// end only when the line draws a hyphen, so a mark in a right-to-left run can move there
    /// where the drawn line keeps it in place. `None` leaves the mark where the glyphs that
    /// measure the line place it, whether those are the whole text's glyphs or glyphs shaped again
    /// at an unsafe break.
    ///
    /// The check moves the mark when the line starts inside a grapheme cluster with a mark that
    /// [`shape::leading_mark`] finds there in the font of the item at `start`. The line must also
    /// draw a hyphen at a soft hyphen, as `hyphenated` tells, or hold a tab before `content_end`,
    /// or end its content right before a tab, with at most invisible characters that hang, such as
    /// U+200E, in between. TextKit 2 measures such a line with the mark where it draws it, as
    /// [`Self::build_portions`] describes.
    fn checked_line_start(
        &self,
        text: &str,
        fonts: &[FontInstance],
        (start, content_end): (u32, u32),
        hyphenated: bool,
    ) -> Option<u32> {
        if self.analysis.is_grapheme_boundary(start) {
            return None;
        }
        let next = self.tabs.partition_point(|&tab| tab < start);
        let tabbed = self
            .tabs
            .get(next)
            .is_some_and(|&tab| tab < content_end || self.hidden_before_tabs[next] <= content_end);
        if !hyphenated && !tabbed {
            return None;
        }
        let item = self
            .items
            .get(self.items.partition_point(|item| item.range.end <= start))?;
        let font = &fonts[usize::from(item.font)].font;
        shape::leading_mark(font, &text[index(start)..]).map(|_| start)
    }

    /// Returns the advance of the hyphen that the line from `start` to `end` draws at a soft
    /// hyphen, or 0 when it draws none.
    fn hyphen_width(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        end: u32,
    ) -> Result<f64, Error> {
        if !self.hyphenates(text, start, end) {
            return Ok(0.0);
        }
        Ok(self
            .hyphen_glyphs(fonts, end)?
            .iter()
            .map(|glyph| glyph.x_advance)
            .sum())
    }

    /// Returns how the content of the line from `start` to `candidate.end` compares with
    /// `width`, and whether the result is exact, which it is when the glyphs that measured the
    /// line join or when the whole line was shaped again.
    ///
    /// The line's own glyphs measure its start, and the whole text's glyphs measure the rest.
    /// When the line's own glyphs at its end can differ from those, its end is shaped again. The
    /// line's width counts the hyphen that it draws at a soft hyphen. When that hyphen can move a
    /// mark in the line, as [`Self::hyphen_places_mark`] tells, or when the checks shape the line
    /// from its start, as [`Self::checked_line_start`] tells, the line's own glyphs measure it
    /// when [`Self::spend`] lets them, and otherwise the result is not exact. Whether such a line
    /// fits without the hyphen is measured on a line that does not draw it. Widths compare as
    /// [`fits_width`] describes.
    fn fits(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        candidate: LineEnd,
        width: f64,
        kind: EndKind,
    ) -> Result<(Fit, bool), Error> {
        let candidate = candidate.measured();
        let LineEnd {
            end, content_end, ..
        } = candidate;
        let measure = self.measure(text, fonts, start, end, content_end)?;
        let mut hyphen = measure.hyphen;
        let drops_hyphen = hyphen != 0.0
            && self.ends_before_unplaced_tab(text, fonts, start, end, Glyphs::Measured)?;
        let hyphenates = self.hyphenates(text, start, end);
        let hyphen_places_mark = hyphenates && self.hyphen_places_mark(text, fonts, start, end);
        let drawn = hyphenates && !drops_hyphen;
        let moves_start = self
            .checked_line_start(text, fonts, (start, content_end), drawn)
            .is_some();
        let measured = if fits_width(measure.width, width) {
            Measured::Fits
        } else {
            Measured::TooWide
        };
        let by_own = hyphen_places_mark && !drops_hyphen || moves_start;
        let (mut own, exact, glyphs) = if by_own && self.spend(start, end, (measured, kind)) {
            let own = self.line_width(text, fonts, start, candidate, drawn)?;
            (own + hyphen, true, Glyphs::Own)
        } else if measure.open_end {
            let (own, exact) = self.end_width(text, fonts, start, end, content_end, &measure)?;
            (
                own,
                exact && !hyphen_places_mark && !moves_start,
                Glyphs::Measured,
            )
        } else {
            (
                measure.width,
                measure.joins && !hyphen_places_mark && !moves_start,
                Glyphs::Measured,
            )
        };
        if drops_hyphen {
            own -= hyphen;
            hyphen = 0.0;
        }
        let fit = if self.tabs_fit(text, fonts, start, candidate, own, width, glyphs)? {
            Fit::Fits
        } else {
            Fit::TooWide {
                hyphen_only: hyphen != 0.0
                    && (self.tabs_fit(
                        text,
                        fonts,
                        start,
                        candidate,
                        own - hyphen,
                        width,
                        glyphs,
                    )? || by_own
                        && self.fits_without_hyphen(text, fonts, start, candidate, width)?),
            }
        };
        Ok((fit, exact))
    }

    /// Returns whether the hyphen that the line from `start` to `end` draws at its end can decide
    /// where a mark in the line goes. It can for a right-to-left mark in a right-to-left paragraph
    /// that starts the line or an item, after characters that shaping hides, when no visible text
    /// between the mark and the hyphen has decided it already, as [`shape::line_end_reach`] tells.
    /// Each mark reads visible text in its own font, so every mark close enough to reach the hyphen
    /// is checked.
    fn hyphen_places_mark(&self, text: &str, fonts: &[FontInstance], start: u32, end: u32) -> bool {
        let hyphen = end - offset_of(SOFT_HYPHEN.len_utf8());
        let farthest = offset_of(char::MAX_LEN_UTF8 * (shape::VISIBLE_TEXT_REACH + 1));
        let first = start.max(hyphen.saturating_sub(farthest));
        let marks = self
            .line_end_marks
            .partition_point(|&(mark, _)| mark < first)
            ..self.line_end_marks.partition_point(|&(mark, _)| mark < end);
        if self.line_end_marks[marks]
            .iter()
            .any(|&(_, reach)| hyphen <= reach)
        {
            return true;
        }
        let holding = self.items.partition_point(|item| item.range.end <= start);
        let Some(item) = self.items.get(holding) else {
            return false;
        };
        if start == item.range.start
            || !is_right_to_left(item.level)
            || item.paragraph_direction != WritingDirection::RightToLeft
        {
            return false;
        }
        let font = &fonts[usize::from(item.font)].font;
        shape::leading_mark(font, &text[index(start)..index(item.range.end)]).is_some_and(
            |(offset, mark, _)| {
                let mark_end = index(start) + offset + mark.len_utf8();
                hyphen <= offset_of(shape::line_end_reach(font, text, mark_end))
            },
        )
    }

    /// Returns whether the line from `start` to `candidate.end`, which its own glyphs measure with
    /// the hyphen that it draws, fits `width` when it does not draw that hyphen, or `false` when
    /// the check would shape too much, as [`Self::spend`] counts it among the lines that measured
    /// too wide.
    fn fits_without_hyphen(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        candidate: LineEnd,
        width: f64,
    ) -> Result<bool, Error> {
        if !self.spend(
            start,
            candidate.measured().end,
            (Measured::TooWide, EndKind::Opportunity),
        ) {
            return Ok(false);
        }
        self.fits_own(text, fonts, start, candidate, None, width)
    }

    /// Returns whether the content of the line from `start` to `candidate.end` fits `width` with
    /// the glyphs that [`Self::build_portions`] gives it, once its tabs move to their tab stops.
    /// `hyphen` holds the advance of the hyphen that the line draws at a soft hyphen, or `None`
    /// when it draws none.
    fn fits_own(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        candidate: LineEnd,
        hyphen: Option<f64>,
        width: f64,
    ) -> Result<bool, Error> {
        let candidate = candidate.measured();
        let own = self.line_width(text, fonts, start, candidate, hyphen.is_some())?
            + hyphen.unwrap_or(0.0);
        self.tabs_fit(text, fonts, start, candidate, own, width, Glyphs::Own)
    }

    /// Returns whether the content of the line from `start` to `candidate.end`, whose glyphs
    /// advance by `plain` while its tabs advance by nothing, fits `width` once its tabs move to
    /// their tab stops, as [`Self::tab_pen`] places them. It does not fit when a tab lies past
    /// the last tab stop, whatever the width.
    ///
    /// A line that starts the text or follows a break where a line must end, and that ends at such
    /// a break, also fits when its content fits with its tab stops measured from the left edge of
    /// the width, as [`TabOrigin::Width`] places them, because TextKit 2 first checks whether the
    /// rest of the paragraph fits that way. That check grants the content no tolerance past
    /// `width`, as observed on macOS 27.0.1 (2026-12-18). A right-to-left line then fits with all
    /// of the text after its last tab, whitespace included.
    #[expect(
        clippy::too_many_arguments,
        reason = "the check needs the line, its measured advance, the width and the glyphs that measure it"
    )]
    fn tabs_fit(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        candidate: LineEnd,
        plain: f64,
        width: f64,
        glyphs: Glyphs,
    ) -> Result<bool, Error> {
        let fits = |pen| match pen {
            TabPen::Placed(pen) => fits_width(pen, width),
            TabPen::Hanging(pen) => pen.abs() <= width,
            TabPen::Unplaced(_) => false,
        };
        if fits(self.tab_pen(
            text,
            fonts,
            start,
            candidate,
            plain,
            width,
            TabOrigin::LineBox,
            glyphs,
        )?) {
            return Ok(true);
        }
        let whole = candidate.end >= self.next_mandatory && self.must_break(text, start);
        if !whole {
            return Ok(false);
        }
        let pen = self.tab_pen(
            text,
            fonts,
            start,
            candidate,
            plain,
            f64::INFINITY,
            TabOrigin::Width,
            glyphs,
        )?;
        Ok(match pen {
            TabPen::Placed(pen) | TabPen::Hanging(pen) => pen.abs() <= width,
            TabPen::Unplaced(_) => false,
        })
    }

    /// Returns whether a line must end at `offset`, as it must at the start and the end of the
    /// text and at a mandatory break opportunity.
    fn must_break(&self, text: &str, offset: u32) -> bool {
        index(offset) == text.len() || self.must_start_line(offset)
    }

    /// Returns whether a line must start at `offset`, as one does at the start of the text and at
    /// a mandatory break opportunity.
    fn must_start_line(&self, offset: u32) -> bool {
        let opportunities = self.analysis.break_opportunities();
        offset == 0
            || opportunities
                .binary_search_by_key(&offset, |opportunity| opportunity.offset)
                .is_ok_and(|found| opportunities[found].mandatory)
    }

    /// Returns where the content of the line from `start` to `candidate.end`, whose glyphs
    /// advance by `plain` while its tabs advance by nothing, ends once its tabs move to their tab
    /// stops, as [`tab_advances`] describes, or the first of its tabs that no tab stop lies past.
    /// `glyphs` tells which glyphs measure the text between the tabs. `origin` tells the edge that
    /// the stops are measured from for the pen. A tab counts as past the last stop as it does
    /// where the line draws it, whatever `origin` is.
    ///
    /// In a right-to-left paragraph, the text after the line's last tab runs on past the line, as
    /// far as [`Self::following_end`] tells for `width`, because TextKit 2 places that tab with the
    /// text that follows it when it checks whether the line fits, which changes where the tab goes
    /// when its stop aligns left. With [`TabOrigin::Width`], the tabs and whitespace at the end of
    /// the content that hang, as [`Self::hanging_tabs`] finds them, still need tab stops, but the
    /// content ends before them. The pen then adds the advances of the tabs to the advance of the
    /// glyphs, whether or not anything hangs, so that both sums round alike.
    #[expect(
        clippy::too_many_arguments,
        reason = "the pen needs the line, its measured advance, the width, where its stops lie and the glyphs that measure it"
    )]
    fn tab_pen(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        candidate: LineEnd,
        plain: f64,
        width: f64,
        origin: TabOrigin,
        glyphs: Glyphs,
    ) -> Result<TabPen, Error> {
        let first = self.tabs.partition_point(|&tab| tab < start);
        let total = self.tabs[first..].partition_point(|&tab| tab < candidate.content_end);
        if total == 0 {
            return Ok(TabPen::Placed(plain));
        }
        let most = self.most_placed_tabs();
        let count = total.min(most);
        let past_stops = (total > most).then(|| self.tabs[first + most]);
        let hanging = (origin == TabOrigin::Width && past_stops.is_none())
            .then(|| self.hanging_tabs(text, start, candidate))
            .flatten();
        let mut cuts = mem::take(&mut self.tab_cuts);
        cuts.clear();
        cuts.extend_from_slice(&self.tabs[first..first + count]);
        cuts.push(past_stops.unwrap_or(candidate.content_end));
        cuts.push(hanging.unwrap_or(candidate.content_end));
        let mut before = mem::take(&mut self.tab_before);
        before.clear();
        before.resize(cuts.len(), Advance::default());
        self.advances_before(text, fonts, start, &cuts, glyphs, &mut before)?;
        let mut fields = mem::take(&mut self.tab_pen_fields);
        fields.clear();
        fields.push(before[0]);
        fields.extend(
            before[..count]
                .windows(2)
                .map(|pair| pair[1].minus(pair[0])),
        );
        let last = before[count].minus(before[count - 1]);
        fields.push(if past_stops.is_some() {
            last
        } else {
            Advance::from(plain - before[count].total()).plus(last)
        });
        let right_to_left = self.direction_at(start) == WritingDirection::RightToLeft;
        let content_end = candidate.content_end;
        let following_end = if right_to_left && past_stops.is_none() {
            self.following_end(text, fonts, start, content_end, width)?
        } else {
            content_end
        };
        let trailing = if following_end > content_end {
            let to_end = self.measure(text, fonts, start, following_end, following_end)?;
            let to_content_end = self.measure(text, fonts, start, content_end, content_end)?;
            (to_end.width - to_end.hyphen) - (to_content_end.width - to_content_end.hyphen)
        } else {
            0.0
        };
        let mut advances = mem::take(&mut self.tab_pen_advances);
        advances.clear();
        advances.resize(count, 0.0);
        let tabs = self.line_tabs(text, start);
        let placed =
            tab_advances(tabs, &fields, trailing, right_to_left, &mut advances).and_then(|end| {
                match origin {
                    TabOrigin::LineBox => Ok(end),
                    TabOrigin::Width => tab_advances(
                        LineTabs {
                            origin: 0.0,
                            ..tabs
                        },
                        &fields,
                        trailing,
                        right_to_left,
                        &mut advances,
                    ),
                }
            });
        let pen = match (placed, past_stops) {
            (Err(index), _) => TabPen::Unplaced(cuts[index]),
            (Ok(_), Some(tab)) => TabPen::Unplaced(tab),
            (Ok(end), None) => match hanging {
                Some(hanging) => {
                    let moved: f64 = cuts[..count]
                        .iter()
                        .zip(&advances)
                        .filter(|&(&tab, _)| tab < hanging)
                        .map(|(_, advance)| advance)
                        .sum();
                    TabPen::Hanging(before[count + 1].total() + moved)
                }
                None if origin == TabOrigin::Width => {
                    TabPen::Placed(plain + advances.iter().sum::<f64>())
                }
                None => TabPen::Placed(end),
            },
        };
        self.tab_cuts = cuts;
        self.tab_before = before;
        self.tab_pen_fields = fields;
        self.tab_pen_advances = advances;
        Ok(pen)
    }

    /// Returns where the text that follows the content of the line from `start` to
    /// `content_end` ends for its last tab, when TextKit 2 checks whether the line fits `width`
    /// in a right-to-left paragraph. That text ends at the next tab or at the characters that end
    /// the line where it must end, and never before the content ends. It runs only as far as the
    /// text from `start`, measured as [`Self::measure`] measures it, fits `width` while tabs
    /// advance by nothing. That measure grows with the text, so the furthest end that fits is
    /// found once for the line and the text up to the next tab, and kept in [`Self::following`].
    fn following_end(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        content_end: u32,
        width: f64,
    ) -> Result<u32, Error> {
        let next_tab = self.tabs[self.tabs.partition_point(|&tab| tab < content_end)..]
            .first()
            .copied()
            .unwrap_or(u32::MAX);
        let field_end = next_tab.min(line_break_start(
            text,
            &(start..self.next_mandatory.max(content_end)),
        ));
        if width == f64::INFINITY {
            return Ok(field_end.max(content_end));
        }
        let kept = self.following.filter(|following| {
            (following.start, following.field_end, following.width) == (start, field_end, width)
        });
        if let Some(following) = kept {
            return Ok(following.end.max(content_end));
        }
        let end = self.furthest_fitting(text, fonts, start, field_end, width)?;
        self.following = Some(Following {
            start,
            field_end,
            width,
            end,
        });
        Ok(end.max(content_end))
    }

    /// Returns the furthest shaped cluster boundary up to `end` where the text from `start`,
    /// measured as [`Self::measure`] measures it, fits `width` while tabs advance by nothing, or
    /// `start` when none does.
    fn furthest_fitting(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        end: u32,
        width: f64,
    ) -> Result<u32, Error> {
        let first = self
            .boundaries
            .partition_point(|boundary| boundary.offset <= start);
        let (mut low, mut high) = (
            first,
            self.boundaries
                .partition_point(|boundary| boundary.offset <= end)
                .max(first),
        );
        while low < high {
            let middle = low + (high - low) / 2;
            let offset = self.boundaries[middle].offset;
            let measure = self.measure(text, fonts, start, offset, offset)?;
            if fits_width(measure.width - measure.hyphen, width) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        Ok(if low > first {
            self.boundaries[low - 1].offset
        } else {
            start
        })
    }

    /// Returns where the tabs and whitespace at the end of the content of the line from `start`
    /// to `candidate.end` start, when they hold a tab and hang, or `None`.
    ///
    /// In TextKit 2 they hang on a line that starts the text or follows a break where a line
    /// must end, and that ends the text or at such a break, when it checks whether the line holds
    /// the rest of the paragraph, as [`TabOrigin::Width`] places the tabs. Every other line has to
    /// fit its tabs, so a tab at the end of a line that follows a soft break moves to a line of its
    /// own unless its tab stop fits, as [`Self::tab_pen`] places it.
    fn hanging_tabs(&self, text: &str, start: u32, candidate: LineEnd) -> Option<u32> {
        let LineEnd { end, content_end } = candidate;
        if !self.must_break(text, start) || !self.must_break(text, end) {
            return None;
        }
        if end == self.next_mandatory {
            let suffix = self.next_hanging.max(start);
            text[bytes(&(suffix..content_end))]
                .contains('\t')
                .then_some(suffix)
        } else {
            self.tab_suffix(text, start, content_end)
        }
    }

    /// Returns where the tabs and whitespace at the end of the content from `start` to
    /// `content_end` start, as [`is_tab_whitespace`] tells, when they hold a tab, or `None`.
    fn tab_suffix(&self, text: &str, start: u32, content_end: u32) -> Option<u32> {
        let suffix = self.trim_end(text, start, content_end, is_tab_whitespace);
        text[bytes(&(suffix..content_end))]
            .contains('\t')
            .then_some(suffix)
    }

    /// Fills `before` with the advance of the glyphs of the line from `start` before each offset
    /// in `cuts`, where tabs advance by nothing and a soft hyphen draws no hyphen, measured by
    /// `glyphs`. [`Glyphs::Own`] reads the glyphs of [`Self::portions`].
    fn advances_before(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        cuts: &[u32],
        glyphs: Glyphs,
        before: &mut [Advance],
    ) -> Result<(), Error> {
        match glyphs {
            Glyphs::Measured => {
                let window_end = self.start_window(text, fonts, start)?;
                for (&cut, before) in cuts.iter().zip(before) {
                    *before = self.advance_before(start, window_end, cut);
                }
            }
            Glyphs::Own => {
                before.fill(Advance::default());
                for portion in &self.portions {
                    let shaped = if portion.reshaped {
                        &self.reshaped
                    } else {
                        &self.glyphs
                    };
                    for glyph in &shaped[portion.glyphs.clone()] {
                        for (&cut, before) in cuts.iter().zip(&mut *before) {
                            if glyph.cluster < cut {
                                before.add(glyph.x_advance);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Measures the content of the line from `start` to `end`, which ends at `content_end`, with
    /// the line's own glyphs in [`Self::start_window`] and the whole text's glyphs after it,
    /// adding the hyphen that the line draws when it ends at a soft hyphen. A line that draws one
    /// at the end of its start window is shaped again, because the window was shaped without it.
    /// A line that keeps the whole text's glyphs at its end, as [`Self::keeps_line_end`] tells, is
    /// measured with them there, and the start window of such a line that ends inside the window
    /// is shaped together with the text after the line, as [`Self::own_width`] shapes it.
    fn measure(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        end: u32,
        content_end: u32,
    ) -> Result<Measure, Error> {
        let window_end = self.start_window(text, fonts, start)?;
        let hyphen = self.hyphen_width(text, fonts, start, end)?;
        let measure = |width: f64, open_end: bool, joins: bool| Measure {
            width,
            hyphen,
            window_end,
            open_end,
            joins,
        };
        if content_end <= start {
            return Ok(measure(0.0, false, true));
        }
        let window_joins = self
            .window
            .is_none_or(|window| window.start != start || window.joins);
        let hyphenated = self.hyphenates(text, start, end);
        if end < window_end || end == window_end && (!window_joins || hyphenated) {
            let own = self.own_width(text, fonts, (start..end, true), content_end)?;
            return Ok(measure(own + hyphen, false, true));
        }
        let width = hyphen + self.advance_before(start, window_end, content_end).total();
        let open_end = content_end > window_end
            && end > window_end
            && !self.keeps_line_end(text, (start, end), hyphenated);
        Ok(measure(width, open_end, window_joins))
    }

    /// Returns the advance of the glyphs of the line from `start` before `cut` while the line goes
    /// on past `cut`, so that those glyphs keep their kerning against the text after them, such
    /// as a tab. The line's own glyphs in its [`Self::start_window`], which ends at `window_end`,
    /// measure its start, the whole text's glyphs measure the rest, and tabs advance by nothing.
    fn advance_before(&self, start: u32, window_end: u32, cut: u32) -> Advance {
        let own = if window_end > start {
            let before = self
                .window_widths
                .partition_point(|&(cluster, _)| cluster < cut);
            before
                .checked_sub(1)
                .map_or(Advance::default(), |last| self.window_widths[last].1)
        } else {
            Advance::default()
        };
        if cut <= window_end {
            own
        } else {
            own.plus(self.content_advance(cut).minus(self.advance_at(window_end)))
        }
    }

    /// Shapes the text at the end of the line from `start` to `end` again and returns the width
    /// of the line's content with those glyphs, which `measure` began, and whether that width is
    /// exact, which it is when the whole line was shaped again or when the glyphs that measured it
    /// join on both sides.
    ///
    /// The text starts at the last shaped cluster boundary before `end` where the whole text's
    /// glyphs and the glyphs shaped again join, as the `unsafe_to_concat` flags of both tell,
    /// counting at most [`MAX_REACH`] clusters. When that boundary lies inside the line's
    /// [`Self::start_window`], the whole line is shaped again instead. Every other result is
    /// kept in [`Self::end_widths`], so that the lines that start before the same end shape it
    /// once.
    fn end_width(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        end: u32,
        content_end: u32,
        measure: &Measure,
    ) -> Result<(f64, bool), Error> {
        let key = (end, content_end);
        let kept = self
            .end_widths
            .get(&key)
            .copied()
            .filter(|kept| kept.offset >= measure.window_end && kept.offset > start);
        let kept = match kept {
            Some(kept) => Some(kept),
            None => self.shape_end(text, fonts, start, end, content_end, measure)?,
        };
        let Some(kept) = kept else {
            let own = self.own_width(text, fonts, (start..end, true), content_end)?;
            return Ok((own + measure.hyphen, true));
        };
        self.end_widths.insert(key, kept);
        let EndWidth { offset, own, joins } = kept;
        let exact = measure.joins && joins;
        let Some(own) = own else {
            return Ok((measure.width, exact));
        };
        let replaced = self
            .content_advance(content_end)
            .since(self.advance_at(offset));
        Ok((measure.width - replaced + own, exact))
    }

    /// Finds where [`Self::end_width`] shapes the end of the line from `start` to `end` again and
    /// shapes it, or returns `None` when that place lies inside the line's start window.
    fn shape_end(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        end: u32,
        content_end: u32,
        measure: &Measure,
    ) -> Result<Option<EndWidth>, Error> {
        let holding = self
            .boundaries
            .partition_point(|boundary| boundary.offset < end)
            .saturating_sub(1);
        let mut index = holding;
        loop {
            while index > 0 && holding - index + 1 < MAX_REACH && !self.boundaries[index].joins {
                index -= 1;
            }
            let Some(&boundary) = self.boundaries.get(index) else {
                return Ok(Some(EndWidth {
                    offset: end,
                    own: None,
                    joins: false,
                }));
            };
            if boundary.offset < measure.window_end || boundary.offset <= start {
                return Ok(None);
            }
            if content_end <= boundary.offset {
                return Ok(Some(EndWidth {
                    offset: boundary.offset,
                    own: None,
                    joins: boundary.joins,
                }));
            }
            let own = self.own_width(text, fonts, (boundary.offset..end, false), content_end)?;
            let joins = boundary.joins
                && (boundary.edge
                    || !self
                        .edge_glyphs
                        .iter()
                        .any(|glyph| glyph.cluster == boundary.offset && glyph.unsafe_to_concat));
            if joins || index == 0 || holding - index + 1 >= MAX_REACH {
                return Ok(Some(EndWidth {
                    offset: boundary.offset,
                    own: Some(own),
                    joins,
                }));
            }
            index -= 1;
        }
    }

    /// Returns where the start window of the line from `start` ends, shapes the window on its own
    /// into [`Self::window_glyphs`], and records in [`Self::window_widths`] the advance of its
    /// glyphs up to each of its shaped clusters.
    ///
    /// A line that starts inside a shaped cluster, or where HarfRust marks a break unsafe, can
    /// take other glyphs at its start than the whole text has there. Its start window is the
    /// text from `start` to the first shaped cluster boundary where the glyphs shaped on their
    /// own and the whole text's glyphs join, as the `unsafe_to_concat` flags of both tell,
    /// counting at most [`MAX_REACH`] clusters. The window is empty, ending at `start`, when the
    /// whole text's glyphs can be cut at `start`.
    fn start_window(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
    ) -> Result<u32, Error> {
        if self.keeps_glyphs(start) {
            return Ok(start);
        }
        if let Some(window) = self.window.as_ref().filter(|window| window.start == start) {
            return Ok(window.end);
        }
        let holding = self
            .boundaries
            .partition_point(|boundary| boundary.offset <= start)
            .saturating_sub(1);
        let last = self.boundaries.len().saturating_sub(1);
        let mut index = holding;
        let (end, joins) = loop {
            index = (index + 1).min(last);
            while index < last && index - holding < MAX_REACH && !self.boundaries[index].joins {
                index += 1;
            }
            let Some(&boundary) = self.boundaries.get(index) else {
                break (start, true);
            };
            let beyond = if boundary.edge {
                boundary.offset
            } else {
                self.boundaries
                    .get(index + 1)
                    .map_or(boundary.offset, |next| next.offset)
            };
            shape_alone(
                (&self.items, &self.formulas),
                text,
                fonts,
                (start..beyond, (None, None)),
                (true, false),
                &mut self.window_glyphs,
            )?;
            let mut at_boundary = self
                .window_glyphs
                .iter()
                .filter(|glyph| glyph.cluster == boundary.offset)
                .peekable();
            let joins = boundary.joins
                && (boundary.edge
                    || at_boundary.peek().is_some()
                        && !at_boundary.any(|glyph| glyph.unsafe_to_concat));
            if joins || index >= last || index - holding >= MAX_REACH {
                break (boundary.offset, joins);
            }
        };
        self.window_glyphs.retain(|glyph| glyph.cluster < end);
        self.window_widths.clear();
        self.window_widths
            .extend(self.window_glyphs.iter().map(|glyph| {
                (
                    glyph.cluster,
                    Advance {
                        high: glyph.x_advance,
                        low: 0.0,
                    },
                )
            }));
        self.window_widths
            .sort_unstable_by_key(|&(cluster, _)| cluster);
        let mut width = Advance::default();
        for (_, advance) in &mut self.window_widths {
            width.add(advance.high);
            *advance = width;
        }
        self.window = Some(StartWindow { start, end, joins });
        Ok(end)
    }

    /// Shapes `range`, which one item holds and which ends a candidate line, on its own into
    /// [`Self::edge_glyphs`] as [`Self::build_portions`] shapes it for a check, and returns the
    /// advance of its glyphs before `content_end`. `starts_line` tells whether the range also
    /// starts the line, which then takes the text around it that [`Self::line_context`] finds.
    fn own_width(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        (range, starts_line): (Range<u32>, bool),
        content_end: u32,
    ) -> Result<f64, Error> {
        let hyphenated = self.hyphenates(text, range.start, range.end);
        let context = if starts_line {
            self.line_context(text, (range.start, range.end), hyphenated)
        } else {
            (None, None)
        };
        shape_alone(
            (&self.items, &self.formulas),
            text,
            fonts,
            (range, context),
            (starts_line, hyphenated),
            &mut self.edge_glyphs,
        )?;
        Ok(content_width(&self.edge_glyphs, content_end))
    }

    /// Returns the end of the line that starts at `start` when no break opportunity fits, which is
    /// the last grapheme cluster boundary that fits inside the word whose content ends at
    /// `word.content_end`, or at that end, or the end of the first cluster when none fits. The
    /// search looks no further than [`MAX_REACH`] boundaries in a row whose content is too wide, as
    /// [`Self::check`] counts them. The line then takes the grapheme clusters right after its end,
    /// up to `word.end`, whose characters all hang, such as spaces or a soft hyphen, as long as its
    /// content still fits without a hyphen. When the glyphs that measure such a line cannot join,
    /// the line's own glyphs check it, at most [`MAX_REACH`] times per line. A cluster whose
    /// characters draw nothing, as [`hangs_invisibly`] tells, needs no check, since the line keeps
    /// the same content and, as [`Self::keeps_line_end`] tells, the same glyphs at its end. A line
    /// whose first cluster does not fit takes all of them, so that they hang instead of filling a
    /// line of their own. A line that cannot end where none fits, as [`Self::can_end_at`] tells,
    /// ends at [`Self::allowed_end`]. When none fits and `word.end` lies inside the first composed
    /// character sequence, the line ends at `word.end`. `length` is the length of the text.
    ///
    /// When `spaces_hang` is false, a space counts toward the width wherever it lies, and the line
    /// takes no space after its end. TextKit 2 so breaks a line that fits up to a soft hyphen in
    /// the word that it breaks but not with the hyphen drawn there, when the last no-break space
    /// after which the line fits comes after that soft hyphen or there is none. In Arial at 17
    /// points and 26 points wide, `"a\u{A0}b\u{AD}\u{A0}c"` ends its first line at the soft
    /// hyphen, and at 29 points after the second no-break space, while `"a\u{A0}b\u{AD}a"` ends it
    /// after the first no-break space at 26 points, as on macOS 27.0.1 (2026-12-18).
    #[expect(
        clippy::too_many_arguments,
        reason = "the break needs the line, the word it breaks, the width and whether spaces hang"
    )]
    fn cluster_break(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        length: u32,
        word: LineEnd,
        width: f64,
        spaces_hang: bool,
    ) -> Result<u32, Error> {
        let hanging =
            |character: char| hangs(character) && (spaces_hang || !character.is_whitespace());
        if word.content_end <= start {
            return Ok(self.allowed_end(word.end, length));
        }
        let first = self.next_cluster_end(start, word.content_end);
        self.candidates.clear();
        let mut scan = Scan::default();
        let mut content_end = start;
        let mut cluster_start = start;
        let mut offset = first;
        while !scan.ended() {
            if !text[bytes(&(cluster_start..offset))].chars().all(hanging) {
                content_end = offset;
            }
            cluster_start = offset;
            if !self.can_end_at(offset) {
                if offset >= word.content_end {
                    break;
                }
                offset = self.allowed_end(offset, word.content_end);
                continue;
            }
            let candidate = LineEnd {
                end: offset,
                content_end,
            };
            self.check(
                text,
                fonts,
                start,
                candidate,
                width,
                (EndKind::Opportunity, &mut scan),
            )?;
            if offset >= word.content_end {
                break;
            }
            offset = self.next_cluster_end(offset, word.content_end);
        }
        let fitting = self.last_fitting(text, fonts, start, width, EndKind::Opportunity)?;
        let mut end = fitting.unwrap_or_else(|| {
            let limit = if self.can_end_at(word.end) {
                word.end
            } else {
                length
            };
            self.allowed_end(first.min(limit), limit)
        });
        let content_end = if spaces_hang {
            self.content_end(text, start, end)
        } else {
            self.trim_end(text, start, end, hanging)
        };
        let mut checks = 0;
        while end < word.end {
            let next = self.next_cluster_end(end, word.end);
            if !self.can_end_at(next) || !text[bytes(&(end..next))].chars().all(hanging) {
                break;
            }
            if fitting.is_some() && !text[bytes(&(end..next))].chars().all(hangs_invisibly) {
                let candidate = LineEnd {
                    end: next,
                    content_end,
                };
                let fits =
                    match self.fits(text, fonts, start, candidate, width, EndKind::Opportunity)? {
                        (fit, true) => {
                            matches!(fit, Fit::Fits | Fit::TooWide { hyphen_only: true })
                        }
                        (_, false) if checks < MAX_REACH => {
                            checks += 1;
                            self.fits_own(text, fonts, start, candidate, None, width)?
                        }
                        (_, false) => false,
                    };
                if !fits {
                    break;
                }
            }
            end = next;
        }
        Ok(end)
    }

    /// Checks the ends right after no-break spaces that `spaces` has yet to check and that come
    /// before `candidate`, the next break opportunity that the search looks at, for the line that
    /// starts at `start`, as [`Self::check`] does, and moves `spaces` past them. The checks count
    /// in the scan of `spaces`, so they stop once that scan ends and never end the search.
    ///
    /// Of the ends whose lines hold the same content, only the last is checked, once, as the
    /// line that ends there fits when any of them does. That holds only while the whole text's
    /// glyphs can be cut at each of those ends without shaping again, as [`Self::is_safe`] tells,
    /// since the glyphs after an end can change how the content is shaped. An end at `candidate`
    /// itself stays for the search, which moves past it once it checks the opportunity there. No
    /// end past `hanging`, the tab where [`Self::hanging_skip`] lets the search skip ahead, is
    /// checked. Nor is an end whose content reaches at least as far as that of `candidate` or of
    /// `mandatory_end`, the end of the line where it must end, either of which ends the line
    /// later with no more content, when the glyphs can be cut at both ends. The content of these
    /// ends never shrinks along the text, so the check stops at the first such end, and `spaces`
    /// moves past it only once the search checks the opportunity after it.
    fn check_no_break_space_ends(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        start: u32,
        (candidate, mandatory_end, hanging): (LineEnd, LineEnd, Option<u32>),
        width: f64,
        spaces: &mut NoBreakSpaces,
    ) -> Result<(), Error> {
        let (reach, later) = if candidate.content_end <= mandatory_end.content_end {
            (candidate.content_end, candidate.end)
        } else {
            (mandatory_end.content_end, mandatory_end.end)
        };
        let before = |&(end, _): &(u32, [u32; 2])| {
            end < candidate.end && hanging.is_none_or(|hanging| end <= hanging)
        };
        while self
            .no_break_space_ends
            .get(spaces.next)
            .is_some_and(before)
            && !spaces.scan.ended()
        {
            self.read_content_after(text, candidate.content_end, mandatory_end);
            let ends = &self.no_break_space_ends[spaces.next..];
            let space = self.no_break_space_end(text, start, ends[0], spaces.partial);
            if space.content_end >= reach && self.is_safe(space.end) && self.is_safe(later) {
                break;
            }
            let limit = spaces.next + ends.partition_point(before);
            let partial = spaces.partial;
            let same = |&entry: &(u32, [u32; 2])| {
                self.no_break_space_end(text, start, entry, partial)
                    .content_end
                    <= space.content_end
            };
            if self.is_safe(space.end) {
                while self
                    .no_break_space_ends
                    .get(spaces.next..limit)
                    .and_then(<[_]>::first)
                    .is_some_and(|entry| self.is_safe(entry.0) && same(entry))
                {
                    let group_end = self.same_content_ends[spaces.next].min(limit);
                    spaces.next +=
                        self.no_break_space_ends[spaces.next..group_end].partition_point(same);
                }
            } else {
                spaces.next += 1;
            }
            let last = self.no_break_space_ends[spaces.next - 1];
            let space = self.no_break_space_end(text, start, last, spaces.partial);
            let checked = (EndKind::NoBreakSpace, &mut spaces.scan);
            self.check(text, fonts, start, space, width, checked)?;
        }
        Ok(())
    }

    /// Counts as read the text that tells whether the content of a line up to `mandatory_end`
    /// reaches `offset`, where the content of the line up to an earlier break opportunity ends.
    ///
    /// It does when a character that hangs nowhere, as [`can_hang`] and [`hangs_as_space`] tell,
    /// ends at `offset` or comes after it. That character is almost always the last one before
    /// `offset` or one of the next few, so only [`MAX_REACH`] characters after `offset` are
    /// searched for it, and all the text up to `mandatory_end` counts as read when none is found.
    fn read_content_after(&self, text: &str, offset: u32, mandatory_end: LineEnd) {
        let counts = |character: char| !can_hang(character) && !hangs_as_space(character);
        let (before, after) = text.split_at(index(offset));
        if before.chars().next_back().is_some_and(counts) {
            return;
        }
        let end = after
            .char_indices()
            .take(MAX_REACH)
            .find(|&(_, character)| counts(character))
            .map_or(mandatory_end.end, |(at, character)| {
                offset + offset_of(at + character.len_utf8())
            });
        self.read(end);
    }

    /// Returns the line end right after the no-break space of `entry`, an entry of
    /// [`Self::no_break_space_ends`], for the line that starts at `start` inside the grapheme
    /// cluster of `partial`, as [`Self::partial_cluster`] returns it.
    fn no_break_space_end(
        &self,
        text: &str,
        start: u32,
        (end, [content_end, spaces_start]): (u32, [u32; 2]),
        partial: Option<(u32, [bool; 2])>,
    ) -> LineEnd {
        self.read(end);
        let content_end = if self.must_break(text, end) && self.must_start_line(start) {
            self.content_end(text, start, end)
        } else {
            let from_start = |content_end: u32, which: usize| match partial {
                _ if content_end <= start => start,
                Some((cluster_end, kept)) if content_end == cluster_end && !kept[which] => start,
                _ => content_end,
            };
            from_start(content_end, 0).min(from_start(spaces_start, 1))
        };
        LineEnd { end, content_end }
    }

    /// Returns, for a line that starts inside a grapheme cluster at `start`, where that cluster
    /// ends and whether its characters from `start` on hold one that does not hang by [`hangs`]
    /// and one that does not hang by [`hangs_as_space`], or `None` for a line that starts at a
    /// grapheme cluster boundary.
    fn partial_cluster(&self, text: &str, start: u32) -> Option<(u32, [bool; 2])> {
        if self.analysis.is_grapheme_boundary(start) {
            return None;
        }
        let length = offset_of(text.len());
        let end = (start + 1..length)
            .find(|&offset| self.analysis.is_grapheme_boundary(offset))
            .unwrap_or(length);
        let characters = || text[bytes(&(start..end))].chars();
        Some((
            end,
            [!characters().all(hangs), !characters().all(hangs_as_space)],
        ))
    }

    /// Moves `content_ends` past each grapheme cluster in `range` that holds a character that
    /// does not hang, as [`hangs`] tells, for the first, and that does not hang as a space at a
    /// break, as [`hangs_as_space`] tells, for the second. `range` starts and ends at grapheme
    /// cluster boundaries.
    fn extend_content_ends(&self, text: &str, range: Range<u32>, content_ends: &mut [u32; 2]) {
        let mut kept = [false; 2];
        for (offset, character) in text[bytes(&range)].char_indices() {
            let at = range.start + offset_of(offset);
            if at > range.start && self.analysis.is_grapheme_boundary(at) {
                for (content_end, kept) in content_ends.iter_mut().zip(&mut kept) {
                    if *kept {
                        *content_end = at;
                    }
                    *kept = false;
                }
            }
            kept[0] |= !hangs(character);
            kept[1] |= !hangs_as_space(character);
        }
        for (content_end, kept) in content_ends.iter_mut().zip(kept) {
            if kept {
                *content_end = range.end;
            }
        }
    }

    /// Returns whether a line can end at `offset`, which it can at a boundary of the whole text's
    /// shaped clusters and at the first [`MAX_REACH`] grapheme cluster boundaries inside such a
    /// cluster, so that a fit check never shapes more than that many grapheme clusters of one
    /// shaped cluster again.
    fn can_end_at(&self, offset: u32) -> bool {
        self.boundary(offset)
            .is_none_or(|boundary| boundary.offset == offset || offset <= boundary.last_end)
    }

    /// Returns `offset` when a line can end there, and otherwise the first boundary after it that
    /// [`Self::ends_cluster`] lets a line end at and where [`Self::can_end_at`] holds, or `limit`
    /// when that boundary lies past `limit`. When the first [`MAX_REACH`] such ends that split no
    /// grapheme cluster all split a composed character sequence, the line ends at the first of
    /// them, so that the search takes a bounded number of steps.
    fn allowed_end(&self, offset: u32, limit: u32) -> u32 {
        let first = self.allowed_grapheme_end(offset, limit);
        let mut end = first;
        for _ in 0..MAX_REACH {
            if end >= limit || self.ends_cluster(end) {
                return end;
            }
            end = self.allowed_grapheme_end(self.next_cluster_end(end, limit), limit);
        }
        first
    }

    /// Returns `offset` when it is a grapheme cluster boundary where a line can end, and otherwise
    /// the first such boundary after it, which comes at the end of the shaped cluster that holds
    /// `offset` or later, or `limit` when that boundary lies past `limit`.
    fn allowed_grapheme_end(&self, offset: u32, limit: u32) -> u32 {
        let mut offset = offset;
        while offset < limit {
            if !self.can_end_at(offset) {
                let next = self
                    .boundaries
                    .partition_point(|boundary| boundary.offset <= offset);
                offset = self
                    .boundaries
                    .get(next)
                    .map_or(limit, |boundary| boundary.offset.min(limit));
            } else if self.ends_grapheme_cluster(offset) {
                break;
            } else {
                offset = self.next_grapheme_boundary(offset, limit);
            }
        }
        offset
    }

    /// Returns the first grapheme cluster boundary after `offset`, or `limit` when none comes
    /// before it.
    fn next_grapheme_boundary(&self, offset: u32, limit: u32) -> u32 {
        (offset + 1..limit)
            .find(|&offset| self.analysis.is_grapheme_boundary(offset))
            .unwrap_or(limit)
    }

    /// Returns the first grapheme cluster boundary after `offset` that [`Self::ends_cluster`]
    /// lets a line end at, or `limit` when none comes before it.
    fn next_cluster_end(&self, offset: u32, limit: u32) -> u32 {
        (offset + 1..limit)
            .find(|&offset| self.ends_cluster(offset))
            .unwrap_or(limit)
    }

    /// Returns whether a line that breaks inside a word can end at `offset`, which it can where
    /// [`Self::ends_grapheme_cluster`] holds, other than inside a composed character sequence, as
    /// [`Analysis::joins_cluster_before`] tells.
    fn ends_cluster(&self, offset: u32) -> bool {
        self.ends_grapheme_cluster(offset) && !self.analysis.joins_cluster_before(offset)
    }

    /// Returns whether `offset` is a grapheme cluster boundary other than one before a mark that
    /// stays with a tab, as [`Analysis::keeps_with_tab`] tells.
    fn ends_grapheme_cluster(&self, offset: u32) -> bool {
        self.analysis.is_grapheme_boundary(offset) && !self.analysis.keeps_with_tab(offset)
    }

    /// Returns whether the line from `start` to `end` draws the soft hyphen before `end` as a
    /// hyphen, which it does when `end` is a break opportunity before the end of the text.
    fn hyphenates(&self, text: &str, start: u32, end: u32) -> bool {
        text[bytes(&(start..end))].ends_with(SOFT_HYPHEN)
            && index(end) < text.len()
            && self
                .analysis
                .break_opportunities()
                .binary_search_by_key(&end, |opportunity| opportunity.offset)
                .is_ok()
    }

    /// Returns the glyphs that a line draws for the soft hyphen before `end`, which are those of
    /// the hyphen U+2010 in the soft hyphen's font, or of the hyphen-minus when the font lacks
    /// it.
    fn hyphen_glyphs(&mut self, fonts: &[FontInstance], end: u32) -> Result<&[ShapedGlyph], Error> {
        let soft_hyphen = end - offset_of(SOFT_HYPHEN.len_utf8());
        let item = &self.items[self
            .items
            .partition_point(|item| item.range.end <= soft_hyphen)];
        let font = usize::from(item.font);
        if self.hyphens[font].is_none() {
            let properties = SegmentProperties {
                direction: WritingDirection::LeftToRight,
                script: *b"Zyyy",
                language: None,
                font_run_start: 0,
                style_run_start: 0,
                font_run_follows_mark: false,
                text_starts_line: false,
            };
            let mut glyphs = Vec::new();
            for hyphen in ["\u{2010}", "-"] {
                glyphs.clear();
                shape::shape(
                    &fonts[font],
                    hyphen,
                    0..hyphen.len(),
                    &properties,
                    &mut glyphs,
                )
                .map_err(shaping_error)?;
                if glyphs.iter().all(|glyph| glyph.id != 0) {
                    break;
                }
            }
            for glyph in &mut glyphs {
                glyph.cluster = 0;
            }
            self.hyphens[font] = Some(glyphs);
        }
        Ok(self.hyphens[font].as_deref().unwrap_or_default())
    }

    /// Returns the advance of the whole text's glyphs up to `content_end`, counting all of the
    /// shaped cluster that holds the character before it, even when shaping left out the hanging
    /// characters that the cluster also covers.
    fn content_advance(&self, content_end: u32) -> Advance {
        let Some(last) = content_end.checked_sub(1) else {
            return Advance::default();
        };
        let next = self
            .boundaries
            .partition_point(|boundary| boundary.offset <= last);
        self.boundaries
            .get(next)
            .or(self.boundaries.last())
            .map_or(Advance::default(), |boundary| boundary.advance)
    }

    /// Returns the advance of the whole text's glyphs before `offset`, counting a cluster that
    /// `offset` falls inside as after it.
    fn advance_at(&self, offset: u32) -> Advance {
        self.boundary(offset)
            .map_or(Advance::default(), |boundary| boundary.advance)
    }

    /// Returns whether the whole text's glyphs can be cut at `offset` without shaping again.
    fn is_safe(&self, offset: u32) -> bool {
        self.boundary(offset)
            .is_some_and(|boundary| boundary.offset == offset && boundary.safe)
    }

    /// Returns whether a line that ends or starts at `offset` keeps the whole text's glyphs there.
    /// It keeps them where they can be cut without shaping again, as [`Self::is_safe`] tells, and
    /// at the start of a shaped cluster where no break opportunity lies, where a line ends only
    /// when it breaks a word.
    ///
    /// TextKit 2 draws such a line with the glyphs of the paragraph's shaping on both sides of the
    /// break and measures it with them. In Helvetica at 40 points and 105 points wide, the line
    /// `AVAV` of `AVAVAVAVAV` keeps the kerning of its last `V` against the `A` after it and is
    /// 94.92 points wide. In Geeza Pro at 53 points and 172 points wide, `می‌خواهیم` breaks before
    /// its last letter, and both lines keep the forms that join the two letters, so the first line
    /// is 166.76 points wide. Inside a shaped cluster, as inside the ligature of `fi`, TextKit 2
    /// shapes the line again (macOS 27.0.1, 2026-12-20).
    fn keeps_glyphs(&self, offset: u32) -> bool {
        self.boundary(offset).is_some_and(|boundary| {
            boundary.offset == offset
                && (boundary.safe
                    || self.analysis.is_grapheme_boundary(offset)
                        && self
                            .analysis
                            .break_opportunities()
                            .binary_search_by_key(&offset, |opportunity| opportunity.offset)
                            .is_err())
        })
    }

    /// Returns whether a line that starts at `start` starts a grapheme cluster and a shaped cluster.
    fn starts_cluster(&self, start: u32) -> bool {
        self.analysis.is_grapheme_boundary(start)
            && self
                .boundary(start)
                .is_some_and(|boundary| boundary.offset == start)
    }

    /// Returns whether the line from `start` keeps the whole text's glyphs at its end `end`, which
    /// it does where they can be cut and where [`Self::keeps_glyphs`] holds, unless the line starts
    /// inside a cluster, as [`Self::starts_cluster`] tells. A line that ends with at most
    /// [`MAX_REACH`] characters that hang and draw nothing, as [`hangs_invisibly`] tells, after
    /// which a shaped cluster starts, also keeps them where [`Self::keeps_glyphs`] holds before
    /// those characters. A soft hyphen counts among them only when the line is not `hyphenated`,
    /// since a line draws its hyphen otherwise.
    ///
    /// TextKit 2 shapes a line that starts inside a cluster again as a whole. In Helvetica at 40
    /// points and 106 points wide, `ddddfiAVAVAVAVAV` breaks inside the ligature of `fi`, and the
    /// next line, `iAVA`, is 83.03 points wide without the kerning of its last `A` against the `V`
    /// after it, while the line after that, `VAVA`, keeps the kerning and is 94.92 points wide. A
    /// line that starts at the U+200C of `"b \u{200C}AVAVAVAVAV"` at 95 points wide loses it the
    /// same way. A line that ends after a zero-width space keeps the kerning across it, so at 100
    /// points wide, the first line of `"AVAV\u{200B}AVAV"` keeps the kerning of its last `V`
    /// against the `A` after the space and is 94.92 points wide. At 95 points wide,
    /// `"AVAV\u{AD}AVAV"` breaks after its soft hyphen without drawing the hyphen, and its first
    /// line is as wide (macOS 27.0.1, 2026-12-20).
    fn keeps_line_end(&self, text: &str, (start, end): (u32, u32), hyphenated: bool) -> bool {
        self.is_safe(end)
            || self.starts_cluster(start)
                && (self.keeps_glyphs(end)
                    || !hyphenated
                        && self.starts_cluster(end)
                        && invisible_suffix(text, start..end)
                            .is_some_and(|suffix| self.keeps_glyphs(suffix)))
    }

    /// Returns where the text that the line from `start` to `end` is shaped with begins before
    /// `start` and ends after `end`, when the line keeps the whole text's glyphs at that edge though
    /// they cannot be cut there. That text is the shaped cluster on the other side of the edge, so
    /// that a line shaped again for its other edge keeps what that cluster gives the glyphs at
    /// this one, as [`Self::keeps_glyphs`] and [`Self::keeps_line_end`] tell. `hyphenated` tells
    /// whether the line draws the soft hyphen at its end.
    fn line_context(
        &self,
        text: &str,
        (start, end): (u32, u32),
        hyphenated: bool,
    ) -> (Option<u32>, Option<u32>) {
        let before = (!self.is_safe(start) && self.keeps_glyphs(start)).then(|| {
            let index = self
                .boundaries
                .partition_point(|boundary| boundary.offset < start);
            self.boundaries[index.saturating_sub(1)].offset
        });
        let after = (!self.is_safe(end) && self.keeps_line_end(text, (start, end), hyphenated))
            .then(|| {
                let index = self
                    .boundaries
                    .partition_point(|boundary| boundary.offset <= end);
                self.boundaries
                    .get(index)
                    .map_or(end, |boundary| boundary.offset)
            });
        (before, after)
    }

    fn boundary(&self, offset: u32) -> Option<&Boundary> {
        self.read(offset);
        let index = self
            .boundaries
            .partition_point(|boundary| boundary.offset <= offset);
        self.boundaries.get(index.checked_sub(1)?)
    }

    /// Collects the part of each item that the line in `range` holds, with its glyphs, and shapes
    /// a part again with `line_start` and `line_end` as the start and the end of its line, which
    /// draws the soft hyphen before that end as a hyphen when it is `hyphenated`.
    ///
    /// TextKit 2 places a mark that starts a line by the text after the line while it chooses
    /// where the line ends, and only the line that it draws stops at that end. In Arial at 17
    /// points, U+0591, U+2007 and U+05D0 in a right-to-left paragraph break after the mark at a
    /// width of 11 points, as the mark and U+2007 take 11.02 points with the mark moved, though
    /// they take 9.45 on the line that a width of 11.1 gives them. So the checks that choose where
    /// a line ends pass no line end, other than for a line that draws a hyphen, which moves the
    /// mark whatever follows the line, so that the check never measures the line narrower than it
    /// is drawn. [`Self::write_line`] passes the end that the checks chose. With a line end, a
    /// part is shaped again too when it holds the mark whose place the line's end decides, because
    /// no glyph of the item tells that. A part that stops before the end of its item holds such a
    /// mark when the line ends within the reach of a mark in the part, as
    /// [`shape::line_end_reach`] finds it, whether the item records that mark or the part starts
    /// the line with it.
    ///
    /// TextKit 2 also measures a mark that starts a line after a space where the paragraph's
    /// shaping puts it, beside the space, and moves it only on the line that it draws. A mark after
    /// U+200B, which starts a cluster of its own, stays in place on a line that starts at it. In
    /// Arial at 17 points and 24 points wide, `"ab \u{323}ab"` breaks after the space, and the
    /// second line keeps `b` though the mark moves it to 25.41 points. Marks that the font
    /// attaches to one another stay in place on that line, as [`shape::shape_line`] describes.
    ///
    /// TextKit 2 measures the line with the mark where it draws it when the line holds a tab,
    /// ends right before one or draws a hyphen. At 25 points wide, `"ab \u{301}ab\u{AD}cd"` draws
    /// no hyphen after `b`, because the hyphen would end at 27.72 points. At 42 points wide,
    /// `"abcd \u{301}abc\tx"` breaks before the tab. At 28 points wide, `"W \u{301}aa i\t!"` moves
    /// `i` to the tab's line, because `i` would end at 30.56 points. TextKit 2 does all of this on
    /// macOS 27.0.1 (2026-12-18). Arial attaches U+0301 to U+0308, so `"abcd \u{308}\u{301}abc\tx"`
    /// keeps the tab on its second line (macOS 27.0.1, 2026-12-19).
    ///
    /// So the checks pass the start of a line that starts inside a grapheme cluster only for such
    /// a line, as [`Self::checked_line_start`] tells, while [`Self::write_line`] passes it for
    /// every line. The parts of the items from that start through the mark that
    /// [`shape::leading_mark`] finds there are always shaped again, so the mark moves even where
    /// the text's glyphs can be cut before it, as before U+200C or U+2066.
    ///
    /// Any other part is shaped again where the whole text's glyphs cannot be cut at its start or
    /// its end, other than where [`Self::keeps_glyphs`] and [`Self::keeps_line_end`] hold and the
    /// part keeps them. A part shaped again for one edge of the line takes the text around the
    /// other edge that [`Self::line_context`] finds, as [`shape_with_context`] shapes it.
    fn build_portions(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        range: Range<u32>,
        (line_start, line_end): (Option<u32>, Option<u32>),
        hyphenated: bool,
    ) -> Result<(), Error> {
        self.portions.clear();
        self.reshaped.clear();
        let first = self
            .items
            .partition_point(|item| item.range.end <= range.start);
        let mark_end = line_start.and_then(|line_start| {
            let font = &fonts[usize::from(self.items.get(first)?.font)].font;
            shape::leading_mark(font, &text[index(line_start)..])
                .map(|(offset, mark, _)| line_start + offset_of(offset + mark.len_utf8()))
        });
        let context = if line_start.is_none() {
            self.line_context(text, (range.start, range.end), hyphenated)
        } else {
            (None, None)
        };
        for index in first..self.items.len() {
            let item = &self.items[index];
            if item.range.start >= range.end {
                break;
            }
            let start = item.range.start.max(range.start);
            let end = item.range.end.min(range.end);
            let line_end_places_mark = line_end.is_some()
                && if end == item.range.end {
                    item.line_end_mark.is_some_and(|(mark, _)| start <= mark)
                } else {
                    !self.is_safe(end)
                        && (item
                            .line_end_mark
                            .is_some_and(|(mark, reach)| start <= mark && end <= reach)
                            || start == range.start
                                && line_end_places_leading_mark(
                                    &fonts[usize::from(item.font)].font,
                                    text,
                                    bytes(&(start..end)),
                                ))
                };
            let reshapes_end = (end < item.range.end
                && !self.keeps_line_end(text, (range.start, end), hyphenated))
                || line_end_places_mark;
            let reshape = reshapes_end
                || line_start == Some(start)
                || mark_end.is_some_and(|mark_end| start < mark_end)
                || (start > item.range.start && !self.keeps_glyphs(start));
            let glyphs = if reshape {
                let first_glyph = self.reshaped.len();
                if let Some(formula) = item.formula {
                    let starts_line = start == range.start;
                    self.formulas
                        .shape(formula, start..end, starts_line, &mut self.reshaped);
                } else {
                    let context = if line_end_places_mark {
                        (None, None)
                    } else {
                        (
                            context.0.filter(|_| start == range.start),
                            context.1.filter(|_| end == range.end && !reshapes_end),
                        )
                    };
                    let instance = &fonts[usize::from(item.font)];
                    let shaping = (
                        &item.properties(),
                        &item.line((line_start, line_end), hyphenated),
                    );
                    if !shape_with_context(
                        instance,
                        text,
                        (start..end, context),
                        shaping,
                        &mut self.reshaped,
                    )? {
                        shape_text(instance, text, start..end, shaping, &mut self.reshaped)?;
                    }
                }
                first_glyph..self.reshaped.len()
            } else {
                cluster_slice(
                    &self.glyphs,
                    item.glyphs.clone(),
                    is_right_to_left(item.level),
                    start..end,
                )
            };
            self.portions.push(Portion {
                item: index,
                range: start..end,
                reshaped: reshape,
                glyphs,
            });
        }
        Ok(())
    }

    /// Lays out the line in `range` at `top`, drawing the soft hyphen at its end as a hyphen
    /// when it is `hyphenated` and taking its height from `line_height`, writes it, and returns
    /// the bottom of the line and the width of the line's content.
    #[expect(
        clippy::too_many_arguments,
        reason = "the line needs the paragraph's text, runs, fonts and style, and the writer"
    )]
    fn write_line(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        (fonts, formulas): (&[FontInstance], &[InlineFormula<'_>]),
        style: &ParagraphStyle,
        (range, hyphenated, line_height): (Range<u32>, bool, LineHeight),
        top: f64,
        writer: &mut Writer<'_>,
    ) -> Result<(f64, f64), Error> {
        let frame = self.line_frame(text, range.start, &line_height);
        let start = (!self.analysis.is_grapheme_boundary(range.start)).then_some(range.start);
        let ends = (start, Some(range.end));
        self.build_portions(text, fonts, range.clone(), ends, hyphenated)?;
        let content_end = if hyphenated {
            self.add_hyphen(fonts, range.end)?;
            range.end
        } else {
            self.content_end(text, range.start, range.end)
        };
        let direction = self.direction_at(range.start);
        let paragraph_level = u8::from(direction == WritingDirection::RightToLeft);
        self.find_separators(text, range.clone(), content_end, hyphenated);
        self.build_segments(paragraph_level, content_end);
        self.reorder();
        self.place_tabs(text, fonts, range.clone(), (content_end, hyphenated), frame)?;
        self.fill_utf16(text, range.clone());

        let alignment = if line_height == LineHeight::AfterEmptyParagraph {
            WritingDirection::LeftToRight
        } else if range.is_empty() {
            style.direction.unwrap_or(WritingDirection::LeftToRight)
        } else {
            direction
        };
        let (advance, content) = self.stage(fonts, formulas, (frame.width, alignment));
        let (ink_top, formula_box, scrolls) = self.measure_staged(frame.width);
        let (mut height, mut baseline, spacing) =
            line_height.measure((runs, fonts, self.table_metrics), style, top, formula_box);
        let overlap = self.lowest_ink - (baseline + f64::from(ink_top));
        if overlap > INK_TOLERANCE {
            let raise = (overlap - INK_TOLERANCE).ceil();
            baseline += raise;
            height += raise;
        }
        let mut lowest_ink = self.lowest_ink;
        for glyph in &mut self.staged_glyphs {
            if let Some((top, bottom)) = glyph.ink.as_mut() {
                lowest_ink = lowest_ink.max(baseline + f64::from(*bottom));
                *top = narrow(baseline + f64::from(*top));
                *bottom = narrow(baseline + f64::from(*bottom));
            }
        }
        for piece in &self.staged_pieces {
            lowest_ink = lowest_ink.max(baseline + f64::from(piece.depth));
        }
        let (content_left, content_right) = content.unwrap_or(match alignment {
            WritingDirection::LeftToRight => (0.0, 0.0),
            WritingDirection::RightToLeft => (advance, advance),
        });
        let placed = frame.width.is_finite() && !scrolls;
        let origin = if let Some(start) = self.staged_origin {
            frame.left + start
        } else if self.formulas.centered && placed {
            frame.left + (frame.width - (content_right - content_left)) / 2.0 - content_left
        } else if alignment == WritingDirection::RightToLeft && placed {
            frame.left + frame.width - content_right
        } else {
            frame.left - content_left
        };
        let right = if scrolls {
            (origin + content_right).min(frame.left + frame.width)
        } else {
            origin + content_right
        };
        let line = LineBox {
            top: narrow(top),
            height: narrow(height + spacing),
            baseline: narrow(baseline),
            left: narrow(origin + content_left),
            right: narrow(right),
            origin,
            direction,
            scrolls,
        };
        let staged_is_finite = self.staged_is_finite(origin, line.baseline);
        let line_is_finite = [
            line.top,
            line.height,
            line.top + line.height,
            line.baseline,
            line.left,
            line.right,
            narrow(origin),
            narrow(advance),
            narrow(origin + advance),
        ]
        .iter()
        .all(|value| value.is_finite());
        if !staged_is_finite || !line_is_finite {
            return Err(Error::InvalidPointSize);
        }
        self.lowest_ink = lowest_ink;
        writer.write(
            &line,
            (&self.staged_runs, &self.staged_glyphs),
            (&self.staged_pieces, &self.staged_rules),
            &self.utf16,
            range.start,
        )?;
        Ok((top + height + spacing, content_right - content_left))
    }

    /// Gives each tab of the line in `range`, whose content ends at `content_end`, the advance
    /// that [`tab_advances`] gives it from the line's own glyphs, keeping it in
    /// [`Self::tab_advances`]. The text between two tabs advances by the sum of its glyph
    /// advances rounded once, as the check of whether the line fits measures it, so that the
    /// tabs take the stops that the check found whichever glyphs it read. A tab past the last tab stop or past [`Self::most_placed_tabs`],
    /// which only a line that cannot end before it holds, advances by nothing.
    ///
    /// The tabs and whitespace at the end of the line's content, when they hold a tab, count toward
    /// the width of the line only as far as the end of `frame`, as in TextKit 2, which tabs that
    /// hang, tabs that start a line and the last tab of a right-to-left line can need. On a
    /// left-to-right line, such a tab or whitespace that no other content follows in visual order
    /// still moves the pen on past `frame`, as far as a finite width of the paragraph, so a tab
    /// still reaches its stop and whitespace that hangs after it starts there, as TextKit 2 selects
    /// them. Where rule L2 of UAX #9 puts other content after it, it moves the pen no further than
    /// the end of `frame`, so that content stays where it is. A hyphen that the line draws at its
    /// end, as `hyphenated` tells, is such content. On a line that holds a formula, none of them
    /// moves the pen past `frame`, because the box of a formula can move the line's start, and the
    /// stops do not move with it. The next tab in the text that no content follows takes back what
    /// it lost, so that tab still reaches its stop. They stay in [`Self::suffix`] for staging.
    fn place_tabs(
        &mut self,
        text: &str,
        fonts: &[FontInstance],
        range: Range<u32>,
        (content_end, hyphenated): (u32, bool),
        frame: Frame,
    ) -> Result<(), Error> {
        self.tab_advances.clear();
        self.suffix.range = content_end..content_end;
        let first = self.tabs.partition_point(|&tab| tab < range.start);
        let count = self.tabs[first..].partition_point(|&tab| tab < range.end);
        if count == 0 {
            return Ok(());
        }
        let right_to_left = self.direction_at(range.start) == WritingDirection::RightToLeft;
        let trailing_end = line_break_start(text, &(content_end..range.end));
        let trailing = if right_to_left && trailing_end > content_end {
            let to_end = self.measure(text, fonts, range.start, trailing_end, trailing_end)?;
            let to_content_end =
                self.measure(text, fonts, range.start, content_end, content_end)?;
            (to_end.width - to_end.hyphen) - (to_content_end.width - to_content_end.hyphen)
        } else {
            0.0
        };
        let tabs = &self.tabs[first..first + count];
        let suffix = self
            .tab_suffix(text, range.start, content_end)
            .unwrap_or(content_end);
        let mut sums = mem::take(&mut self.tab_before);
        sums.clear();
        sums.resize(tabs.len() + 1, Advance::default());
        let mut before_suffix = 0.0;
        for portion in &self.portions {
            let glyphs = if portion.reshaped {
                &self.reshaped[portion.glyphs.clone()]
            } else {
                &self.glyphs[portion.glyphs.clone()]
            };
            for glyph in glyphs {
                if glyph.cluster < content_end {
                    sums[tabs.partition_point(|&tab| tab < glyph.cluster)].add(glyph.x_advance);
                }
                if glyph.cluster < suffix {
                    before_suffix += glyph.x_advance;
                }
            }
        }
        self.tab_fields.clear();
        self.tab_fields.extend_from_slice(&sums);
        self.tab_before = sums;
        let mut widths = mem::take(&mut self.tab_widths);
        widths.clear();
        widths.resize(tabs.len(), 0.0);
        let placed = tabs.len().min(self.most_placed_tabs());
        let _ = tab_advances(
            self.line_tabs(text, range.start),
            &self.tab_fields[..=placed],
            trailing,
            right_to_left,
            &mut widths[..placed],
        );
        for (&tab, &advance) in tabs.iter().zip(&widths) {
            self.tab_advances.push((tab, advance));
            if tab < suffix {
                before_suffix += advance;
            }
        }
        self.tab_widths = widths;
        let width = frame.width + self.indents.past_box(frame);
        self.find_after_content(suffix);
        self.fill_suffix(
            suffix..content_end,
            (before_suffix, frame.width, width),
            !right_to_left && !hyphenated && !self.formulas.any_in(&range),
        );
        Ok(())
    }

    /// Puts in [`Self::suffix`] the tabs and whitespace in `range` at the end of the line's
    /// content, with the advances of the line's glyphs and of [`Self::tab_advances`], as
    /// [`Suffix::new`] takes them with `bounds`. They can move the pen past the line's box only
    /// when `past_box` tells so.
    fn fill_suffix(&mut self, range: Range<u32>, bounds: (f64, f64, f64), past_box: bool) {
        let mut clusters = mem::take(&mut self.suffix.clusters);
        clusters.clear();
        for portion in &self.portions {
            let glyphs = if portion.reshaped {
                &self.reshaped[portion.glyphs.clone()]
            } else {
                &self.glyphs[portion.glyphs.clone()]
            };
            clusters.extend(
                glyphs
                    .iter()
                    .filter(|glyph| range.contains(&glyph.cluster))
                    .map(|glyph| SuffixCluster::new(glyph.cluster, glyph.x_advance)),
            );
        }
        clusters.extend(
            self.tab_advances
                .iter()
                .filter(|&&(tab, _)| range.contains(&tab))
                .map(|&(tab, advance)| SuffixCluster::new(tab, advance)),
        );
        clusters.sort_by_key(|cluster| cluster.start);
        clusters.dedup_by(|cluster, previous| {
            let same = cluster.start == previous.start;
            if same {
                previous.moves += cluster.moves;
                previous.backward += cluster.backward;
            }
            same
        });
        let mut visual = mem::take(&mut self.visual_clusters);
        visual.clear();
        for &index in &self.order {
            let segment = &self.segments[index];
            let first = clusters.partition_point(|cluster| cluster.start < segment.range.start);
            let end = clusters.partition_point(|cluster| cluster.start < segment.range.end);
            if is_right_to_left(segment.level) {
                visual.extend((first..end).rev());
            } else {
                visual.extend(first..end);
            }
        }
        let mut tabs = mem::take(&mut self.tab_advances);
        self.suffix = Suffix::new(range, (clusters, &visual), bounds, &mut tabs, |at| {
            past_box && (self.at_paragraph_level(at) || self.follows_content(at))
        });
        self.tab_advances = tabs;
        self.visual_clusters = visual;
    }

    /// Records in [`Self::after_content`] whether each segment of the line comes after the rest of
    /// the line's content, which ends before `suffix`, in the visual order of [`Self::order`], so
    /// that no other content follows it.
    fn find_after_content(&mut self, suffix: u32) {
        self.after_content.clear();
        self.after_content.resize(self.segments.len(), false);
        let mut content_after = false;
        for &index in self.order.iter().rev() {
            let segment = &self.segments[index];
            let holds_content = !segment.trailing && segment.range.start < suffix;
            let reversed = is_right_to_left(segment.level);
            self.after_content[index] = !(content_after || (reversed && holds_content));
            content_after |= holds_content;
        }
    }

    /// Returns whether the character at `offset` comes after the rest of the line's content in
    /// visual order, as [`Self::find_after_content`] found it for the segment that holds it.
    fn follows_content(&self, offset: u32) -> bool {
        let segment = self
            .segments
            .partition_point(|segment| segment.range.end <= offset);
        self.after_content.get(segment).copied().unwrap_or(false)
    }

    /// Returns whether the character at `offset` of a left-to-right line takes the paragraph's
    /// level, because the analysis resolved it so or rule L1 gives it that level, as
    /// [`Self::find_separators`] found it. Among the tabs and whitespace at the end of the line's
    /// content, such a character comes after the rest of the content in visual order, which
    /// [`Self::follows_content`] finds for the others.
    fn at_paragraph_level(&self, offset: u32) -> bool {
        let separator = self.separators[self
            .separators
            .partition_point(|separator| separator.end <= offset)..]
            .first();
        separator.is_some_and(|separator| separator.start <= offset) || self.level_at(offset) == 0
    }

    /// Draws the soft hyphen before `end`, where the line ends, as a hyphen, putting the
    /// hyphen's glyphs in place of the soft hyphen's at the logical end of the line's last
    /// portion.
    fn add_hyphen(&mut self, fonts: &[FontInstance], end: u32) -> Result<(), Error> {
        let soft_hyphen = end - offset_of(SOFT_HYPHEN.len_utf8());
        self.hyphen_glyphs(fonts, end)?;
        let Some(portion) = self.portions.last_mut() else {
            return Ok(());
        };
        if !portion.reshaped {
            let first = self.reshaped.len();
            self.reshaped
                .extend_from_slice(&self.glyphs[portion.glyphs.clone()]);
            portion.glyphs = first..self.reshaped.len();
            portion.reshaped = true;
        }
        let item = &self.items[portion.item];
        let Some(hyphen) = self.hyphens[usize::from(item.font)].as_deref() else {
            return Ok(());
        };
        let count = self.reshaped.len();
        self.reshaped.retain(|glyph| glyph.cluster != soft_hyphen);
        portion.glyphs.end -= count - self.reshaped.len();
        let at = if is_right_to_left(item.level) {
            portion.glyphs.start
        } else {
            portion.glyphs.end
        };
        self.reshaped.splice(
            at..at,
            hyphen.iter().map(|glyph| ShapedGlyph {
                cluster: soft_hyphen,
                ..*glyph
            }),
        );
        portion.glyphs.end += hyphen.len();
        Ok(())
    }

    /// Returns whether the empty line at the end of `text` takes the font of the character before
    /// the text's last line end, as the module docs describe, given where the last line starts
    /// and whether its content fits the width.
    fn empty_line_takes_font_before(
        &self,
        text: &str,
        runs: &[StyleRun],
        fonts: &[FontInstance],
        style: &ParagraphStyle,
        (last_start, fits): (u32, bool),
    ) -> bool {
        let paragraphs = self.analysis.paragraph_directions();
        let index_of_last =
            paragraphs.partition_point(|paragraph| paragraph.range.end <= last_start);
        let content_end = text
            .char_indices()
            .next_back()
            .map_or(0, |(offset, _)| offset);
        let content = text.get(index(last_start)..content_end).unwrap_or_default();
        let font = runs
            .get(runs.partition_point(|run| run.range.end <= last_start))
            .and_then(|run| fonts.get(usize::from(run.font)));
        fits && font.is_some_and(|instance| {
            decimal(instance.point_size) * decimal(instance.matrix.d)
                >= f64::from(EMPTY_LINE_FONT_MINIMUM_SIZE)
        }) && paragraphs
            .get(index_of_last)
            .is_some_and(|paragraph| paragraph.range.start == last_start)
            && style.minimum_line_height <= 0.0
            && style.direction != Some(WritingDirection::RightToLeft)
            && content.chars().nth(EMPTY_LINE_FONT_REACH).is_none()
            && content.chars().all(|character| {
                font.is_some_and(|instance| keeps_font_before_line_end(&instance.font, character))
            })
            && has_one_style(runs, last_start..offset_of(content_end))
    }

    /// Returns the part of a paragraph from `start`, which starts the paragraph or follows U+0085,
    /// up to the end of the next U+0085 or of the paragraph, with the direction of its lines.
    /// `before` is the part that this returned before `start`.
    ///
    /// When the paragraph's direction is not `natural`, every line takes it. Otherwise TextKit 2
    /// resolves the paragraph's direction from its text before the first U+0085 alone, by the first
    /// strong character that rule P2 of UAX #9 finds there, and runs left to right without one.
    /// When that direction is right to left, it resolves the text after each U+0085 the same way,
    /// and otherwise all of the paragraph runs left to right. In Arial at 17 points on a line 10
    /// points wide, U+0591 alone on its line moves after U+05D0 and U+0085 when `a` follows it, and
    /// stays in place when U+05D0 does, as it stays in a right-to-left paragraph.
    fn line_part(&self, text: &str, start: u32, natural: bool, before: LinePart) -> LinePart {
        let paragraphs = self.analysis.paragraph_directions();
        let Some(paragraph) =
            paragraphs.get(paragraphs.partition_point(|paragraph| paragraph.range.end <= start))
        else {
            return LinePart {
                end: offset_of(text.len()),
                ..LinePart::default()
            };
        };
        let end = text[index(start)..index(paragraph.range.end)]
            .find('\u{85}')
            .map_or(paragraph.range.end, |found| {
                start + offset_of(found + '\u{85}'.len_utf8())
            });
        let resolved = || {
            first_strong_direction(&text[index(start)..index(end)])
                .unwrap_or(WritingDirection::LeftToRight)
        };
        let (direction, first) =
            if !natural || start == paragraph.range.start && end == paragraph.range.end {
                (paragraph.direction, paragraph.direction)
            } else if start == paragraph.range.start {
                let first = resolved();
                (first, first)
            } else if before.first == WritingDirection::RightToLeft {
                (resolved(), before.first)
            } else {
                (WritingDirection::LeftToRight, before.first)
            };
        LinePart {
            direction,
            first,
            end,
        }
    }

    /// Returns the box of the line that starts at `start`, between the indents of the paragraph
    /// style, as the module docs describe.
    fn frame(&self, text: &str, start: u32) -> Frame {
        self.indents.frame(starts_paragraph(text, start))
    }

    /// Returns the box of the line that starts at `start` with `height`, which covers the whole
    /// width for the empty line after a last paragraph that holds nothing but a line end.
    fn line_frame(&self, text: &str, start: u32, height: &LineHeight) -> Frame {
        if matches!(height, LineHeight::AfterEmptyParagraph) {
            Frame {
                left: 0.0,
                width: self.indents.width,
            }
        } else {
            self.frame(text, start)
        }
    }

    /// Returns the most tabs that a line places, which is [`MAX_LINE_TABS`] or, without a default
    /// tab interval, the number of tab stops when that is less and no glyph of the paragraph
    /// advances backward. Each tab then moves the pen past a stop that no later tab can take
    /// again, while a glyph with a negative advance can move the pen back before a stop that a
    /// later tab then takes again. It is at least 1, for a tab that starts a line without a stop
    /// past it.
    fn most_placed_tabs(&self) -> usize {
        if self.tab_interval > 0.0 || self.advances_back {
            MAX_LINE_TABS
        } else {
            self.tab_stops.len().clamp(1, MAX_LINE_TABS)
        }
    }

    /// Returns the tab stops of the line that starts at `start`.
    fn line_tabs(&self, text: &str, start: u32) -> LineTabs<'_> {
        LineTabs {
            stops: &self.tab_stops,
            maxima: &self.tab_stop_maxima,
            interval: self.tab_interval,
            origin: self.frame(text, start).left,
            opens_line: text.as_bytes().get(index(start)) == Some(&b'\t'),
        }
    }

    /// Returns the direction of the paragraph that holds `offset`, or of the last paragraph at the
    /// end of the text, as TextKit 2 gives the empty line after a line end the direction of the
    /// text before it.
    fn direction_at(&self, offset: u32) -> WritingDirection {
        let paragraphs = self.analysis.paragraph_directions();
        let index = paragraphs.partition_point(|paragraph| paragraph.range.end <= offset);
        paragraphs
            .get(index)
            .or(paragraphs.last())
            .map_or(WritingDirection::LeftToRight, |paragraph| {
                paragraph.direction
            })
    }

    /// Collects the ranges of the line in `range` that rule L1 gives the paragraph's level,
    /// taking each grapheme cluster as a whole, and gives that level to the whitespace that
    /// hangs from `content_end` on too. When the line is `hyphenated`, the soft hyphen at its
    /// end keeps its level, so that the hyphen follows the text before it, as in TextKit 2.
    fn find_separators(
        &mut self,
        text: &str,
        range: Range<u32>,
        content_end: u32,
        hyphenated: bool,
    ) {
        self.separators.clear();
        let classes = CodePointMapData::<BidiClass>::new();
        let mut whitespace_start = None;
        let mut cluster_start = range.start;
        let mut reset = Reset::Whitespace;
        for (index, character) in text[bytes(&range)].char_indices() {
            let offset = range.start + offset_of(index);
            if offset > range.start && self.analysis.is_grapheme_boundary(offset) {
                reset.apply(
                    cluster_start..offset,
                    &mut whitespace_start,
                    &mut self.separators,
                );
                cluster_start = offset;
                reset = Reset::Whitespace;
            }
            reset = reset.max(Reset::of(classes.get(character)));
        }
        if cluster_start < range.end {
            let reset = if hyphenated { Reset::Content } else { reset };
            reset.apply(
                cluster_start..range.end,
                &mut whitespace_start,
                &mut self.separators,
            );
        }
        let trailing = whitespace_start.map_or(content_end, |start| start.min(content_end));
        while self
            .separators
            .last()
            .is_some_and(|separator| separator.start >= trailing)
        {
            self.separators.pop();
        }
        if trailing < range.end {
            push_merged(&mut self.separators, trailing..range.end);
        }
    }

    /// Splits the line's portions into segments of one level each, after rule L1, and ends a
    /// segment where the content of the line ends at `content_end`.
    fn build_segments(&mut self, paragraph_level: u8, content_end: u32) {
        self.segments.clear();
        for index in 0..self.portions.len() {
            let portion = &self.portions[index];
            let item = &self.items[portion.item];
            if let Some(formula) = item.formula {
                self.build_formula_segments(index, formula, content_end);
                continue;
            }
            let mut start = portion.range.start;
            while start < portion.range.end {
                let separator = self.separators.get(
                    self.separators
                        .partition_point(|separator| separator.end <= start),
                );
                let (mut end, level) = match separator {
                    Some(separator) if separator.start <= start => {
                        (separator.end.min(portion.range.end), paragraph_level)
                    }
                    Some(separator) => (separator.start.min(portion.range.end), item.level),
                    None => (portion.range.end, item.level),
                };
                if start < content_end {
                    end = end.min(content_end);
                }
                let source = if portion.reshaped {
                    &self.reshaped
                } else {
                    &self.glyphs
                };
                let glyphs = cluster_slice(
                    source,
                    portion.glyphs.clone(),
                    is_right_to_left(item.level),
                    start..end,
                );
                self.segments.push(Segment {
                    portion: index,
                    range: start..end,
                    level,
                    glyphs,
                    trailing: start >= content_end,
                });
                start = end;
            }
        }
    }

    /// Adds the segments of portion `index`, which holds pieces of `formula`, as the content
    /// inside the formula's isolate at the content's level and the U+2066 and U+2069 that the
    /// portion holds at the levels that the analysis resolved for them. The isolate characters
    /// have no glyphs, but their levels keep formulas side by side in the order of the text
    /// around them, as two words would be.
    fn build_formula_segments(&mut self, index: usize, formula: usize, content_end: u32) {
        let portion = &self.portions[index];
        let formula = &self.formulas.held[formula];
        let (range, glyphs) = (portion.range.clone(), portion.glyphs.clone());
        let segment = |range: Range<u32>, level: u8, glyphs: Range<usize>| Segment {
            portion: index,
            trailing: range.start >= content_end,
            range,
            level,
            glyphs,
        };
        let content = range.start.max(formula.content.start)..range.end.min(formula.content.end);
        let start = (range.start == formula.range.start && range.start < formula.content.start)
            .then(|| {
                let isolate = range.start..formula.content.start;
                segment(
                    isolate,
                    self.level_at(range.start),
                    glyphs.start..glyphs.start,
                )
            });
        let end = (range.end == formula.range.end && formula.content.end < range.end).then(|| {
            let isolate = formula.content.end..range.end;
            segment(
                isolate,
                self.level_at(formula.content.end),
                glyphs.end..glyphs.end,
            )
        });
        let content = segment(content, formula.level, glyphs);
        self.segments.extend(start);
        self.segments.push(content);
        self.segments.extend(end);
    }

    /// Puts the line's segments in visual order by rule L2.
    fn reorder(&mut self) {
        self.order.clear();
        self.order.extend(0..self.segments.len());
        let levels = || self.segments.iter().map(|segment| segment.level);
        let highest = levels().max().unwrap_or(0);
        let Some(lowest_odd) = levels().filter(|level| level % 2 == 1).min() else {
            return;
        };
        for level in (lowest_odd..=highest).rev() {
            let mut index = 0;
            while index < self.order.len() {
                let reaches = |index: usize| {
                    self.order
                        .get(index)
                        .is_some_and(|&segment| self.segments[segment].level >= level)
                };
                if reaches(index) {
                    let mut end = index + 1;
                    while reaches(end) {
                        end += 1;
                    }
                    self.order[index..end].reverse();
                    index = end;
                } else {
                    index += 1;
                }
            }
        }
    }

    /// Records the UTF-16 offset from the start of the line in `range` of each of its bytes and
    /// of its end.
    fn fill_utf16(&mut self, text: &str, range: Range<u32>) {
        self.utf16.clear();
        self.line_start = range.start;
        let mut units = 0;
        for character in text[bytes(&range)].chars() {
            self.utf16
                .extend(std::iter::repeat_n(units, character.len_utf8()));
            units += 1 + u32::from(character > '\u{FFFF}');
        }
        self.utf16.push(units);
    }

    /// Returns the top of the ink of the staged line, which its formula pieces' boxes reach too,
    /// the largest height and depth of those boxes, and whether one of them scrolls sideways
    /// because it is wider than `width`, which it marks so.
    fn measure_staged(&mut self, width: f64) -> (f32, (f32, f32), bool) {
        let mut ink_top = self
            .staged_glyphs
            .iter()
            .filter_map(|glyph| glyph.ink)
            .fold(f32::INFINITY, |highest, (top, _)| highest.min(top));
        let mut formula_box = (0.0_f32, 0.0_f32);
        let mut scrolls = false;
        for piece in &mut self.staged_pieces {
            ink_top = ink_top.min(-piece.height);
            formula_box = (
                formula_box.0.max(piece.height),
                formula_box.1.max(piece.depth),
            );
            piece.scrolls = !fits_width(piece.right - piece.left, width);
            scrolls |= piece.scrolls;
        }
        (ink_top, formula_box, scrolls)
    }

    /// Returns whether every position of the staged line's glyphs, formula pieces and rules is
    /// finite once the line starts at `origin` and its baseline lies at `baseline`.
    fn staged_is_finite(&self, origin: f64, baseline: f32) -> bool {
        self.staged_glyphs.iter().all(|glyph| {
            narrow(origin + glyph.pen).is_finite()
                && (narrow(glyph.pen) + glyph.x_offset).is_finite()
                && glyph
                    .ink
                    .is_none_or(|(top, bottom)| top.is_finite() && bottom.is_finite())
        }) && self.staged_pieces.iter().all(|piece| {
            narrow(origin + piece.left).is_finite()
                && narrow(origin + piece.right).is_finite()
                && (baseline - piece.height).is_finite()
                && (baseline + piece.depth).is_finite()
        }) && self
            .staged_rules
            .iter()
            .all(|rule| narrow(origin + rule.x).is_finite() && (baseline + rule.y).is_finite())
    }

    /// Places the glyphs of the line's segments in visual order from x = 0 with their ink measured
    /// down from the baseline, splits them into glyph runs, and returns the line's advance with the
    /// left and right of its content, or `None` for the content when all of it hangs. `line` gives
    /// the width of the line's box and the direction that aligns the line, which place the tag of
    /// a display formula.
    ///
    /// The content reaches from the pen position where its first segment in visual order starts to
    /// where its last one ends, which leaves out the whitespace that hangs at the visual end.
    /// Taking pen positions instead of each segment's extent keeps the edges the same however style
    /// runs split the content, even when a glyph has a negative advance. The content's end also
    /// leaves out how far the tabs at the end of a left-to-right line reach past the line's box, as
    /// [`Suffix`] keeps it, because rule L1 of UAX #9 puts them last in visual order.
    fn stage(
        &mut self,
        fonts: &[FontInstance],
        formulas: &[InlineFormula<'_>],
        line: (f64, WritingDirection),
    ) -> (f64, Option<(f64, f64)>) {
        self.staged_runs.clear();
        self.staged_glyphs.clear();
        self.staged_pieces.clear();
        self.staged_rules.clear();
        self.staged_origin = None;
        let (mut pen, mut content_pen) = (0.0, 0.0);
        let mut content: Option<(f64, f64)> = None;
        for position in 0..self.order.len() {
            let index = self.order[position];
            let formula = self.items[self.portions[self.segments[index].portion].item].formula;
            let (advance, inside) = match formula {
                Some(formula) => {
                    let advance = self.stage_formula(fonts, formulas, (index, formula), pen, line);
                    (advance, advance)
                }
                None => self.stage_segment(fonts, index, (pen, content_pen)),
            };
            if !self.segments[index].trailing {
                content = Some((
                    content.map_or(content_pen, |(first, _)| first),
                    content_pen + inside,
                ));
            }
            pen += advance;
            content_pen += inside;
        }
        let content = content.map(|(first, last)| (first.min(last), first.max(last)));
        let content = self.staged_pieces.iter().fold(content, |content, piece| {
            Some(content.map_or((piece.left, piece.right), |(left, right)| {
                (left.min(piece.left), right.max(piece.right))
            }))
        });
        (pen, content)
    }

    /// Places the glyphs of segment `index` in visual order from x = `pen`, which lies at
    /// `content_pen` without what the glyphs before it reach past the line's box, splits them into
    /// glyph runs, and returns their advance with the part of it that lies inside the box, as
    /// [`Suffix`] tells.
    fn stage_segment(
        &mut self,
        fonts: &[FontInstance],
        index: usize,
        (pen, content_pen): (f64, f64),
    ) -> (f64, f64) {
        let segment = &self.segments[index];
        let portion = &self.portions[segment.portion];
        let item = &self.items[portion.item];
        let source = if portion.reshaped {
            &self.reshaped
        } else {
            &self.glyphs
        };
        let glyphs = &source[segment.glyphs.clone()];
        let right_to_left = is_right_to_left(segment.level);
        let reversed = right_to_left != is_right_to_left(item.level);
        let visual = |position: usize| {
            if reversed {
                glyphs.len() - 1 - position
            } else {
                position
            }
        };
        group_clusters(
            &mut self.clusters,
            &self.analysis,
            (0..glyphs.len()).map(|position| glyphs[visual(position)].cluster),
            right_to_left,
            segment.range.start,
        );
        let cluster_end = |index: usize| {
            let next = if right_to_left {
                index.checked_sub(1)
            } else {
                Some(index + 1)
            };
            next.and_then(|next| self.clusters.get(next))
                .map_or(segment.range.end, |&(start, _)| start)
        };

        let instance = &fonts[usize::from(item.font)];
        let mut chunk: Option<Chunk> = None;
        let (mut advance, mut kept) = (0.0, 0.0);
        let mut position = 0;
        for (cluster, &(cluster_start, count)) in self.clusters.iter().enumerate() {
            let end = cluster_end(cluster);
            let mut clipped_end = None;
            for nth in 0..count {
                let glyph = &glyphs[visual(position + nth)];
                let info = glyph_info(&mut self.glyph_info, instance, item.font, glyph.id);
                let same_run = chunk.as_ref().is_some_and(|chunk| {
                    chunk.color == info.color
                        && (nth > 0
                            || self.utf16_at(chunk.range.end.max(end))
                                - self.utf16_at(chunk.range.start.min(cluster_start))
                                <= MAX_RUN_UNITS)
                });
                if !same_run {
                    if let Some(chunk) = chunk.take() {
                        let end = self.staged_glyphs.len();
                        self.staged_runs.push(chunk.into_run(item, segment, end));
                    }
                    let clipped_end =
                        *clipped_end.get_or_insert_with(|| self.clipped_end(cluster_start, end));
                    chunk = Some(Chunk {
                        range: cluster_start..clipped_end,
                        color: info.color,
                        first_glyph: self.staged_glyphs.len(),
                    });
                } else if let Some(chunk) = chunk.as_mut().filter(|_| nth == 0) {
                    chunk.range.start = chunk.range.start.min(cluster_start);
                    chunk.range.end = chunk.range.end.max(end);
                }
                let ink = info.ink_below(-glyph.y_offset);
                let (x_advance, inside) = self.suffix.spend(
                    glyph.cluster,
                    self.tab_advances
                        .binary_search_by_key(&glyph.cluster, |&(tab, _)| tab)
                        .ok()
                        .filter(|_| nth == 0)
                        .map_or(glyph.x_advance, |found| self.tab_advances[found].1),
                );
                self.staged_glyphs.push(StagedGlyph {
                    id: glyph.id,
                    cluster: cluster_start,
                    cluster_end: end,
                    starts_cluster: nth == 0,
                    pen: pen + advance,
                    content_pen: content_pen + kept,
                    x_offset: glyph.x_offset,
                    advance: x_advance,
                    inside,
                    y_offset: glyph.y_offset,
                    ink,
                });
                advance += x_advance;
                kept += inside;
            }
            position += count;
        }
        if let Some(chunk) = chunk {
            let end = self.staged_glyphs.len();
            self.staged_runs.push(chunk.into_run(item, segment, end));
        }
        (advance, kept)
    }

    /// Places the pieces of the held formula `formula` that segment `index` holds from x = `pen`,
    /// with the glyphs and rules of each piece, and returns their advance.
    ///
    /// The glyphs of a piece form a glyph run for each font instance, text style and kind of
    /// glyph, color or outline, and each glyph's cluster is the piece's text, so a glyph run can
    /// hold all of the piece's glyphs of its font whatever their order in the formula. The piece
    /// of a display formula with a tag holds its rows and their tags where [`place_rows`] puts
    /// them on a line of the width and direction that `line` gives, and the line starts where that
    /// places the formula.
    fn stage_formula(
        &mut self,
        fonts: &[FontInstance],
        formulas: &[InlineFormula<'_>],
        (index, formula): (usize, usize),
        pen: f64,
        line: (f64, WritingDirection),
    ) -> f64 {
        let segment = &self.segments[index];
        let (level, trailing) = (segment.level, segment.trailing);
        let reshaped = self.portions[segment.portion].reshaped;
        let glyphs = segment.glyphs.clone();
        let held = &self.formulas.held[formula];
        let (input, formula_text) = (&formulas[held.input], held.utf16.clone());
        let held_pieces = held.pieces.clone();
        let mut advance = 0.0;
        for position in glyphs {
            let glyph = if reshaped {
                &self.reshaped[position]
            } else {
                &self.glyphs[position]
            };
            let pen = pen + advance;
            advance += glyph.x_advance;
            let left = pen + f64::from(glyph.x_offset);
            let pieces = &self.formulas.pieces[held_pieces.clone()];
            let Ok(found) = pieces.binary_search_by_key(&glyph.cluster, |piece| piece.range.start)
            else {
                continue;
            };
            let piece = &pieces[found];
            let (range, width) = (piece.range.clone(), piece.width);
            let mut extent = (piece.height, piece.depth);
            let laid_out = &input.layout.pieces[piece.place];
            let rows = (!input.layout.rows.is_empty())
                .then(|| place_rows(&input.layout.rows, width, line, self.formulas.centered));
            if let Some(rows) = &rows {
                self.staged_origin = Some(rows.formula - left);
            }
            let first_run = self.staged_runs.len();
            let first_rule = self.staged_rules.len();
            let run_end = self.clipped_end(range.start, range.end);
            self.formula_glyphs.clear();
            self.formula_glyphs.extend(laid_out.glyphs.clone());
            if rows.is_some() {
                self.formula_glyphs
                    .extend(laid_out.glyphs.end..input.layout.glyphs.len());
            }
            let origin = f64::from(laid_out.left);
            let offset = |part: Option<&PlacedPart>| {
                part.map_or((left - origin, 0.0), |part| {
                    (left - origin + part.x, part.y)
                })
            };
            let place = |glyph: usize| {
                let (x, y) = offset(rows.as_ref().and_then(|rows| rows.part_of_glyph(glyph)));
                let math = &input.layout.glyphs[glyph];
                (x + f64::from(math.x), y + math.y)
            };
            let clusters = (range.start..run_end, range.end);
            self.stage_formula_glyphs(fonts, input, (level, trailing), clusters, place);
            let rules = if rows.is_some() {
                laid_out.rules.start..input.layout.rules.len()
            } else {
                laid_out.rules.clone()
            };
            for index in rules {
                let (x, y) = offset(rows.as_ref().and_then(|rows| rows.part_of_rule(index)));
                let rule = &input.layout.rules[index];
                self.staged_rules.push(StagedRule {
                    x: x + f64::from(rule.x),
                    y: y + rule.y,
                    width: rule.width,
                    height: rule.height,
                });
            }
            let mut edges = (pen, left + width);
            if let Some(rows) = &rows {
                edges = (
                    edges.0.min(left + rows.tags.0),
                    edges.1.max(left + rows.tags.1),
                );
                extent = (
                    extent.0.max(rows.extent.0),
                    (extent.1 + rows.shift).max(rows.extent.1),
                );
            }
            self.staged_pieces.push(StagedPiece {
                identity: input.identity,
                formula_text: formula_text.clone(),
                range,
                left: edges.0,
                right: edges.1,
                height: extent.0,
                depth: extent.1,
                runs: first_run..self.staged_runs.len(),
                rules: first_rule..self.staged_rules.len(),
                rule_color: input.rule_color,
                scrolls: false,
            });
        }
        advance
    }

    /// Stages the glyphs of `input` that [`Self::formula_glyphs`] lists, in a segment of the bidi
    /// level and the trailing state that `segment` gives, as glyph runs over the range that
    /// `clusters` gives with the end of the cluster that every glyph shares. `place` gives the x of
    /// each glyph's origin from the line's start and its y below the baseline.
    ///
    /// The glyphs form a glyph run for each font instance, text style and kind of glyph, color or
    /// outline, in the order of those keys.
    fn stage_formula_glyphs(
        &mut self,
        fonts: &[FontInstance],
        input: &InlineFormula<'_>,
        (level, trailing): (u8, bool),
        (range, cluster_end): (Range<u32>, u32),
        place: impl Fn(usize) -> (f64, f32),
    ) {
        let style = |glyph: usize| {
            if input.layout.glyphs[glyph].error {
                input.error_style
            } else {
                input.style
            }
        };
        self.formula_glyphs
            .sort_by_key(|&glyph| (input.glyph_fonts[glyph], style(glyph)));
        let first_run = self.staged_runs.len();
        for (nth, &glyph) in self.formula_glyphs.iter().enumerate() {
            let math = &input.layout.glyphs[glyph];
            let (x, y) = place(glyph);
            let font = input.glyph_fonts[glyph];
            let instance = &fonts[usize::from(font)];
            let info = glyph_info(&mut self.glyph_info, instance, font, math.id);
            let key = (font, style(glyph), info.color);
            let continues = self.staged_runs[first_run..]
                .last()
                .is_some_and(|last| (last.font, last.style, last.color) == key);
            if !continues {
                self.staged_runs.push(StagedRun {
                    font,
                    style: key.1,
                    level,
                    color: info.color,
                    range: range.clone(),
                    glyphs: self.staged_glyphs.len()..self.staged_glyphs.len(),
                    trailing,
                    formula: true,
                });
            }
            let ink = info.ink_below(y);
            self.staged_glyphs.push(StagedGlyph {
                id: math.id,
                cluster: range.start,
                cluster_end,
                starts_cluster: nth == 0,
                pen: x,
                content_pen: x,
                x_offset: 0.0,
                advance: f64::from(math.advance),
                inside: f64::from(math.advance),
                y_offset: -y,
                ink,
            });
            if let Some(last) = self.staged_runs.last_mut() {
                last.glyphs.end = self.staged_glyphs.len();
            }
        }
    }

    /// Returns where the content of the line from `start` to `end` ends, before the grapheme
    /// clusters at its end whose characters all hang, as [`hangs`] tells. A line that ends at a
    /// break opportunity, right after a no-break space or at the end of the text also hangs the
    /// spaces at its end that [`hangs_as_space`] tells, so a figure space hangs there when only
    /// such spaces follow it. A line that starts and ends at a mandatory break hangs all the
    /// characters at its end that [`can_hang`] tells instead.
    fn content_end(&self, text: &str, start: u32, end: u32) -> u32 {
        if self.must_break(text, end) && self.must_start_line(start) {
            return self.trim_end(text, start, end, can_hang);
        }
        let at_break = index(end) == text.len()
            || text[..index(end)].ends_with(NO_BREAK_SPACE)
            || self
                .analysis
                .break_opportunities()
                .binary_search_by_key(&end, |opportunity| opportunity.offset)
                .is_ok();
        let content_end = self.trim_end(text, start, end, hangs);
        if at_break {
            content_end.min(self.trim_end(text, start, end, hangs_as_space))
        } else {
            content_end
        }
    }

    /// Returns where the grapheme clusters at the end of the text from `start` to `end` whose
    /// characters are all `trimmed` start.
    fn trim_end(&self, text: &str, start: u32, end: u32, trimmed: impl Fn(char) -> bool) -> u32 {
        let mut trimmed_from = end;
        while trimmed_from > start {
            let cluster_start = (start..trimmed_from)
                .rev()
                .find(|&offset| self.analysis.is_grapheme_boundary(offset))
                .unwrap_or(start);
            if !text[bytes(&(cluster_start..trimmed_from))]
                .chars()
                .all(&trimmed)
            {
                break;
            }
            trimmed_from = cluster_start;
        }
        trimmed_from
    }

    /// Returns the UTF-16 offset from the start of the line of `offset`, a byte offset in the
    /// line that [`Self::fill_utf16`] recorded.
    fn utf16_at(&self, offset: u32) -> u32 {
        self.utf16
            .get(index(offset - self.line_start))
            .copied()
            .unwrap_or(0)
    }

    /// Returns `end`, or when `end` lies more than [`MAX_RUN_UNITS`] UTF-16 code units after
    /// `start`, the last grapheme cluster boundary after `start` within that many, or the last
    /// character boundary within it when no cluster ends there.
    fn clipped_end(&self, start: u32, end: u32) -> u32 {
        let limit = self.utf16_at(start) + MAX_RUN_UNITS;
        if self.utf16_at(end) <= limit {
            return end;
        }
        let mut character = start;
        let mut cluster = None;
        for offset in start + 1..end {
            let units = self.utf16_at(offset);
            if units > limit {
                break;
            }
            if units != self.utf16_at(offset - 1) {
                character = offset;
                if self.analysis.is_grapheme_boundary(offset) {
                    cluster = Some(offset);
                }
            }
        }
        cluster.unwrap_or(character)
    }
}

/// Prints none of the typesetter's buffers, so that text from an earlier paragraph never reaches
/// a log.
impl fmt::Debug for Typesetter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Typesetter").finish_non_exhaustive()
    }
}

/// The most UTF-16 code units that a glyph run's text range holds.
const MAX_RUN_UNITS: u32 = 65_535;

/// The number of characters on each side of the text that HarfRust shapes that it reads as
/// context, as `CONTEXT_LENGTH` in its buffer sets it (harfrust 0.16.2, read 2026-12-21).
const SHAPING_CONTEXT: usize = 5;

/// The soft hyphen U+00AD, which marks where a word can break and is drawn as a hyphen only at
/// the end of a line that breaks there.
const SOFT_HYPHEN: char = '\u{AD}';

/// The no-break space U+00A0. When no break opportunity fits a line, the line can end right after
/// one instead of between grapheme clusters, as [`Typesetter::line_end`] describes.
const NO_BREAK_SPACE: char = '\u{A0}';

/// The most shaped clusters at each end of a line that a fit check shapes again on their own,
/// when the whole text's glyphs cannot be cut there. It also bounds how many candidate line ends
/// in a row whose content is too wide the search for a line end tries. The whole text's glyphs
/// measure the rest of the line, so that each check takes time bounded by the clusters at the
/// line's ends, and each search takes time bounded by the length of the line.
const MAX_REACH: usize = 16;

/// The most, in points, that the ink of a line can reach into the ink of the lines before it once
/// the line has grown by whole points, or without growing it, which covers the rounding of ink
/// positions that touch.
const INK_TOLERANCE: f64 = 1.0 / 64.0;

/// The most tabs that a line places at their tab stops. A line breaks before the next tab as it
/// breaks before a tab past the last stop, which TextKit 2 does not do, so that the time that
/// checking where a line ends takes stays in proportion to the length of the line.
const MAX_LINE_TABS: usize = 256;

/// How far in points content can reach past the width and still fit it, as in TextKit 2, where
/// five glyphs of 10-point Courier New that advance by 30.0049 points fit a width of 30.0039
/// points but not one of 30.0038.
const FIT_TOLERANCE: f64 = 0.001;

/// How far in points one of the style's tab stops has to lie past a pen for a tab to move the pen
/// there, as in TextKit 2, where `AN` in Trebuchet MS ends 1/1024 point before the first stop at
/// 22.8 points and the tab after it moves on to the second stop, while a stop 0.001 point past the
/// pen takes the tab, as observed on macOS 27.0.1 (2026-12-17). The gap is compared on its own,
/// because adding the tolerance to the pen can round the sum onto the stop.
const TAB_TOLERANCE: f64 = 0.001;

/// The count of a tab interval's stops at which `f64` stops holding every whole number, 2^53, so
/// that a count this large can no longer step to the next stop.
const MAX_STOP_COUNT: f64 = 9_007_199_254_740_992.0;

/// How far in points a stop that the default tab interval adds, or the last of the style's stops
/// that they count from, has to lie past a pen for a tab to move the pen there. TextKit 2 skips
/// such a stop 1.18e-7 point past the pen and takes one 1.2e-7 point past it, whether the pen is
/// at 21, 40 or 4,000 points, as observed on macOS 27.0.1 (2026-12-18), which matches the machine
/// epsilon of `f32`. So the tab after `bear` in Helvetica Neue at 10 points, which ends exactly at
/// 20 points, moves on to the stop at 40.
const INTERVAL_TOLERANCE: f64 = f32::EPSILON as f64;

/// The most UTF-16 code units that the text after a line can hold for TextKit 2's push-out to
/// move a word down to it, counting the whitespace and punctuation after its word but not the
/// characters that end the line. A word of 10 code units took the word before it, and one of 11
/// did not, at every width and font size tried on macOS 27.0.1 (2026-12-17).
const PUSH_OUT_UNITS: usize = 10;

/// How high TextKit 2 makes the empty line after a last paragraph that holds nothing but a line
/// end of one character, and how far below the top of that paragraph's line it starts the empty
/// line, whatever the fonts and the paragraph style (macOS 27.0.1, 2026-12-18).
const EMPTY_PARAGRAPH_LINE_HEIGHT: f32 = 14.0;

/// How far below its top TextKit 2 sets the baseline of the empty line that
/// [`EMPTY_PARAGRAPH_LINE_HEIGHT`] describes (macOS 27.0.1, 2026-12-18).
const EMPTY_PARAGRAPH_BASELINE: f32 = 11.0;

/// What gives a line its height.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LineHeight {
    /// The fonts of the text in the range and the paragraph's minimum line height.
    Fonts(Range<u32>),
    /// The same, with the paragraph's line spacing added at the bottom, because the line holds a
    /// paragraph that is nothing but a line end of one character.
    EmptyParagraph(Range<u32>),
    /// Neither, because the line is the empty line after a last paragraph that holds nothing but
    /// a line end of one character, which TextKit 2 stacks and sizes by
    /// [`EMPTY_PARAGRAPH_LINE_HEIGHT`] and starts at the left edge in either direction.
    AfterEmptyParagraph,
}

impl LineHeight {
    /// Returns the height of a line at `top` before its ink can grow it, where its baseline lies,
    /// and the line spacing that the line holds below that height. `formula_box` holds the
    /// largest height and depth of the line's formula pieces, which the line's ascent and descent
    /// grow to hold, rounded up to whole points, keeping the line gap below them. Lines measure
    /// every font by its tables when `table_metrics` is true.
    fn measure(
        self,
        (runs, fonts, table_metrics): (&[StyleRun], &[FontInstance], bool),
        style: &ParagraphStyle,
        top: f64,
        formula_box: (f32, f32),
    ) -> (f64, f64, f64) {
        let spacing = match self {
            Self::EmptyParagraph(_) => style.line_spacing,
            Self::Fonts(_) | Self::AfterEmptyParagraph => 0.0,
        };
        match self {
            Self::Fonts(metrics) | Self::EmptyParagraph(metrics) => {
                let (ascent, descent, below) = line_metrics(runs, fonts, metrics, table_metrics);
                let ascent = ascent.max(f64::from(formula_box.0).ceil());
                let deeper = (f64::from(formula_box.1).ceil() - descent).max(0.0);
                let (descent, below) = (descent + deeper, below + deeper);
                let height = (ascent + descent).max(style.minimum_line_height) + (below - descent);
                (height, top + (height - below), spacing)
            }
            Self::AfterEmptyParagraph => (
                f64::from(EMPTY_PARAGRAPH_LINE_HEIGHT),
                top + f64::from(EMPTY_PARAGRAPH_BASELINE),
                spacing,
            ),
        }
    }
}

/// Which glyphs measure the text between the tabs of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Glyphs {
    /// The glyphs that [`Typesetter::measure`] measures a line with.
    Measured,
    /// The line's own glyphs, in [`Typesetter::portions`].
    Own,
}

/// The indents of a paragraph style and the width that they lie in, in points.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Indents {
    width: f64,
    first_line_head: f64,
    head: f64,
    tail: f64,
    /// Whether the style makes the paragraph right to left, which measures the indents from the
    /// right edge.
    mirrored: bool,
}

impl Indents {
    /// Returns the indents of `style`, with a width past `f32::MAX` taken as infinity.
    pub(crate) fn new(style: &ParagraphStyle<'_>) -> Self {
        Self {
            width: if style.width > f64::from(f32::MAX) {
                f64::INFINITY
            } else {
                style.width
            },
            first_line_head: style.first_line_head_indent,
            head: style.head_indent,
            tail: style.tail_indent,
            mirrored: style.direction == Some(WritingDirection::RightToLeft),
        }
    }

    /// Returns how far a finite width reaches past the end of `frame`, or 0 when the width is
    /// infinite or ends inside the box.
    fn past_box(&self, frame: Frame) -> f64 {
        if self.width.is_finite() {
            (self.width - frame.left - frame.width).max(0.0)
        } else {
            0.0
        }
    }

    /// Returns the box of a line, whose head indent is the first line's when the line starts a
    /// paragraph.
    ///
    /// The box of a right-to-left paragraph lies between edges measured from the left edge of the
    /// width, as in TextKit 2. It is as wide as its right edge less its left edge, and it has no
    /// room when that leaves no width, which rounds differently from its end less its start.
    pub(crate) fn frame(&self, starts_paragraph: bool) -> Frame {
        let Indents {
            width,
            first_line_head,
            head,
            tail,
            mirrored,
        } = *self;
        let head = if starts_paragraph {
            first_line_head
        } else {
            head
        }
        .max(0.0);
        if mirrored && width == f64::INFINITY {
            let end = if tail > 0.0 { tail } else { f64::INFINITY };
            return Frame {
                left: (-tail).max(0.0),
                width: if end > head {
                    end - head
                } else {
                    f64::INFINITY
                },
            };
        }
        let end = if tail > 0.0 { tail } else { width + tail }.min(width);
        if mirrored {
            let (left, right) = (width - end, width - head);
            return if right > left {
                Frame {
                    left,
                    width: right - left,
                }
            } else if width > head {
                Frame {
                    left: 0.0,
                    width: right,
                }
            } else {
                Frame { left: 0.0, width }
            };
        }
        let (start_edge, end_edge) = if end > head {
            (head, end)
        } else if width > head {
            (head, width)
        } else {
            (width, 2.0 * width)
        };
        Frame {
            left: start_edge,
            width: end_edge - start_edge,
        }
    }
}

/// The box that a line lies in, between the indents of the paragraph style.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// The distance in points from the left edge of the width to the left edge of the box.
    pub(crate) left: f64,
    /// The width of the box in points, which is infinite when the box has no end, as at an
    /// infinite width without a positive tail indent.
    pub(crate) width: f64,
}

/// The tab stops of one line.
#[derive(Clone, Copy, Debug)]
struct LineTabs<'a> {
    /// The paragraph style's tab stops, in the style's order.
    stops: &'a [TabStop],
    /// The largest location among each of `stops` and the stops before it, which grows along the
    /// stops, so the first stop past a pen is the first whose entry here lies past it.
    maxima: &'a [f64],
    /// The distance in points between the stops after the last of `stops`, or 0 for none.
    interval: f64,
    /// The distance in points from the left edge of the width to the edge that the stops'
    /// locations count from, which TextKit 2 takes from each location. That edge is the left edge
    /// of the line's box where TextKit 2 draws the tabs.
    origin: f64,
    /// Whether a tab starts the line, so that the line keeps it with no advance when no stop lies
    /// past it.
    opens_line: bool,
}

impl LineTabs<'_> {
    /// Returns the first tab stop in the style's order that lies at least [`TAB_TOLERANCE`] past
    /// `pen`, or else the first stop of the interval that lies more than [`INTERVAL_TOLERANCE`]
    /// past it, as its distance from the start of the line in the paragraph's direction and its
    /// alignment, or `None` when none lies past it. The last of the style's stops counts among
    /// the stops of the interval. Each stop is compared after the start of the line is taken
    /// from it, as in TextKit 2, so that adding the start does not round away the gap to the pen.
    /// The last stop can lie so far before the pen that `f64` cannot count the interval's stops
    /// up to it one by one. The count then starts from the interval's stop that lies within one
    /// interval of the edge the stops count from, which the remainder of the last stop's location
    /// over the interval gives exactly. Negative advances can pull the pen back past that edge, so
    /// this count can also run backward. An interval so small that `f64` still cannot count its
    /// stops puts the stop at the next `f64` past the tolerance, because its stops lie closer
    /// together than `f64` can tell.
    fn next(self, pen: f64) -> Option<(f64, TabAlignment)> {
        let found = self
            .maxima
            .partition_point(|&largest| largest - self.origin - pen < TAB_TOLERANCE);
        if let Some(stop) = self.stops.get(found) {
            return Some((stop.location - self.origin, stop.alignment));
        }
        if self.interval <= 0.0 {
            return None;
        }
        let location = self.stops.last().map_or(0.0, |stop| stop.location);
        let mut last = location - self.origin;
        let mut count = (pen - last + INTERVAL_TOLERANCE) / self.interval;
        let mut fewest = 0.0;
        if count >= MAX_STOP_COUNT {
            last = location % self.interval - self.origin;
            count = (pen - last + INTERVAL_TOLERANCE) / self.interval;
            if count.abs() >= MAX_STOP_COUNT {
                return Some(((pen + INTERVAL_TOLERANCE).next_up(), TabAlignment::Natural));
            }
            fewest = f64::NEG_INFINITY;
        }
        let gap = |steps: f64| last + steps * self.interval - pen;
        let mut steps = (count.floor() + 1.0).max(fewest);
        if gap(steps) <= INTERVAL_TOLERANCE {
            steps += 1.0;
        } else if steps > fewest && gap(steps - 1.0) > INTERVAL_TOLERANCE {
            steps -= 1.0;
        }
        Some((last + steps * self.interval, TabAlignment::Natural))
    }
}

/// The edge that a fit check measures the locations of a line's tab stops from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabOrigin {
    /// The left edge of the line's box, where TextKit 2 draws the tabs.
    LineBox,
    /// The left edge of the width, where TextKit 2 measures the tabs when it checks whether the
    /// rest of a paragraph fits on one line.
    Width,
}

/// Where the content of a line ends once its tabs move to their tab stops.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TabPen {
    /// The pen at the end of the content.
    Placed(f64),
    /// The pen where the tabs and whitespace that hang at the end of the content start, which
    /// TextKit 2 lets reach no further than the width, without the tolerance that content has.
    Hanging(f64),
    /// The offset of the line's first tab that no tab stop lies past.
    Unplaced(u32),
}

/// How the content of a line compares with the paragraph's width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fit {
    /// The content fits.
    Fits,
    /// The content is too wide. `hyphen_only` tells whether the content fits without the hyphen
    /// that the line draws at a soft hyphen.
    TooWide { hyphen_only: bool },
}

/// The width of a line's content as a fit check first measures it.
#[derive(Clone, Copy, Debug)]
struct Measure {
    /// The width with the line's own glyphs in its start window, the whole text's glyphs after
    /// them, and the hyphen that the line draws at a soft hyphen.
    width: f64,
    /// The advance of that hyphen, or 0 when the line draws none.
    hyphen: f64,
    /// Where the line's start window ends.
    window_end: u32,
    /// Whether the line's own glyphs at its end can differ from the whole text's.
    open_end: bool,
    /// Whether the glyphs that measured the line's start join those that measured the rest.
    joins: bool,
}

/// A place where a line can end, at a break opportunity, right after a no-break space or at the end
/// of the text.
#[derive(Clone, Copy, Debug)]
struct LineEnd {
    /// Where the line ends.
    end: u32,
    /// Where the line's content ends, counting a soft hyphen right before `end` that the line
    /// draws as a hyphen. It lies past `end` when `end` lies inside a composed character sequence,
    /// where a line ends only when the whole sequence fits.
    content_end: u32,
}

impl LineEnd {
    /// Returns the end of the line whose width decides whether a line can end here, which is this
    /// end, or the end of the composed character sequence that this end lies inside.
    fn measured(self) -> Self {
        Self {
            end: self.end.max(self.content_end),
            content_end: self.content_end,
        }
    }
}

/// Which candidates a candidate line end counts among. The ends right after no-break spaces keep
/// their candidates, their scan and their checks apart from those of the break opportunities, so
/// that they never change which break opportunity a line ends at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EndKind {
    /// A break opportunity, the end of the text or an end between grapheme clusters, which
    /// [`Typesetter::candidates`] holds.
    Opportunity,
    /// An end right after a no-break space, which [`Typesetter::space_candidates`] holds.
    NoBreakSpace,
}

/// How the fit check of a candidate line end in [`Typesetter::candidates`] or
/// [`Typesetter::space_candidates`] measured it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Measured {
    /// The content fits, measured with glyphs that join.
    Exact,
    /// The content measured as fitting with glyphs that might not join.
    Fits,
    /// The content measured too wide with glyphs that might not join.
    TooWide,
    /// The content measured too wide with glyphs that might not join, and too wide again with the
    /// line's own glyphs.
    Rejected,
    /// The content measured too wide with glyphs that might not join, and fits with the line's own
    /// glyphs.
    Corrected,
}

/// How the search for a line end counts the candidates it has checked since the last one that
/// fits exactly.
#[derive(Clone, Copy, Debug, Default)]
struct Scan {
    /// The candidates in a row whose content is too wide.
    too_wide: usize,
    /// The candidates that measured as fitting without joining the glyphs that measured them,
    /// since the last one whose width was exact or checked.
    unverified: usize,
    /// Whether the search stops, because a candidate did not fit with the line's own glyphs.
    stopped: bool,
}

impl Scan {
    /// Returns whether the search ends.
    fn ended(self) -> bool {
        self.stopped || self.too_wide >= MAX_REACH
    }
}

/// The ends right after no-break spaces that the search for a line end has yet to check.
#[derive(Clone, Copy, Debug)]
struct NoBreakSpaces {
    /// The entry of [`Typesetter::no_break_space_ends`] that the search checks next.
    next: usize,
    /// The grapheme cluster that the line starts inside, as [`Typesetter::partial_cluster`]
    /// returns it.
    partial: Option<(u32, [bool; 2])>,
    /// How the search counts the ends right after no-break spaces that it has checked, apart from
    /// the break opportunities, so that these ends never end the search.
    scan: Scan,
}

impl NoBreakSpaces {
    /// Moves past the entries of `ends` up to `end` once the search has checked the break
    /// opportunity at `end`. [`Typesetter::check_no_break_space_ends`] leaves unchecked only the
    /// entries before it whose content reaches at least as far as that of the opportunity or of
    /// the line's mandatory end.
    fn pass(&mut self, ends: &[(u32, [u32; 2])], end: u32) {
        self.next += ends[self.next..].partition_point(|&(next, _)| next <= end);
    }
}

/// The text at the start of a line that a cut at its start changes, which ends where the whole
/// text's glyphs can be cut.
#[derive(Clone, Copy, Debug)]
struct StartWindow {
    start: u32,
    end: u32,
    /// Whether the window's glyphs join the whole text's glyphs after it. When they do not, the
    /// window ends [`MAX_REACH`] clusters from its start and its last glyphs can take context
    /// from the text after it. A line that ends at the window's end is then shaped on its own,
    /// and a line that ends later is checked with its own glyphs before it ends there.
    joins: bool,
}

/// Where [`Typesetter::end_width`] shapes the end of a line again, with what it measures there.
#[derive(Clone, Copy, Debug)]
struct EndWidth {
    offset: u32,
    /// The advance of the glyphs shaped again before the line's content ends, or `None` when
    /// the content ends at or before `offset`, so that the whole text's glyphs measure all of it.
    own: Option<f64>,
    /// Whether the glyphs shaped again join the whole text's glyphs before them.
    joins: bool,
}

/// A stretch of the text with one font instance, text style, bidi level and script, which is
/// shaped on its own.
#[derive(Clone, Debug)]
struct Item {
    range: Range<u32>,
    font: u16,
    font_run_start: u32,
    font_run_follows_mark: bool,
    style: u16,
    style_run_start: u32,
    level: u8,
    paragraph_direction: WritingDirection,
    script: [u8; 4],
    /// The offset of the mark that starts the item after characters that shaping hides, when the
    /// item is right-to-left in a right-to-left paragraph, where the end of the line that holds
    /// the mark decides whether it moves, with the offset of the last character that can decide
    /// it, as [`shape::line_end_reach`] finds it.
    line_end_mark: Option<(u32, u32)>,
    /// The index of the held formula that the item is, as [`Formulas::held`] keeps it.
    formula: Option<usize>,
    glyphs: Range<usize>,
}

impl Item {
    /// Returns whether `other` shapes its text as this item does when both start at the same
    /// offset, which holds when they differ at most in where they end and in their glyphs.
    fn shapes_like(&self, other: &Self) -> bool {
        let Self {
            range,
            font,
            font_run_start,
            font_run_follows_mark,
            style,
            style_run_start,
            level,
            paragraph_direction,
            script,
            line_end_mark,
            formula,
            glyphs: _,
        } = self;
        range.start == other.range.start
            && *font == other.font
            && *font_run_start == other.font_run_start
            && *font_run_follows_mark == other.font_run_follows_mark
            && *style == other.style
            && *style_run_start == other.style_run_start
            && *level == other.level
            && *paragraph_direction == other.paragraph_direction
            && *script == other.script
            && *line_end_mark == other.line_end_mark
            && *formula == other.formula
    }

    fn properties(&self) -> SegmentProperties<'static> {
        SegmentProperties {
            direction: if is_right_to_left(self.level) {
                WritingDirection::RightToLeft
            } else {
                WritingDirection::LeftToRight
            },
            script: self.script,
            language: None,
            font_run_start: index(self.font_run_start),
            style_run_start: index(self.style_run_start),
            font_run_follows_mark: self.font_run_follows_mark,
            text_starts_line: true,
        }
    }

    /// Returns the properties of the item's line, which runs from `line_start` to `line_end` and
    /// draws the soft hyphen before that end as a hyphen when it is `hyphenated`.
    fn line(
        &self,
        (line_start, line_end): (Option<u32>, Option<u32>),
        hyphenated: bool,
    ) -> LineProperties {
        LineProperties {
            paragraph_direction: self.paragraph_direction,
            line_start: line_start.map(index),
            line_end: line_end.map(index),
            hyphenated,
        }
    }
}

/// A part of a paragraph that ends at U+0085 or at the paragraph's end, as
/// [`Typesetter::line_part`] finds it.
#[derive(Clone, Copy, Debug, Default)]
struct LinePart {
    /// The direction of the part's lines.
    direction: WritingDirection,
    /// The direction of the lines of the paragraph's first part.
    first: WritingDirection,
    end: u32,
}

/// The start of a shaped cluster, with the advance of the whole text's glyphs from the last
/// mandatory break before it.
#[derive(Clone, Copy, Debug)]
struct Boundary {
    offset: u32,
    advance: Advance,
    /// Whether shaping the text on each side on its own gives the whole text's glyphs, as the
    /// `unsafe_to_break` flag of HarfRust tells.
    safe: bool,
    /// Whether the whole text's glyphs on one side can join glyphs shaped on their own on the
    /// other side, as the `unsafe_to_concat` flag of HarfRust tells, when those glyphs allow it
    /// too.
    joins: bool,
    /// Whether the whole text was shaped in separate pieces on each side, as at the start of an
    /// item, so that any glyphs join there.
    edge: bool,
    /// The last offset inside the cluster where a line can end, which is its [`MAX_REACH`]th
    /// grapheme cluster boundary, or the cluster's end when it holds fewer.
    last_end: u32,
}

impl Boundary {
    /// Returns a boundary where the whole text was shaped in separate pieces.
    fn edge(offset: u32, advance: Advance) -> Self {
        Self {
            offset,
            advance,
            safe: true,
            joins: true,
            edge: true,
            last_end: offset,
        }
    }
}

/// What the lines before a line left for laying it out, so that a later layout of a changed
/// paragraph can start again at the line and keep the lines before it.
#[derive(Clone, Copy, Debug, Default)]
struct LineState {
    /// Where the line starts.
    start: u32,
    /// The offset before which everything that laying out the line read lies, as
    /// [`Typesetter::read_end`] finds it, so that only a change before it can move the line.
    read_to: u32,
    /// The top of the line, where the line before it ended and its spacing.
    top: f64,
    /// The bottom of the line before it.
    bottom: f64,
    /// The top of the line before it.
    last_top: f64,
    /// Where the line before it started and whether its content fit its width.
    last_line: (u32, bool),
    /// The counts of [`Typesetter::checked`], [`Typesetter::too_wide_checked`],
    /// [`Typesetter::space_checked`], [`Typesetter::space_too_wide_checked`] and
    /// [`Typesetter::soft_hyphen_checked`] so far.
    checked: [u64; 5],
    /// [`Typesetter::measured_to`] so far.
    measured_to: u32,
    /// [`Typesetter::lowest_ink`] so far.
    lowest_ink: f64,
    /// The number of line groups written so far.
    groups: usize,
    /// What the last of those line groups held.
    group: GroupLengths,
    /// Where the line's text starts, in UTF-16 code units.
    text_start: u32,
    /// The offset and the advance of the last shaped cluster boundary before the line's start,
    /// from which a [`ParagraphLayout`] finds the boundaries again. A line that starts where the
    /// whole text's glyphs cannot be cut is shaped again with the cluster before its start as
    /// context.
    boundary: (u32, Advance),
}

/// How many entries each list of a line group holds, and whether its last line continues into
/// the next line group.
#[derive(Clone, Copy, Debug, Default)]
struct GroupLengths {
    lines: usize,
    runs: usize,
    glyphs: usize,
    vertical_offsets: usize,
    rectangles: usize,
    strokes: usize,
    formula_pieces: usize,
    pen_positions: usize,
    continues_into_next: bool,
}

impl GroupLengths {
    fn of(group: &LineGroupContents) -> Self {
        Self {
            lines: group.lines.len(),
            runs: group.runs.len(),
            glyphs: group.glyphs.len(),
            vertical_offsets: group.vertical_offsets.len(),
            rectangles: group.rectangles.len(),
            strokes: group.strokes.len(),
            formula_pieces: group.formula_pieces.len(),
            pen_positions: group.pen_positions.len(),
            continues_into_next: group.continues_into_next,
        }
    }

    /// Takes out of `group` what was written to it after it held these entries.
    fn truncate(self, group: &mut LineGroupContents) {
        group.lines.truncate(self.lines);
        group.runs.truncate(self.runs);
        group.glyphs.truncate(self.glyphs);
        group.vertical_offsets.truncate(self.vertical_offsets);
        group.rectangles.truncate(self.rectangles);
        group.strokes.truncate(self.strokes);
        group.formula_pieces.truncate(self.formula_pieces);
        group.pen_positions.truncate(self.pen_positions);
        group.continues_into_next = self.continues_into_next;
    }
}

/// An advance in points kept as the sum of two `f64` values, such as that of the whole text's
/// glyphs before a shaped cluster boundary or that of the text between two tabs. Sums and
/// differences of these keep the precision of the glyphs they cover, so the advance from one
/// boundary to a later one does not depend on how wide the glyphs before them are, and adding
/// the text after a tab to the text before it rounds once.
#[derive(Clone, Copy, Debug, Default)]
struct Advance {
    high: f64,
    /// The rounding error of the sums that `high` holds.
    low: f64,
}

impl From<f64> for Advance {
    fn from(advance: f64) -> Self {
        Self {
            high: advance,
            low: 0.0,
        }
    }
}

impl Advance {
    fn add(&mut self, advance: f64) {
        let sum = self.high + advance;
        let added = sum - self.high;
        self.low += (self.high - (sum - added)) + (advance - added);
        self.high = sum;
    }

    /// Returns the advance from `earlier` to this one, which is the sum of the advances of the
    /// glyphs between them rounded once, wherever they lie in the text.
    fn since(self, earlier: Self) -> f64 {
        self.minus(earlier).total()
    }

    /// Returns the advance from `earlier` to this one, keeping the rounding error of the
    /// difference.
    fn minus(self, earlier: Self) -> Self {
        let high = self.high - earlier.high;
        let back = high - self.high;
        let error = (self.high - (high - back)) - (earlier.high + back);
        Self {
            high,
            low: error + (self.low - earlier.low),
        }
    }

    /// Returns the sum of this advance and `other`, keeping the rounding error.
    fn plus(self, other: Self) -> Self {
        let mut sum = Self {
            high: self.high,
            low: self.low + other.low,
        };
        sum.add(other.high);
        sum
    }

    /// Returns this advance rounded to one `f64`.
    fn total(self) -> f64 {
        self.high + self.low
    }
}

/// The part of an item that a line holds, with its glyphs in the whole text's glyphs or in the
/// glyphs that the line shaped again.
#[derive(Clone, Debug)]
struct Portion {
    item: usize,
    range: Range<u32>,
    reshaped: bool,
    glyphs: Range<usize>,
}

/// A part of a portion with one level after rule L1.
#[derive(Clone, Debug)]
struct Segment {
    portion: usize,
    range: Range<u32>,
    level: u8,
    glyphs: Range<usize>,
    trailing: bool,
}

/// Where the text after the last tab of a right-to-left line runs on to, as
/// [`Typesetter::following_end`] finds it for the line that starts at `start`, the text that
/// ends at `field_end` and a `width`, so that every candidate end of that line in that text
/// reuses it.
#[derive(Clone, Copy, Debug)]
struct Following {
    start: u32,
    field_end: u32,
    width: f64,
    end: u32,
}

/// The tabs and whitespace at the end of a line's content that hold a tab, with how far each of
/// their clusters can still move the pen and how much of that lies inside the line's box.
///
/// Each cluster keeps only as much of its advance inside the box as the clusters before it in the
/// text leave of the room up to the box's end. A cluster that no other content follows in visual
/// order keeps its advance past the box too, as far as a finite width of the paragraph. A tab among
/// those clusters also takes back what the clusters before it lost to the box's end or the width,
/// so that it still reaches its stop where the width leaves room, but that part never lies inside
/// the box. Any other cluster moves the pen only as far as the box's end, so that the content after
/// it in visual order stays where it is.
///
#[derive(Clone, Debug, Default)]
struct Suffix {
    range: Range<u32>,
    clusters: Vec<SuffixCluster>,
}

/// A cluster of shaped glyphs in a [`Suffix`], with its advances in points. It can hold more than
/// one grapheme cluster where a ligature joins them.
#[derive(Clone, Copy, Debug)]
struct SuffixCluster {
    /// The UTF-8 offset in the paragraph's text where the cluster starts.
    start: u32,
    /// How far the glyphs of the cluster still move the pen.
    moves: f64,
    /// How much of that lies inside the line's box.
    kept: f64,
    /// The sum of the backward advances of the glyphs still to come, which those glyphs always
    /// take in full.
    backward: f64,
}

impl SuffixCluster {
    /// Returns the cluster that starts at `start`, with the glyph that advances by `advance` and
    /// nothing kept inside the box yet.
    fn new(start: u32, advance: f64) -> Self {
        Self {
            start,
            moves: advance,
            kept: 0.0,
            backward: advance.min(0.0),
        }
    }
}

impl Suffix {
    /// Returns the tabs and whitespace in `range`.
    ///
    /// Each entry of `clusters` comes in, in the order of the text, with the advance of its cluster
    /// in `moves`, and leaves with how far that cluster moves the pen and how much of that lies
    /// inside the box, as [`Suffix`] describes. `visual` lists the indices of `clusters` in visual
    /// order. `tabs` holds each tab of the line with its advance, sorted by offset.
    ///
    /// The values `pen`, `end` and `width` lie in points from the left edge of the line's box. The
    /// pen reaches the clusters at `pen`, and the box ends at `end`. `width` is where a finite
    /// width of the paragraph ends, or `end` where that lies further right or the width is
    /// infinite. The clusters keep no more inside the box together than the room before `end`, in
    /// the order of the text.
    ///
    /// `comes_last` tells the clusters that no other content follows in visual order, which come
    /// after all the others. In visual order, none of them moves the pen forward past `width`. A
    /// tab among them takes back what the clusters before it lost to `end` or `width`, so that it
    /// still reaches its stop where a negative advance makes room again, and gets the larger
    /// advance in `tabs`, so that staging moves the pen by it.
    ///
    /// When negative advances end the content before the line's start, the line starts that much
    /// further right. The pen then stops that much before `width`, and the first tab among the
    /// clusters that come last moves that much less, so that it and the tabs after it still end at
    /// their stops.
    fn new(
        range: Range<u32>,
        (mut clusters, visual): (Vec<SuffixCluster>, &[usize]),
        (pen, end, width): (f64, f64, f64),
        tabs: &mut [(u32, f64)],
        comes_last: impl Fn(u32) -> bool,
    ) -> Self {
        let mut room = (end - pen).max(0.0);
        let (mut content, mut before, mut behind) = (pen, 0.0, 0.0);
        let find = |tabs: &[(u32, f64)], cluster: u32| {
            tabs.binary_search_by_key(&cluster, |&(tab, _)| tab).ok()
        };
        for cluster in &mut clusters {
            let advance = cluster.moves;
            cluster.kept = advance.min(room);
            room -= cluster.kept;
            content += cluster.kept;
            if !comes_last(cluster.start) {
                cluster.moves = cluster.kept;
                before += cluster.kept;
                behind += advance - cluster.kept;
            } else if find(tabs, cluster.start).is_some() {
                cluster.moves = advance + behind;
                behind = 0.0;
            }
        }
        let mut shift = -content.min(0.0);
        let mut reach = width - shift - pen - before;
        let mut lost = 0.0;
        for &index in visual {
            let cluster = &mut clusters[index];
            if comes_last(cluster.start) {
                if find(tabs, cluster.start).is_some() {
                    let restored = cluster.moves + lost;
                    cluster.moves = (restored - shift).max(0.0);
                    shift -= restored - cluster.moves;
                    lost = 0.0;
                }
                let wanted = cluster.moves;
                cluster.moves = wanted.min(reach.max(0.0));
                lost += wanted - cluster.moves;
                reach -= cluster.moves;
            }
        }
        for cluster in &clusters {
            if let Some(found) = find(tabs, cluster.start) {
                tabs[found].1 = tabs[found].1.max(cluster.moves);
            }
        }
        Self { range, clusters }
    }

    /// Returns the advance that a glyph of the cluster at `cluster`, whose own advance is
    /// `advance`, takes in the line, with the part of it that lies inside the line's box. The
    /// glyphs of a cluster in the range share what the cluster keeps of both. A glyph that advances
    /// backward takes its own advance, and any other glyph takes its own advance or the part that
    /// the glyphs before it left beyond what the backward glyphs after it take back, whichever is
    /// less. So together they move the pen as far as the cluster moves it.
    fn spend(&mut self, cluster: u32, advance: f64) -> (f64, f64) {
        if !self.range.contains(&cluster) {
            return (advance, advance);
        }
        let Ok(found) = self
            .clusters
            .binary_search_by_key(&cluster, |cluster| cluster.start)
        else {
            return (advance, advance);
        };
        let cluster = &mut self.clusters[found];
        let (spent, inside) = if advance < 0.0 {
            cluster.backward -= advance;
            (advance, advance)
        } else {
            (
                advance.min(cluster.moves - cluster.backward),
                advance.min(cluster.kept - cluster.backward),
            )
        };
        cluster.moves -= spent;
        cluster.kept -= inside;
        (spent, inside)
    }
}

/// A glyph run that is still being filled.
struct Chunk {
    range: Range<u32>,
    color: bool,
    first_glyph: usize,
}

impl Chunk {
    fn into_run(self, item: &Item, segment: &Segment, end: usize) -> StagedRun {
        StagedRun {
            font: item.font,
            style: item.style,
            level: segment.level,
            color: self.color,
            range: self.range,
            glyphs: self.first_glyph..end,
            trailing: segment.trailing,
            formula: false,
        }
    }
}

/// A glyph run of a line, with byte offsets and positions from the line's start.
#[derive(Clone, Debug)]
struct StagedRun {
    font: u16,
    style: u16,
    level: u8,
    color: bool,
    range: Range<u32>,
    glyphs: Range<usize>,
    trailing: bool,
    /// Whether the run holds glyphs of a formula piece, which can overlap and come in any order,
    /// so the piece's box rather than the run gives the line's content edges.
    formula: bool,
}

/// A glyph of a line, with the byte offsets of the grapheme cluster that holds it and its
/// position from the line's start, and whether it is the first glyph of that cluster.
///
/// `inside` is the part of `advance` that counts toward the line's content, and `content_pen` is
/// where `pen` lies without what the glyphs before it reach past the line's box. Both leave out how
/// far a tab at the end of a left-to-right line reaches past the box, as [`Suffix`] keeps it.
#[derive(Clone, Copy, Debug)]
struct StagedGlyph {
    id: u16,
    cluster: u32,
    cluster_end: u32,
    starts_cluster: bool,
    pen: f64,
    content_pen: f64,
    x_offset: f32,
    advance: f64,
    inside: f64,
    y_offset: f32,
    ink: Option<(f32, f32)>,
}

/// The ink of a glyph above the baseline, as its highest and lowest y in points, and whether it
/// is a color glyph.
#[derive(Clone, Copy, Debug)]
struct GlyphInfo {
    ink: Option<(f32, f32)>,
    color: bool,
}

impl GlyphInfo {
    /// Returns the top and the bottom of the glyph's ink measured down from the baseline, where
    /// the glyph lies `y` points below the baseline, or `None` when the glyph has no ink.
    fn ink_below(self, y: f32) -> Option<(f32, f32)> {
        self.ink.map(|(highest, lowest)| {
            let (top, bottom) = (y - highest, y - lowest);
            (top.min(bottom), top.max(bottom))
        })
    }
}

/// Hashes the key of a glyph in [`Typesetter::glyph_info`], which is its font's index and its id.
#[derive(Default)]
struct GlyphKeyHasher(u64);

impl Hasher for GlyphKeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
        }
    }

    fn write_u32(&mut self, value: u32) {
        self.0 = u64::from(value).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

/// The formulas of the paragraph being laid out, with the texts that the layout reads in place of
/// the paragraph's text.
#[derive(Default)]
struct Formulas {
    /// The formulas that have content, in the order of the text.
    held: Vec<HeldFormula>,
    /// The pieces of the held formulas, formula after formula.
    pieces: Vec<HeldPiece>,
    /// Whether the paragraph is a display formula that has closed, whose line is centered.
    centered: bool,
    /// The text that bidi analysis reads, in which each inline formula keeps its isolates and the
    /// rest of its characters take the stand-ins that [`stand_in`] gives.
    analysis_text: String,
    /// The text that every other step reads, in which every character of a formula takes its
    /// stand-in, so that no step finds a tab, a line end or a character that hangs inside one.
    layout_text: String,
}

impl Formulas {
    /// Checks `formulas` against the paragraph's `text`, its style `runs` and the number of font
    /// instances, keeps those that have content, and writes the text that the layout reads to
    /// `layout_text`. Returns whether it keeps any formula, without which the layout reads the
    /// paragraph's own text. A formula in [`Mode::Display`] is the whole text, without isolates,
    /// and has one piece.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TextTooLong`] when the text is 4 GiB or longer and
    /// [`Error::InvalidFormulas`] when a formula does not fit the text, the runs or its layout.
    fn hold(
        &mut self,
        text: &str,
        runs: &[StyleRun],
        (formulas, mode): (&[InlineFormula<'_>], Mode),
        fonts: usize,
        layout_text: &mut String,
    ) -> Result<bool, Error> {
        self.held.clear();
        self.pieces.clear();
        let display = mode == Mode::Display;
        self.centered = display && formulas.first().is_some_and(|formula| formula.closed);
        if formulas.is_empty() {
            return Ok(false);
        }
        let length = u32::try_from(text.len()).map_err(|_| Error::TextTooLong)?;
        let mut counted = (0, 0);
        let mut units = |offset: u32| {
            let (from, units) = &mut counted;
            *units += text[index(*from)..index(offset)]
                .chars()
                .map(|character| offset_of(character.len_utf16()))
                .sum::<u32>();
            *from = offset;
            *units
        };
        let mut end = 0;
        for (input, formula) in formulas.iter().enumerate() {
            let range = formula.range.clone();
            let next_run = runs.partition_point(|run| run.range.end <= range.start);
            let valid = range.start >= end
                && range.start < range.end
                && range.end <= length
                && text.is_char_boundary(index(range.start))
                && text.is_char_boundary(index(range.end))
                && (display || text[bytes(&range)].starts_with(ISOLATE_START))
                && runs
                    .get(next_run)
                    .is_none_or(|run| run.range.end >= range.end)
                && formula.glyph_fonts.len() == formula.layout.glyphs.len()
                && formula
                    .glyph_fonts
                    .iter()
                    .all(|&font| usize::from(font) < fonts)
                && (!display || formula.layout.pieces.len() == 1)
                && (display || formula.layout.rows.is_empty())
                && layout_is_valid(formula.layout);
            if !valid {
                return Err(Error::InvalidFormulas);
            }
            end = range.end;
            let (opening, closing) = if display {
                (0, 0)
            } else {
                let source = &text[bytes(&range)];
                let closed = source.len() >= 2 * ISOLATE_LENGTH && source.ends_with(ISOLATE_END);
                if (formula.closed && !closed) || (!formula.closed && range.end < length) {
                    return Err(Error::InvalidFormulas);
                }
                (
                    ISOLATE_LENGTH,
                    if formula.closed { ISOLATE_LENGTH } else { 0 },
                )
            };
            let content = range.start + offset_of(opening)..range.end - offset_of(closing);
            if content.is_empty() {
                continue;
            }
            let first = self.pieces.len();
            let width = self.hold_pieces(text, formula, range.clone(), content.clone())?;
            self.held.push(HeldFormula {
                input,
                utf16: units(range.start)..units(range.end),
                range,
                content,
                level: 0,
                pieces: first..self.pieces.len(),
                width,
            });
        }
        if self.held.is_empty() {
            return Ok(false);
        }
        self.write_texts(text, layout_text);
        Ok(true)
    }

    /// Writes the text that bidi analysis reads, in which each held inline formula keeps its
    /// isolates, and to `layout_text` the text that every other step reads, from the paragraph's
    /// `text`.
    fn write_texts(&mut self, text: &str, layout_text: &mut String) {
        self.analysis_text.clear();
        layout_text.clear();
        let mut written = 0;
        for formula in &self.held {
            let range = bytes(&formula.range);
            for written_text in [&mut self.analysis_text, &mut *layout_text] {
                written_text.push_str(&text[written..range.start]);
            }
            layout_text.extend(text[range.clone()].chars().map(stand_in));
            if formula.range.start < formula.content.start {
                self.analysis_text.push(ISOLATE_START);
            }
            let content = &text[bytes(&formula.content)];
            self.analysis_text.extend(content.chars().map(stand_in));
            if formula.content.end < formula.range.end {
                self.analysis_text.push(ISOLATE_END);
            }
            written = range.end;
        }
        for written_text in [&mut self.analysis_text, &mut *layout_text] {
            written_text.push_str(&text[written..]);
        }
    }

    /// Keeps the pieces of `formula`, whose bytes in `text` are `range` and whose content is
    /// `content`, and returns their advance with the space between them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidFormulas`] when a piece does not fit the content or the layout, or
    /// starts left of where the piece before it ends, and when the pieces do not hold each of the
    /// layout's glyphs and rules but those of its tags once, in order.
    fn hold_pieces(
        &mut self,
        text: &str,
        formula: &InlineFormula<'_>,
        range: Range<u32>,
        content: Range<u32>,
    ) -> Result<f64, Error> {
        let layout = formula.layout;
        let mut width = 0.0;
        let mut previous: Option<&crate::math::FormulaPiece> = None;
        for (place, piece) in layout.pieces.iter().enumerate() {
            let start = u32::try_from(piece.source_start)
                .ok()
                .and_then(|start| content.start.checked_add(start))
                .filter(|&start| {
                    if place == 0 {
                        piece.source_start == 0
                    } else {
                        previous.is_some_and(|previous| previous.source_start < piece.source_start)
                            && start < content.end
                            && text.is_char_boundary(index(start))
                    }
                });
            let follows =
                previous.map_or((0, 0), |previous| (previous.glyphs.end, previous.rules.end));
            let valid = (piece.glyphs.start, piece.rules.start) == follows
                && piece.glyphs.start <= piece.glyphs.end
                && piece.glyphs.end <= layout.glyphs.len()
                && piece.rules.start <= piece.rules.end
                && piece.rules.end <= layout.rules.len()
                && [piece.left, piece.right, piece.height, piece.depth]
                    .iter()
                    .all(|value| value.is_finite())
                && piece.right >= piece.left
                && previous.is_none_or(|previous| piece.left >= previous.right)
                && piece.depth >= -piece.height;
            let Some(start) = start.filter(|_| valid) else {
                return Err(Error::InvalidFormulas);
            };
            let start = if place == 0 { range.start } else { start };
            if let Some(last) = self.pieces.last_mut().filter(|_| place > 0) {
                last.range.end = start;
            }
            let glue = previous.map_or(0.0, |previous| {
                f64::from(piece.left) - f64::from(previous.right)
            });
            let piece_width = f64::from(piece.right) - f64::from(piece.left);
            width += glue + piece_width;
            self.pieces.push(HeldPiece {
                place,
                range: start..range.end,
                glue,
                width: piece_width,
                height: piece.height,
                depth: piece.depth,
            });
            previous = Some(piece);
        }
        let end = layout
            .rows
            .last()
            .map_or((layout.glyphs.len(), layout.rules.len()), |row| {
                (row.glyphs.end, row.rules.end)
            });
        let covers = previous.is_some_and(|last| (last.glyphs.end, last.rules.end) == end);
        if !covers {
            return Err(Error::InvalidFormulas);
        }
        Ok(width)
    }

    /// Returns the index of the held formula that starts at `offset`.
    fn starting_at(&self, offset: u32) -> Option<usize> {
        let found = self
            .held
            .partition_point(|formula| formula.range.start < offset);
        self.held
            .get(found)
            .filter(|formula| formula.range.start == offset)
            .map(|_| found)
    }

    /// Returns whether a held formula lies at least partly in `range`.
    fn any_in(&self, range: &Range<u32>) -> bool {
        let found = self
            .held
            .partition_point(|formula| formula.range.end <= range.start);
        self.held
            .get(found)
            .is_some_and(|formula| formula.range.start < range.end)
    }

    /// Returns where the first held formula that starts after `offset` starts, or `limit` when
    /// none does before it.
    fn next_start(&self, offset: u32, limit: u32) -> u32 {
        let found = self
            .held
            .partition_point(|formula| formula.range.start <= offset);
        self.held
            .get(found)
            .map_or(limit, |formula| formula.range.start.min(limit))
    }

    /// Writes to `glyphs` a glyph for each piece of the held formula `formula` that starts in
    /// `range`, which moves the pen over the space before the piece and the piece's box.
    ///
    /// The glyph of a piece that starts `range` on a line that `range` starts leaves out the space
    /// before it, as TeX discards glue after a break, so a line can start at a piece only where
    /// the text is shaped again, as HarfRust's `unsafe_to_break` flag tells for any other glyph.
    fn shape(
        &self,
        formula: usize,
        range: Range<u32>,
        starts_line: bool,
        glyphs: &mut Vec<ShapedGlyph>,
    ) {
        let Some(formula) = self.held.get(formula) else {
            return;
        };
        let pieces = &self.pieces[formula.pieces.clone()];
        let first = pieces.partition_point(|piece| piece.range.start < range.start);
        for piece in &pieces[first..] {
            if piece.range.start >= range.end {
                break;
            }
            let glue = if starts_line && piece.range.start == range.start {
                0.0
            } else {
                piece.glue
            };
            glyphs.push(ShapedGlyph {
                id: 0,
                cluster: piece.range.start,
                x_advance: glue + piece.width,
                x_offset: narrow(glue),
                y_offset: 0.0,
                unsafe_to_break: piece.glue != 0.0,
                unsafe_to_concat: false,
            });
        }
    }
}

/// An inline formula that has content, as [`Formulas::hold`] keeps it.
struct HeldFormula {
    /// The index of the formula among those that the layout takes.
    input: usize,
    range: Range<u32>,
    /// The formula's text range in UTF-16 code units from the start of the text.
    utf16: Range<u32>,
    /// The formula's text between its U+2066 and its U+2069, or the end of the text while it is
    /// open.
    content: Range<u32>,
    /// The bidi level of the formula's content inside its left-to-right isolate, which is even,
    /// so its pieces keep their order. Where the text around the formula is nested too deep for
    /// the isolate to open a level, the content takes the next even level, as rule I2 of UAX #9
    /// raises a left-to-right character.
    level: u8,
    /// The formula's pieces among [`Formulas::pieces`].
    pieces: Range<usize>,
    /// The advance of the formula's pieces with the space between them.
    width: f64,
}

/// A piece of an inline formula, as [`Formulas::hold`] keeps it.
struct HeldPiece {
    /// The index of the piece among the pieces of the formula's layout.
    place: usize,
    /// The piece's bytes in the text, which start at the formula's start for its first piece and
    /// end at the formula's end for its last.
    range: Range<u32>,
    /// The space between the box of the piece before and this piece's box, which is 0 for the
    /// first piece and never negative, because the layout's pieces never overlap.
    glue: f64,
    width: f64,
    height: f32,
    depth: f32,
}

/// A formula piece of a line, with its box from the line's start before the line is written.
#[derive(Clone, Debug)]
struct StagedPiece {
    identity: u32,
    /// The formula's text range in UTF-16 code units from the start of the text.
    formula_text: Range<u32>,
    range: Range<u32>,
    left: f64,
    right: f64,
    height: f32,
    depth: f32,
    runs: Range<usize>,
    rules: Range<usize>,
    rule_color: u16,
    scrolls: bool,
}

/// A rule of a formula piece of a line, with its left edge from the line's start and its top
/// below the baseline.
#[derive(Clone, Copy, Debug)]
struct StagedRule {
    x: f64,
    y: f32,
    width: f32,
    height: f32,
}

/// Returns the character that takes the place of `character` in a formula's text, which has the
/// same length in UTF-8 and in UTF-16. Each of them is a symbol that UAX #14 puts in the class
/// AL and UAX #9 in the class ON, so the text around a formula breaks and runs as it would around
/// a word whose direction the text around it sets.
fn stand_in(character: char) -> char {
    match character.len_utf8() {
        1 => '*',
        2 => '\u{A6}',
        3 => '\u{2318}',
        _ => '\u{1D300}',
    }
}

/// U+2066 LEFT-TO-RIGHT ISOLATE, which starts an inline formula's text.
const ISOLATE_START: char = '\u{2066}';

/// U+2069 POP DIRECTIONAL ISOLATE, which ends the text of an inline formula that has closed.
const ISOLATE_END: char = '\u{2069}';

/// The length in bytes of [`ISOLATE_START`] and [`ISOLATE_END`] in UTF-8.
const ISOLATE_LENGTH: usize = 3;

/// The geometry of a line before it is written.
struct LineBox {
    top: f32,
    height: f32,
    baseline: f32,
    left: f32,
    right: f32,
    origin: f64,
    direction: WritingDirection,
    /// Whether the line holds a formula piece that scrolls sideways, so that its content edges
    /// stay inside `left` and `right`.
    scrolls: bool,
}

impl LineBox {
    /// Returns the line's entry in a line group, whose runs are those in `runs`, whose formula
    /// pieces are those in `pieces`, and which hold what `part` covers, or the whole line, whose
    /// text is `whole_line`, when it has one entry.
    fn entry(
        &self,
        part: &Part,
        whole_line: Option<Range<u32>>,
        (runs, pieces): (Range<usize>, Range<usize>),
    ) -> Line {
        let (text, left, right) = whole_line.map_or_else(
            || {
                let edge = match self.direction {
                    WritingDirection::LeftToRight => self.right,
                    WritingDirection::RightToLeft => self.left,
                };
                let (left, right) = part.content.map_or((edge, edge), |(first, last)| {
                    (first.min(last), first.max(last))
                });
                if self.scrolls {
                    let left = left.max(self.left).min(self.right);
                    (part.text.clone(), left, right.max(left).min(self.right))
                } else {
                    (part.text.clone(), left, right)
                }
            },
            |text| (text, self.left, self.right),
        );
        let (ink_top, ink_bottom) = part.ink.unwrap_or((self.top, self.top));
        Line {
            top: self.top,
            height: self.height,
            baseline: self.baseline,
            ink_top,
            ink_bottom,
            left,
            right: right.max(left),
            text_start: text.start,
            text_length: text.end - text.start,
            first_run: index_of(runs.start),
            run_count: index_of(runs.len()),
            first_formula_piece: index_of(pieces.start),
            formula_piece_count: index_of(pieces.len()),
            direction: self.direction,
        }
    }
}

/// Writes lines into line groups.
struct Writer<'a> {
    groups: &'a mut Vec<LineGroupContents>,
    text_start: u32,
    held_before: Vec<u32>,
}

impl Writer<'_> {
    /// Writes a line whose runs and glyphs `runs` and `glyphs` hold, with the formula pieces and
    /// rules in `pieces` and `rules`, starting a new line group when the last one is full and
    /// continuing the line into the next one when it holds more glyphs than one line group.
    ///
    /// A piece's entry repeats in each line group that holds one of its runs, and a piece without
    /// runs goes into the first line group that holds the runs before it. Its rules go into the
    /// first line group that it reaches.
    ///
    /// Returns [`Error::InvalidPointSize`] when the advance of a glyph run is not finite.
    fn write(
        &mut self,
        line: &LineBox,
        (runs, glyphs): (&[StagedRun], &[StagedGlyph]),
        (pieces, rules): (&[StagedPiece], &[StagedRule]),
        utf16: &[u32],
        line_start: u32,
    ) -> Result<(), Error> {
        let text_start = self.text_start;
        let units =
            |offset: u32| text_start + utf16.get(index(offset - line_start)).copied().unwrap_or(0);
        let full = self.groups.last().is_none_or(|group| {
            group.lines.len() == MAX_LINES
                || (!group.lines.is_empty() && group.glyphs.len() + glyphs.len() > MAX_GLYPHS)
        });
        if full {
            self.groups.push(LineGroupContents::new());
        }
        let first_group = self.groups.len().saturating_sub(1);
        let line_end = line_start + offset_of(utf16.len().saturating_sub(1));
        let splits = self
            .groups
            .last()
            .is_some_and(|group| group.glyphs.len() + glyphs.len() > MAX_GLYPHS);
        if splits {
            fill_held_before(&mut self.held_before, glyphs, line_start..line_end);
        }
        let mut next = 0;
        let mut cluster_first = 0;
        let mut run_index = 0;
        let mut decorated = 0;
        let mut continued = false;
        while let Some(group) = self.groups.last_mut() {
            let first_run = group.runs.len();
            let capacity = MAX_GLYPHS - group.glyphs.len();
            let end = if splits {
                let taken = next - cluster_first;
                group_end(glyphs, &self.held_before, line_start, next, taken, capacity)
            } else {
                glyphs.len()
            };
            let mut part = Part::default();
            let touched_start = run_index;
            let mut touched_end = run_index;
            while let Some(run) = runs.get(run_index) {
                let start = run.glyphs.start.max(next);
                let stop = run.glyphs.end.min(end);
                if start < stop {
                    let whole = start == run.glyphs.start && stop == run.glyphs.end;
                    write_run(
                        group,
                        &mut part,
                        line,
                        run,
                        &glyphs[start..stop],
                        whole,
                        &units,
                    )?;
                    touched_end = run_index + 1;
                }
                if run.glyphs.end > end {
                    break;
                }
                run_index += 1;
            }
            let first_piece = group.formula_pieces.len();
            write_pieces(
                group,
                &mut part,
                line,
                (pieces, rules),
                (touched_start..touched_end, first_run),
                &mut decorated,
                &units,
            );
            cluster_first = (next..=end)
                .rev()
                .find(|&index| glyphs.get(index).is_none_or(|glyph| glyph.starts_cluster))
                .unwrap_or(cluster_first);
            next = end;
            let finished = run_index == runs.len();
            let whole_line = (finished && !continued).then(|| {
                units(line_start)..units(line_start + offset_of(utf16.len().saturating_sub(1)))
            });
            let runs = first_run..group.runs.len();
            let line_pieces = first_piece..group.formula_pieces.len();
            group
                .lines
                .push(line.entry(&part, whole_line, (runs, line_pieces)));
            if finished {
                break;
            }
            group.continues_into_next = true;
            self.groups.push(LineGroupContents {
                continues_from_previous: true,
                ..LineGroupContents::new()
            });
            continued = true;
        }
        if continued {
            cover(
                &mut self.groups[first_group..],
                units(line_start)..units(line_end),
            );
        }
        self.text_start = units(line_end);
        Ok(())
    }
}

/// Writes to `group` the entries of the formula pieces of a line that it reaches, given the
/// line's staged runs in `touched` that it holds from its run `first_run` on, adds what they
/// cover to `part`, and writes the rules of each piece that `decorated` does not count yet.
///
/// A piece reaches the group when the group holds one of its runs, or, for a piece without runs,
/// when the group holds the runs before it and no earlier group took the piece.
fn write_pieces(
    group: &mut LineGroupContents,
    part: &mut Part,
    line: &LineBox,
    (pieces, rules): (&[StagedPiece], &[StagedRule]),
    (touched, first_run): (Range<usize>, usize),
    decorated: &mut usize,
    units: &impl Fn(u32) -> u32,
) {
    for (place, piece) in pieces.iter().enumerate() {
        let reached = if piece.runs.is_empty() {
            place >= *decorated && piece.runs.start <= touched.end
        } else {
            piece.runs.start < touched.end && piece.runs.end > touched.start
        };
        if !reached {
            continue;
        }
        let first_rectangle = group.rectangles.len();
        if place >= *decorated {
            group
                .rectangles
                .extend(rules[piece.rules.clone()].iter().map(|rule| Rectangle {
                    kind: RectangleKind::Rule,
                    color: piece.rule_color,
                    x: narrow(line.origin + rule.x),
                    y: line.baseline + rule.y,
                    width: rule.width,
                    height: rule.height,
                }));
            *decorated = place + 1;
        }
        let start = piece.runs.start.clamp(touched.start, touched.end);
        let runs = start..piece.runs.end.clamp(start, touched.end);
        let first_piece_run = first_run + runs.start - touched.start;
        let (left, right) = (
            narrow(line.origin + piece.left),
            narrow(line.origin + piece.right),
        );
        let ink = (line.baseline - piece.height, line.baseline + piece.depth);
        part.ink = Some(part.ink.map_or(ink, |(highest, lowest)| {
            (highest.min(ink.0), lowest.max(ink.1))
        }));
        part.content = Some(part.content.map_or((left, right), |(first, last)| {
            (first.min(left), last.max(right))
        }));
        let text = units(piece.range.start)..units(piece.range.end);
        part.text = if part.text.is_empty() {
            text.clone()
        } else {
            part.text.start.min(text.start)..part.text.end.max(text.end)
        };
        group.formula_pieces.push(FormulaPiece {
            formula_id: piece.identity,
            formula_text_start: piece.formula_text.start,
            formula_text_length: piece.formula_text.end - piece.formula_text.start,
            text_start: text.start,
            text_length: text.end - text.start,
            left,
            right,
            height: piece.height,
            depth: piece.depth,
            first_run: index_of(first_piece_run),
            run_count: index_of(runs.len()),
            first_rectangle: index_of(first_rectangle),
            rectangle_count: index_of(group.rectangles.len() - first_rectangle),
            first_stroke: index_of(group.strokes.len()),
            stroke_count: 0,
            scrolls: piece.scrolls,
        });
    }
}

/// Returns where the line group that takes a line's glyphs from index `next` on ends, given
/// room for `capacity` more glyphs, when earlier groups took `taken` glyphs of the cluster that
/// the glyph at `next` belongs to.
///
/// A group ends before a glyph that starts a grapheme cluster, at the last such glyph within
/// its room where no glyph of another group holds text between the first and the last
/// character that its own glyphs hold, so that the text ranges of the line's entries do not
/// overlap. Only the glyphs that earlier groups took from the cluster at `next` can share its
/// text. `held_before` tells how many of the line's glyphs hold text before each byte of the
/// line, which starts at `line_start`. Without such a glyph, the group ends at the last glyph
/// within its room that starts a cluster, and only a cluster with more glyphs than the room
/// splits.
fn group_end(
    glyphs: &[StagedGlyph],
    held_before: &[u32],
    line_start: u32,
    next: usize,
    taken: usize,
    capacity: usize,
) -> usize {
    let limit = (next + capacity).min(glyphs.len());
    let held = |offset: u32| {
        held_before
            .get(index(offset - line_start))
            .copied()
            .unwrap_or(0)
    };
    let mut low = u32::MAX;
    let mut high = 0;
    let mut cluster_start = None;
    let mut contiguous = None;
    for end in next + 1..=limit {
        let glyph = &glyphs[end - 1];
        low = low.min(glyph.cluster);
        high = high.max(glyph.cluster_end);
        if glyphs.get(end).is_none_or(|glyph| glyph.starts_cluster) {
            cluster_start = Some(end);
            if index(held(high) - held(low)) == end - next + taken {
                contiguous = Some(end);
            }
        }
    }
    contiguous.or(cluster_start).unwrap_or(limit)
}

/// Fills `held_before` with how many of `glyphs` start their cluster before each byte offset of
/// the line in `line`, and before its end.
fn fill_held_before(held_before: &mut Vec<u32>, glyphs: &[StagedGlyph], line: Range<u32>) {
    held_before.clear();
    held_before.resize(index(line.end - line.start) + 1, 0);
    for glyph in glyphs {
        held_before[index(glyph.cluster - line.start) + 1] += 1;
    }
    for offset in 1..held_before.len() {
        held_before[offset] += held_before[offset - 1];
    }
}

/// Widens the text ranges of the entries that a line has in `groups`, so that together they
/// cover the line's text `text`, with text that no glyph holds joining the entry that holds the
/// text after it.
fn cover(groups: &mut [LineGroupContents], text: Range<u32>) {
    let mut entries: Vec<&mut Line> = groups
        .iter_mut()
        .filter_map(|group| group.lines.last_mut())
        .collect();
    entries.sort_by_key(|line| line.text_start);
    let mut covered = text.start;
    for line in &mut entries {
        let end = line.text_start + line.text_length;
        line.text_start = line.text_start.min(covered);
        line.text_length = end - line.text_start;
        covered = covered.max(end);
    }
    if let Some(line) = entries
        .iter_mut()
        .max_by_key(|line| line.text_start + line.text_length)
    {
        line.text_length = text.end - line.text_start;
    }
}

/// What the runs of one entry of a line cover.
///
/// `content` holds the pen position where the entry's first run outside the hanging whitespace
/// starts and where its last one ends, which bound its content as [`Typesetter::stage`] bounds
/// a whole line's.
#[derive(Default)]
struct Part {
    text: Range<u32>,
    content: Option<(f32, f32)>,
    ink: Option<(f32, f32)>,
}

impl Part {
    /// Ends the content where the glyphs `glyphs` of a run end on a line whose origin lies at
    /// `origin`, leaving out how far they reach past the line's box as [`StagedGlyph`] tells, and
    /// starts it where they start when it is still empty.
    fn add_content(&mut self, origin: f64, glyphs: &[StagedGlyph]) {
        let Some(first) = glyphs.first() else {
            return;
        };
        let start = narrow(origin + first.content_pen);
        let inside = narrow(glyphs.iter().map(|glyph| glyph.inside).sum());
        self.content = Some((
            self.content.map_or(start, |(first, _)| first),
            start + inside,
        ));
    }
}

/// Writes the glyphs `glyphs` of a staged run as one run of `group`, and adds what they cover to
/// `part`.
///
/// Returns [`Error::InvalidPointSize`], and writes nothing, when the run's advance or its right
/// edge is not finite, or when the position of a glyph in the run or in the line is not
/// finite.
fn write_run(
    group: &mut LineGroupContents,
    part: &mut Part,
    line: &LineBox,
    run: &StagedRun,
    glyphs: &[StagedGlyph],
    whole: bool,
    units: &impl Fn(u32) -> u32,
) -> Result<(), Error> {
    let Some(first) = glyphs.first() else {
        return Ok(());
    };
    let covered = glyphs
        .iter()
        .map(|glyph| glyph.cluster)
        .min()
        .unwrap_or(run.range.start)
        ..glyphs
            .iter()
            .map(|glyph| glyph.cluster_end)
            .max()
            .unwrap_or(run.range.end);
    let range = if whole {
        run.range.clone()
    } else {
        covered.start.max(run.range.start)..covered.end.min(run.range.end)
    };
    let (text_start, text_end) = (units(range.start), units(range.end));
    let (left, advance) = if run.formula {
        let pens = glyphs.iter().map(|glyph| glyph.pen);
        let left = pens.fold(first.pen, f64::min);
        let right = glyphs
            .iter()
            .map(|glyph| glyph.pen + glyph.advance)
            .fold(left, f64::max);
        (left, narrow(right - left))
    } else {
        let advance = narrow(glyphs.iter().map(|glyph| glyph.advance).sum());
        (first.pen, advance)
    };
    let x = narrow(line.origin + left);
    let position = |glyph: &StagedGlyph| narrow(glyph.pen - left) + glyph.x_offset;
    let finite = |glyph: &StagedGlyph| {
        let position = position(glyph);
        position.is_finite()
            && (x + position).is_finite()
            && (line.baseline - glyph.y_offset).is_finite()
    };
    if !advance.is_finite() || !(x + advance).is_finite() || !glyphs.iter().all(finite) {
        return Err(Error::InvalidPointSize);
    }
    let has_vertical_offsets = glyphs.iter().any(|glyph| glyph.y_offset != 0.0);
    let first_vertical_offset = if has_vertical_offsets {
        index_of(group.vertical_offsets.len())
    } else {
        0
    };
    let first_glyph = index_of(group.glyphs.len());
    let keeps_pen_positions =
        !group.pen_positions.is_empty() || glyphs.iter().any(|glyph| glyph.x_offset != 0.0);
    if keeps_pen_positions && group.pen_positions.is_empty() {
        group.pen_positions = group.glyphs.iter().map(|glyph| glyph.x).collect();
    }
    for glyph in glyphs {
        group.glyphs.push(Glyph {
            id: glyph.id,
            cluster: u16::try_from(units(glyph.cluster) - text_start).unwrap_or(u16::MAX),
            x: position(glyph),
        });
        if keeps_pen_positions {
            group.pen_positions.push(narrow(glyph.pen - left));
        }
        if has_vertical_offsets {
            group.vertical_offsets.push(-glyph.y_offset);
        }
        if let Some((top, bottom)) = glyph.ink {
            part.ink = Some(part.ink.map_or((top, bottom), |(highest, lowest)| {
                (highest.min(top), lowest.max(bottom))
            }));
        }
    }
    group.runs.push(Run {
        font: run.font,
        style: run.style,
        bidi_level: run.level,
        has_vertical_offsets,
        has_color_glyphs: run.color,
        hangs: run.trailing,
        text_start,
        text_length: u16::try_from(text_end - text_start).unwrap_or(u16::MAX),
        x,
        advance,
        first_glyph,
        glyph_count: index_of(glyphs.len()),
        first_vertical_offset,
    });
    let covered = units(covered.start.min(range.start))..units(covered.end.max(range.end));
    part.text = if part.text.is_empty() {
        covered
    } else {
        part.text.start.min(covered.start)..part.text.end.max(covered.end)
    };
    if !run.trailing && !run.formula {
        part.add_content(line.origin, glyphs);
    }
    Ok(())
}

/// Fills `clusters` with the start and the glyph count of each grapheme cluster of a segment
/// that starts at `segment_start`, from the clusters that shaping gave its glyphs in visual
/// order, which run from right to left when `right_to_left` is set.
///
/// Each glyph belongs to the grapheme cluster that holds the start of its shaped cluster, or to
/// the segment's start when that grapheme cluster starts before the segment. That happens when
/// shaping puts the first characters of a grapheme cluster in a shaped cluster of the text
/// before it, which another segment holds.
fn group_clusters(
    clusters: &mut Vec<(u32, usize)>,
    analysis: &Analysis,
    shaped: impl Iterator<Item = u32>,
    right_to_left: bool,
    segment_start: u32,
) {
    clusters.clear();
    for cluster in shaped {
        match clusters.last_mut() {
            Some((last, count))
                if *last == cluster || !analysis.is_grapheme_boundary((*last).max(cluster)) =>
            {
                *last = (*last).min(cluster);
                *count += 1;
            }
            _ => clusters.push((cluster, 1)),
        }
    }
    let first = if right_to_left {
        clusters.last_mut()
    } else {
        clusters.first_mut()
    };
    if let Some((start, _)) =
        first.filter(|(start, _)| *start > segment_start && !analysis.is_grapheme_boundary(*start))
    {
        *start = (segment_start..*start)
            .rev()
            .find(|&offset| analysis.is_grapheme_boundary(offset))
            .unwrap_or(segment_start);
    }
}

/// Shapes `range` on its own into `glyphs`, replacing what they held, with the properties of the
/// item in `items` that holds it, and leaves out the characters at its end that end a line. When
/// `hyphenated` is set, the range ends a line that draws the soft hyphen at its end as a hyphen.
/// When `starts_line` is set, the range starts a line, which only a formula's glyphs tell. Text
/// of the item that `context` names before or after the range is shaped with it, as
/// [`shape_with_context`] shapes it.
fn shape_alone(
    (items, formulas): (&[Item], &Formulas),
    text: &str,
    fonts: &[FontInstance],
    (range, context): (Range<u32>, (Option<u32>, Option<u32>)),
    (starts_line, hyphenated): (bool, bool),
    glyphs: &mut Vec<ShapedGlyph>,
) -> Result<(), Error> {
    glyphs.clear();
    let Some(item) = items.get(items.partition_point(|item| item.range.end <= range.start)) else {
        return Ok(());
    };
    if let Some(formula) = item.formula {
        formulas.shape(formula, range, starts_line, glyphs);
        return Ok(());
    }
    let line = item.line((None, hyphenated.then_some(range.end)), hyphenated);
    let instance = &fonts[usize::from(item.font)];
    let shaping = (&item.properties(), &line);
    if shape_with_context(instance, text, (range.clone(), context), shaping, glyphs)? {
        return Ok(());
    }
    shape_text(instance, text, range, shaping, glyphs)
}

/// Shapes `range` of `text` after the glyphs in `glyphs` together with the text from `before` to
/// its start and from its end to `after`, and leaves out the glyphs of that text again, so that the
/// glyphs at each edge keep what the text beyond the edge gives them. With `after`, the line that
/// `line` describes runs on past the range. Returns whether it shaped them, which it does not when
/// neither is set or the shaping starts no cluster at an edge that takes text beyond it, and then
/// `glyphs` stay as they were.
fn shape_with_context(
    instance: &FontInstance,
    text: &str,
    (range, (before, after)): (Range<u32>, (Option<u32>, Option<u32>)),
    (properties, line): (&SegmentProperties, &LineProperties),
    glyphs: &mut Vec<ShapedGlyph>,
) -> Result<bool, Error> {
    if before.is_none() && after.is_none() {
        return Ok(false);
    }
    let line = if after.is_some() {
        LineProperties {
            line_end: None,
            hyphenated: false,
            ..*line
        }
    } else {
        *line
    };
    let first = glyphs.len();
    let shaped = before.unwrap_or(range.start)..after.unwrap_or(range.end);
    shape_text(instance, text, shaped, (properties, &line), glyphs)?;
    let starts = |offset: u32| glyphs[first..].iter().any(|glyph| glyph.cluster == offset);
    if before.is_some() && !starts(range.start) || after.is_some() && !starts(range.end) {
        glyphs.truncate(first);
        return Ok(false);
    }
    retain_clusters(glyphs, first, range);
    Ok(true)
}

/// Returns whether the end of a line at the end of `range` can decide where the mark that starts
/// `range` in `font` goes, because it lies within the reach that [`shape::line_end_reach`] finds.
fn line_end_places_leading_mark(font: &Font, text: &str, range: Range<usize>) -> bool {
    shape::leading_mark(font, &text[range.clone()]).is_some_and(|(offset, mark, _)| {
        range.end <= shape::line_end_reach(font, text, range.start + offset + mark.len_utf8())
    })
}

/// Keeps the glyphs from `first` on in `glyphs` whose clusters start in `range`, in their order.
fn retain_clusters(glyphs: &mut Vec<ShapedGlyph>, first: usize, range: Range<u32>) {
    let mut kept = first;
    for at in first..glyphs.len() {
        if range.contains(&glyphs[at].cluster) {
            glyphs[kept] = glyphs[at];
            kept += 1;
        }
    }
    glyphs.truncate(kept);
}

/// Shapes `range` of `text` with `properties` on the line that `line` describes after the glyphs in
/// `glyphs`, leaving each tab without an advance, which the line that holds the tab gives it, and
/// leaving out the characters that end a line at the end of `range`, as
/// [`shape_with_line_end`] shapes them.
///
/// A tab, which ends the item that holds it, shapes with the glyphs before it, so that they keep
/// their kerning against the tab's glyph, as in TextKit 2. Shaping can give part of that kerning
/// to the tab's own advance and offset, as it gives half of the kerning of `A` and a space in
/// Times New Roman to the space, and the glyph before the tab takes that part, so that the tab's
/// stop counts from where the kerned glyphs end. The part is what the tab's glyphs advance beyond
/// the same glyphs shaped alone, which keeps the tracking that every glyph of the font takes.
/// TextKit 2 puts the `b` of `AA\tb` in 20-point Times New Roman at 28 points, where the glyphs
/// before the tab end 0.552 point before the stop after the space's share and 0.335 point past it
/// without that share, as observed on macOS 27.0.1 (2026-12-17).
/// When shaping joins the tab to the glyphs before it, as a ligature of a letter and a space
/// would, the text before the tab and the tab are shaped apart, so that the tab keeps a glyph of
/// its own to move the pen to its tab stop.
fn shape_text(
    instance: &FontInstance,
    text: &str,
    range: Range<u32>,
    (properties, line): (&SegmentProperties, &LineProperties),
    glyphs: &mut Vec<ShapedGlyph>,
) -> Result<(), Error> {
    let first = glyphs.len();
    let line_end = line_break_start(text, &range);
    let line_end_character = text[bytes(&(line_end..range.end))].chars().next();
    let range = range.start..line_end;
    if !shape_with_line_end(
        instance,
        text,
        (range.clone(), line_end_character),
        (properties, line),
        glyphs,
    )? {
        shape::shape_line(instance, text, bytes(&range), properties, line, glyphs)
            .map_err(shaping_error)?;
    }
    if let Some(tab) = joined_tab(text, range.clone(), &glyphs[first..]) {
        glyphs.truncate(first);
        let mut parts = [range.start..tab, tab..range.end];
        if properties.direction == WritingDirection::RightToLeft {
            parts.reverse();
        }
        for part in parts {
            shape::shape_line(instance, text, bytes(&part), properties, line, glyphs)
                .map_err(shaping_error)?;
        }
    }
    let right_to_left = properties.direction == WritingDirection::RightToLeft;
    let mut alone = Vec::new();
    let mut at = first;
    while at < glyphs.len() {
        let cluster = glyphs[at].cluster;
        if text.as_bytes().get(index(cluster)) != Some(&b'\t') {
            at += 1;
            continue;
        }
        let end = (at..glyphs.len())
            .find(|&end| glyphs[end].cluster != cluster)
            .unwrap_or(glyphs.len());
        if alone.is_empty() {
            let tab = index(cluster);
            shape::shape(instance, text, tab..tab + 1, properties, &mut alone)
                .map_err(shaping_error)?;
        }
        let advance =
            |glyphs: &[ShapedGlyph]| glyphs.iter().map(|glyph| glyph.x_advance).sum::<f64>();
        let kerning = advance(&glyphs[at..end]) - advance(&alone);
        let offsets = (end - at == alone.len()).then_some(&alone);
        for (place, glyph) in glyphs[at..end].iter_mut().enumerate() {
            glyph.x_advance = 0.0;
            if let Some(own) = offsets.and_then(|offsets| offsets.get(place)) {
                glyph.x_offset = own.x_offset;
            }
        }
        let before = if right_to_left {
            Some(end).filter(|&before| before < glyphs.len())
        } else {
            at.checked_sub(1).filter(|&before| before >= first)
        };
        if let Some(before) = before {
            glyphs[before].x_advance += kerning;
        }
        at = end;
    }
    Ok(())
}

/// Shapes `range` of `text` together with `line_end`, the character that ends a line right after
/// it, and leaves out that character's glyphs, so that the glyphs before it keep their kerning
/// against it. Returns whether it shaped them, which it does not when `range` is empty, no such
/// character follows it, the line that `line` describes ends before that character, or shaping
/// joins the character to the glyphs before it. Then `glyphs` stay as they were.
///
/// Core Text shapes a character that ends a line as the glyph that the font maps to it, or as the
/// space glyph when the font maps none, and draws that glyph without an advance, but the glyph
/// before it takes the kerning of the pair. In `.SFNS-Regular` at 53 points, the period of `To.`
/// that a line feed ends advances 9.109 points, and 11.697 without the line feed, because the font
/// kerns a period and a space by −100 units at that size. The period that ends `بعداً بخوانم.`
/// right to left narrows the same, while U+2028, which the font maps to a glyph of its own, leaves
/// the period at 11.697 (macOS 27.0.1, 2026-12-20).
fn shape_with_line_end(
    instance: &FontInstance,
    text: &str,
    (range, line_end): (Range<u32>, Option<char>),
    (properties, line): (&SegmentProperties, &LineProperties),
    glyphs: &mut Vec<ShapedGlyph>,
) -> Result<bool, Error> {
    let Some(line_end) = line_end.filter(|_| !range.is_empty()) else {
        return Ok(false);
    };
    let end = range.end + offset_of(line_end.len_utf8());
    if line.line_end.is_some_and(|line_end| line_end < index(end)) {
        return Ok(false);
    }
    let first = glyphs.len();
    shape::shape_line(
        instance,
        text,
        bytes(&(range.start..end)),
        properties,
        line,
        glyphs,
    )
    .map_err(shaping_error)?;
    if !glyphs[first..]
        .iter()
        .any(|glyph| glyph.cluster == range.end)
    {
        glyphs.truncate(first);
        return Ok(false);
    }
    retain_clusters(glyphs, first, range);
    Ok(true)
}

/// Returns the tab that ends the shaped `range` of the text when none of `glyphs`, the glyphs
/// shaped from it, starts at the tab, because shaping joined it to the glyphs before it.
fn joined_tab(text: &str, range: Range<u32>, glyphs: &[ShapedGlyph]) -> Option<u32> {
    let tab = range.end.checked_sub(1)?;
    let joined = tab > range.start
        && text.as_bytes().get(index(tab)) == Some(&b'\t')
        && glyphs.iter().all(|glyph| glyph.cluster != tab);
    joined.then_some(tab)
}

/// Returns the advance of a tab at `pen`, measured from the start of its line in the
/// paragraph's direction, when the text after it, up to the next tab or the end of the line,
/// advances by `following`, together with where that text starts. Returns `None` when no tab
/// stop lies past `pen`.
///
/// The tab moves the pen to the next tab stop, as [`LineTabs::next`] finds it, and the text after
/// it starts at that stop, not at the sum of `pen` and the advance, which can round. When that
/// stop aligns left in a right-to-left paragraph, TextKit 2 instead ends the text after the tab
/// at the stop when that text, starting at `pen`, would end short of the stop by any distance,
/// and otherwise starts it at the stop. So the comparison is between where the text ends and the
/// stop, with no rounding between `pen` and `following`, not between the text and the room
/// before the stop. In Helvetica Neue at 10 points, TextKit 2 starts 33 copies of `bear`, which
/// advance by exactly 660 points, at a left-aligned stop at 660 points after a tab at the start of
/// the line, and it ends one `bear` at a stop 1e-14 point past 20 points, as observed on macOS
/// 27.0.1 (2026-12-18).
fn tab_advance(
    tabs: LineTabs<'_>,
    pen: Advance,
    following: Advance,
    right_to_left: bool,
) -> Option<(f64, Advance)> {
    let at = pen.total();
    let (stop, alignment) = tabs.next(at)?;
    let end = pen.plus(following).total();
    if right_to_left && alignment == TabAlignment::Left && end < stop {
        Some((stop - end, Advance::from(stop).minus(following)))
    } else {
        Some((stop - at, Advance::from(stop)))
    }
}

/// Fills `advances` with the advance of each tab of a line whose tab stops `tabs` holds, as
/// [`tab_advance`] gives it, and returns the pen at the end of the line's content, or the index
/// of the first tab that no tab stop lies past. A tab that starts the line without a stop past it
/// advances by 0 instead, so that every line holds some text.
///
/// `fields[0]` is the advance of the line's glyphs before its first tab, and each later entry
/// is that of its glyphs after a tab, up to the next tab or the end of its content. `trailing`
/// is the advance of the text after the content that counts toward the text after the last tab
/// in TextKit 2, such as the whitespace that hangs there.
fn tab_advances(
    tabs: LineTabs<'_>,
    fields: &[Advance],
    trailing: f64,
    right_to_left: bool,
    advances: &mut [f64],
) -> Result<f64, usize> {
    let count = fields.len().saturating_sub(1);
    let mut pen = fields.first().copied().unwrap_or_default();
    for (index, (&following, advance)) in fields[1..].iter().zip(advances).enumerate() {
        let after = if index + 1 == count {
            following.plus(Advance::from(trailing))
        } else {
            following
        };
        let start;
        (*advance, start) = match tab_advance(tabs, pen, after, right_to_left) {
            Some(placed) => placed,
            None if index == 0 && tabs.opens_line => (0.0, pen),
            None => return Err(index),
        };
        pen = start.plus(following);
    }
    Ok(pen.total())
}

/// Returns the advance of the glyphs in `glyphs` whose cluster starts before `content_end`.
fn content_width(glyphs: &[ShapedGlyph], content_end: u32) -> f64 {
    glyphs
        .iter()
        .filter(|glyph| glyph.cluster < content_end)
        .map(|glyph| glyph.x_advance)
        .sum()
}

/// Returns the glyph's ink and color, reading them from the font the first time.
///
/// The ink comes from the glyph's outline or image, as [`Font::extents`](crate::font::Font::extents)
/// measures them. A glyph that the font draws from an `SVG ` document, whose artwork read-fonts does
/// not measure, covers the font's bounding box instead.
fn glyph_info(
    cache: &mut HashMap<u32, GlyphInfo, BuildHasherDefault<GlyphKeyHasher>>,
    instance: &FontInstance,
    font: u16,
    glyph: u16,
) -> GlyphInfo {
    *cache
        .entry(u32::from(font) << 16 | u32::from(glyph))
        .or_insert_with(|| {
            let model = instance.font.model();
            let scale = instance.point_size / f32::from(model.units_per_em().max(1));
            let bitmap = instance.font.has_bitmap(glyph);
            let matrix = if bitmap {
                FontMatrix::IDENTITY
            } else {
                instance.matrix
            };
            let extents = if instance.font.has_svg_document(glyph) {
                None
            } else {
                instance.font.extents(glyph)
            };
            let ink = match extents {
                Some(extents) if extents.width > 0.0 || extents.height > 0.0 => {
                    Some(transformed_height(
                        matrix,
                        [extents.x_bearing, extents.x_bearing + extents.width],
                        instance.drawn_heights(
                            [extents.y_bearing - extents.height, extents.y_bearing],
                            bitmap,
                        ),
                        scale,
                    ))
                }
                Some(_) => None,
                None => {
                    let bounds = model.metrics().bounds;
                    Some(transformed_height(
                        matrix,
                        [font_units(bounds.x_min), font_units(bounds.x_max)],
                        [font_units(bounds.y_min), font_units(bounds.y_max)],
                        scale,
                    ))
                }
            };
            let ink = if bitmap {
                let (ascender, descender, _) = vertical_metrics(model);
                let (ascent, descent) = transformed_height(
                    matrix,
                    [0.0, 0.0],
                    [narrow(descender), narrow(ascender)],
                    scale,
                );
                Some(ink.map_or((ascent, descent), |(highest, lowest)| {
                    (highest.max(ascent), lowest.min(descent))
                }))
            } else {
                ink
            };
            GlyphInfo {
                ink,
                color: instance.font.is_color_glyph(glyph),
            }
        })
}

/// Returns the highest and the lowest y, in points, of the box whose x and y in font units lie in
/// `x` and `y`, once `matrix` transforms it and `scale` points to a font unit scale it.
fn transformed_height(matrix: FontMatrix, x: [f32; 2], y: [f32; 2], scale: f32) -> (f32, f32) {
    let heights = x
        .into_iter()
        .flat_map(|x| y.map(|y| matrix.apply(x, y).1 * scale));
    heights.fold(
        (f32::NEG_INFINITY, f32::INFINITY),
        |(highest, lowest), height| (highest.max(height), lowest.min(height)),
    )
}

/// Returns the text whose fonts give the line in `range` its metrics, which is the line without
/// the characters at its end that end a line in TextKit 2, or the whole line when it holds nothing
/// else. U+000B counts, as TextKit 2 does not end a line there.
fn metrics_range(text: &str, range: Range<u32>) -> Range<u32> {
    let line_ends: usize = text[bytes(&range)]
        .chars()
        .rev()
        .take_while(|&character| adds_empty_line(character))
        .map(char::len_utf8)
        .sum();
    let content_end = range.end - offset_of(line_ends);
    if content_end > range.start {
        range.start..content_end
    } else {
        range
    }
}

/// Returns whether a line that starts at `offset` starts a paragraph, as a line does at the start
/// of the text and after a line feed, a carriage return or U+2029, as in TextKit.
fn starts_paragraph(text: &str, offset: u32) -> bool {
    text[..index(offset)]
        .chars()
        .next_back()
        .is_none_or(ends_paragraph)
}

/// Returns whether `character` ends a paragraph, so that the line after it starts one, as a line
/// feed, a carriage return and U+2029 do.
pub(crate) fn ends_paragraph(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{2029}')
}

/// Returns whether `range` holds a whole paragraph of `text` that is nothing but a line end of one
/// character. A line feed, U+2029 and a carriage return that no line feed follows end a paragraph,
/// while a form feed, U+0085 and U+2028 end only a line, as in TextKit 2, so such a paragraph is
/// one of the first three or ends the text.
fn holds_empty_paragraph(text: &str, range: Range<u32>) -> bool {
    let ends_paragraph = |character: char, next: Option<char>| match character {
        '\n' | '\u{2029}' => true,
        '\r' => next != Some('\n'),
        _ => false,
    };
    let mut characters = text[bytes(&range)].chars();
    let (Some(character), None) = (characters.next(), characters.next()) else {
        return false;
    };
    let before = text[..bytes(&range).start].chars().next_back();
    let after = text[bytes(&range).end..].chars().next();
    adds_empty_line(character)
        && before.is_none_or(|before| ends_paragraph(before, Some(character)))
        && (after.is_none() || ends_paragraph(character, after))
}

/// Returns where the last character of `text` starts, or 0 when the text is empty.
fn last_start(text: &str) -> u32 {
    text.char_indices()
        .next_back()
        .map_or(0, |(index, _)| offset_of(index))
}

/// Returns the character whose font gives the empty line at the end of `text` its metrics. That
/// is the character before the text's last character when `font_before` is set and that
/// character does not end a line in TextKit 2, and the last character otherwise, so a carriage
/// return and line feed pair takes the line feed's font.
fn empty_line_metrics(text: &str, font_before: bool) -> Range<u32> {
    let mut characters = text.char_indices().rev();
    let Some((last, _)) = characters.next() else {
        return 0..0;
    };
    match characters.next() {
        Some((before, character)) if font_before && !adds_empty_line(character) => {
            offset_of(before)..offset_of(last)
        }
        _ => offset_of(last)..offset_of(text.len()),
    }
}

/// How many characters the last paragraph can hold before its line end and still give the empty
/// line after it the font of the last of them, as in TextKit 2.
const EMPTY_LINE_FONT_REACH: usize = 512;

/// The smallest size, in points scaled by the font matrix's vertical factor, at which the text
/// before the last line end can give the empty line after it its font, as in TextKit 2.
const EMPTY_LINE_FONT_MINIMUM_SIZE: f32 = 8.0;

/// Returns whether TextKit 2 can give the empty line after a paragraph that holds `character` in
/// `font` the font of the character before the paragraph's line end, by the character rules in
/// the module documentation.
fn keeps_font_before_line_end(font: &Font, character: char) -> bool {
    let category = CodePointMapData::<GeneralCategory>::new().get(character);
    if character == '\u{AD}' || category == GeneralCategory::Control {
        return character != '\t';
    }
    character <= '\u{FFFF}'
        && font.glyph(character).is_some()
        && !font.stands_in_unlisted(character)
        && !(GeneralCategoryGroup::Mark.contains(category)
            || category == GeneralCategory::Unassigned
            || matches!(
                character,
                '\u{2000}'..='\u{200F}'
                    | '\u{202A}'..='\u{202F}'
                    | '\u{205F}'..='\u{206F}'
                    | '\u{3000}'
                    | '\u{D780}'..='\u{F8FF}'
                    | '\u{FEFF}'
                    | '\u{FFF9}'..='\u{FFFB}'
            )
            || (matches!(character, '\u{0590}'..='\u{1CFF}' | '\u{A4D0}'..='\u{ABFF}')
                && !GeneralCategoryGroup::Punctuation.contains(category)
                && !GeneralCategoryGroup::Symbol.contains(category)))
}

/// Returns whether one font and one text style cover the text in `range`, however many style runs
/// carry them.
fn has_one_style(runs: &[StyleRun], range: Range<u32>) -> bool {
    let first = runs.partition_point(|run| run.range.end <= range.start);
    let mut covering = runs[first..]
        .iter()
        .take_while(|run| run.range.start < range.end)
        .map(|run| (run.font, run.style));
    covering
        .next()
        .is_none_or(|head| covering.all(|run| run == head))
}

/// Returns the height above the baseline, the largest descent and the depth below the baseline
/// of the line in `range`, from the fonts of the style runs that it holds.
///
/// A font instance with [`FontInstance::metrics`] adds its ascent, its descent and its descent
/// plus its leading as they are, unless `table_metrics` is true. Any other instance adds its
/// ascent and its descent from its tables, each rounded to a whole point, and its line gap as its
/// leading.
fn line_metrics(
    runs: &[StyleRun],
    fonts: &[FontInstance],
    range: Range<u32>,
    table_metrics: bool,
) -> (f64, f64, f64) {
    let first = runs.partition_point(|run| run.range.end <= range.start);
    let mut ascent = 0.0_f64;
    let mut descent = 0.0_f64;
    let mut below = 0.0_f64;
    for run in runs[first..]
        .iter()
        .take_while(|run| run.range.start < range.end)
    {
        let instance = &fonts[usize::from(run.font)];
        if let Some(metrics) = instance.metrics.filter(|_| !table_metrics) {
            ascent = ascent.max(metrics.ascent);
            descent = descent.max(metrics.descent);
            below = below.max(metrics.descent + metrics.leading.max(0.0));
            continue;
        }
        let model = instance.font.model();
        let units_per_em = f64::from(model.units_per_em().max(1));
        let (ascender, descender, line_gap) = vertical_metrics(model);
        let scale = decimal(instance.point_size) / units_per_em * decimal(instance.matrix.d.abs());
        let points = |units: f64| units * scale;
        ascent = ascent.max(f64::from(narrow(points(ascender).round())));
        descent = descent.max(f64::from(narrow(points(-descender).round())));
        below = below.max(f64::from(narrow(
            points(-descender).round() + points(line_gap).max(0.0),
        )));
    }
    (ascent, descent, below)
}

/// Returns the ascender, the descender and the line gap of a font in font units, from its `hhea`
/// table, then its `OS/2` table, then the box around its glyphs, or one em above the baseline.
fn vertical_metrics(model: &model::Font) -> (f64, f64, f64) {
    let metrics = model.metrics();
    let bounds = metrics.bounds;
    metrics.hhea_line.or(metrics.typo_line).map_or(
        if bounds.y_max > bounds.y_min {
            (bounds.y_max.to_f64(), bounds.y_min.to_f64(), 0.0)
        } else {
            (f64::from(model.units_per_em().max(1)), 0.0, 0.0)
        },
        |line| {
            (
                line.ascender.to_f64(),
                line.descender.to_f64(),
                line.line_gap.to_f64(),
            )
        },
    )
}

/// Whether `character` can stand among the tabs and whitespace at the end of a line's content that
/// hang or count toward the width of the line only as far as the end of its box, as in TextKit 2.
/// Besides a tab and the characters that hang, these are the figure space, the narrow no-break
/// space, and the nonspacing marks that shaping hides because they are default ignorable code
/// points, such as U+034F and the variation selectors.
pub(crate) fn is_tab_whitespace(character: char) -> bool {
    matches!(character, '\t' | '\u{2007}' | '\u{202F}')
        || hangs(character)
        || CodePointMapData::<GeneralCategory>::new().get(character)
            == GeneralCategory::NonspacingMark
            && CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
}

/// Whether a character can hang past the end of a line, as it does at the end of a line that
/// starts and ends at a mandatory break when only such characters follow it.
///
/// These are the characters that [`hangs`] tells, the figure space and the narrow no-break
/// space. TextKit 2 hangs those two on such a line even before a word joiner, but not on a line
/// that starts at a soft break. A line separator, U+0085 and a form feed end such a line as a
/// line feed does. In Arial at 17 points and 38 points wide, `"aaaa\u{2007}\u{2060}"` stays on
/// one line, while `"xxx aaaa\u{2007}\u{2060}"` breaks before the figure space, as on macOS
/// 27.0.1 (2026-12-18).
pub(crate) fn can_hang(character: char) -> bool {
    matches!(character, '\u{2007}' | '\u{202F}') || hangs(character)
}

/// Whether a character is a space that hangs past the end of a line that ends at a break
/// opportunity or at the end of the text, when only such spaces follow it.
///
/// These are the characters with the Unicode `White_Space` property other than the tab, so they
/// add the figure space and the narrow no-break space to the spaces that [`hangs`] tells.
/// TextKit 2 hangs those two at such a break before such spaces, while a word joiner or U+200D
/// after them keeps them counted. It hangs them before a zero-width space too, but keeps a narrow
/// no-break space there at the bidi level of the text before it, while a line here draws the text
/// that hangs at the paragraph's level, so they count before a zero-width space. TextKit 2 also
/// counts them where a line breaks between grapheme clusters right after them, while a no-break
/// space hangs there. In Arial at 17 points and 38 points wide, `"aaaa\u{2007} b"` keeps the
/// figure space on the first line, while `"aaaa\u{2007}b"` and `"aaaa\u{2007}\u{2060} b"`
/// break before it, as on macOS 27.0.1 (2026-12-18).
fn hangs_as_space(character: char) -> bool {
    character != '\t' && character.is_whitespace()
}

/// Whether a character hangs past the end of any line, as [`hangs`] tells, and draws nothing, as
/// a zero-width space or U+200E does.
fn hangs_invisibly(character: char) -> bool {
    hangs(character) && !character.is_whitespace()
}

/// Returns where the characters at the end of `range` of `text` that hang and draw nothing, as
/// [`hangs_invisibly`] tells, start, when from one to [`MAX_REACH`] of them lie there, so that a
/// long run of them costs no more than a short one.
fn invisible_suffix(text: &str, range: Range<u32>) -> Option<u32> {
    let (count, length) = text[bytes(&range)]
        .chars()
        .rev()
        .take(MAX_REACH + 1)
        .take_while(|&character| hangs_invisibly(character))
        .fold((0, 0), |(count, length), character| {
            (count + 1, length + character.len_utf8())
        });
    (1..=MAX_REACH)
        .contains(&count)
        .then(|| range.end - offset_of(length))
}

/// Whether a character hangs past the end of any line when only such characters follow it.
///
/// These are the characters with the Unicode `White_Space` property other than the tab, which
/// TextKit counts toward the width, and the figure space and the narrow no-break space, which
/// hang only as [`can_hang`] and [`hangs_as_space`] tell. They also include the
/// invisible characters that rule L1 treats as whitespace, such as a zero-width space, and the
/// directional marks U+061C, U+200E and U+200F, which are invisible too. A boundary neutral hangs
/// only when it is a default ignorable code point, which shaping hides, so a control character
/// such as U+001B or a noncharacter such as U+FFFF does not, because it shapes to a glyph.
pub(crate) fn hangs(character: char) -> bool {
    match character {
        '\u{0A}'..='\u{0D}'
        | ' '
        | '\u{85}'
        | '\u{A0}'
        | '\u{1680}'
        | '\u{2000}'..='\u{2006}'
        | '\u{2008}'..='\u{200A}'
        | '\u{2028}'
        | '\u{2029}'
        | '\u{205F}'
        | '\u{3000}'
        | '\u{061C}'
        | '\u{200E}'
        | '\u{200F}' => true,
        '\t' | '\u{2007}' | '\u{202F}' => false,
        _ => match CodePointMapData::<BidiClass>::new().get(character) {
            BidiClass::BoundaryNeutral => {
                CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
            }
            class => resets_at_line_end(class),
        },
    }
}

/// Whether a character always ends the line it stands on, as a line feed does.
pub(crate) fn ends_line(character: char) -> bool {
    matches!(
        character,
        '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// Finds where the grapheme cluster that holds an offset starts, and remembers the cluster it
/// found last, so that offsets that move through the text in one direction take time linear in
/// the distance they move.
struct GraphemeStarts<'a> {
    analysis: &'a Analysis,
    /// A grapheme boundary and an offset after it, with no boundary between them.
    known: Cell<(u32, u32)>,
}

impl<'a> GraphemeStarts<'a> {
    fn new(analysis: &'a Analysis) -> Self {
        Self {
            analysis,
            known: Cell::new((0, 0)),
        }
    }

    /// Returns where the grapheme cluster that holds the character at `offset` starts.
    fn of(&self, offset: u32) -> u32 {
        if self.analysis.is_grapheme_boundary(offset) {
            return offset;
        }
        let (start, end) = self.known.get();
        if (start..=end).contains(&offset) {
            return start;
        }
        let floor = if offset > end { end + 1 } else { 0 };
        let found = (floor..=offset)
            .rev()
            .find(|&boundary| self.analysis.is_grapheme_boundary(boundary))
            .unwrap_or(start);
        self.known.set((found, offset));
        found
    }
}

/// Returns those of an item's `glyphs`, which are in the visual order of a run in one direction,
/// that belong to the grapheme cluster that the glyphs at `from` belong to or to text after it,
/// with the start of that cluster, or all of them and `None` when every one starts after `from`.
fn glyphs_from<'a>(
    glyphs: &'a [ShapedGlyph],
    from: u32,
    right_to_left: bool,
    starts: &GraphemeStarts<'_>,
) -> (&'a [ShapedGlyph], Option<u32>) {
    let last_before = if right_to_left {
        glyphs.get(glyphs.partition_point(|glyph| glyph.cluster > from))
    } else {
        glyphs[..glyphs.partition_point(|glyph| glyph.cluster <= from)].last()
    };
    let Some(start) = last_before.map(|glyph| starts.of(glyph.cluster)) else {
        return (glyphs, None);
    };
    if right_to_left {
        let end = glyphs.partition_point(|glyph| glyph.cluster >= start);
        (&glyphs[..end], Some(start))
    } else {
        let first = glyphs.partition_point(|glyph| glyph.cluster < start);
        (&glyphs[first..], Some(start))
    }
}

/// Returns whether the character before `offset` is a variation selector.
fn ends_with_selector(text: &str, offset: u32) -> bool {
    text[..index(offset)]
        .chars()
        .next_back()
        .is_some_and(is_variation_selector)
}

/// Gives each grapheme cluster in `fixed` the font given with it, and keeps the fonts of the rest
/// of `runs`. `fixed` holds whole grapheme clusters in the order of the text, and each lies inside
/// one run.
fn give_fixed_fonts(runs: &mut Vec<StyleRun>, fixed: &[(Range<u32>, u16)]) {
    let mut fixed = fixed.iter().peekable();
    for run in mem::take(runs) {
        let mut start = run.range.start;
        while let Some((range, font)) = fixed.next_if(|(range, _)| range.start < run.range.end) {
            if start < range.start {
                push_run(runs, start..range.start, run.font, run.style);
            }
            push_run(runs, range.clone(), *font, run.style);
            start = range.end;
        }
        if start < run.range.end {
            push_run(runs, start..run.range.end, run.font, run.style);
        }
    }
}

/// Adds a run for the text in `range` to `runs`, joining it to the last run when that run ends
/// where it starts and has the same font and style.
fn push_run(runs: &mut Vec<StyleRun>, range: Range<u32>, font: u16, style: u16) {
    match runs.last_mut() {
        Some(last) if last.range.end == range.start && (last.font, last.style) == (font, style) => {
            last.range.end = range.end;
        }
        _ => runs.push(StyleRun { range, font, style }),
    }
}

/// Adds to `boundaries` a boundary at each shaped cluster of `glyphs`, glyphs of `item`, that
/// starts after the item's start, with the advance before it, which counts on from `advance` in
/// the order of the text.
fn add_cluster_boundaries(
    boundaries: &mut Vec<Boundary>,
    glyphs: &[ShapedGlyph],
    item: &Item,
    advance: &mut Advance,
) {
    let clusters = glyphs.chunk_by(|a, b| a.cluster == b.cluster);
    let mut add = |cluster: &[ShapedGlyph]| {
        let offset = cluster
            .first()
            .map_or(item.range.start, |glyph| glyph.cluster);
        if offset > item.range.start {
            boundaries.push(Boundary {
                offset,
                advance: *advance,
                safe: !cluster.iter().any(|glyph| glyph.unsafe_to_break),
                joins: !cluster.iter().any(|glyph| glyph.unsafe_to_concat),
                edge: false,
                last_end: offset,
            });
        }
        for glyph in cluster {
            advance.add(glyph.x_advance);
        }
    };
    if is_right_to_left(item.level) {
        clusters.rev().for_each(&mut add);
    } else {
        clusters.for_each(&mut add);
    }
}

/// Adds to `boundaries` the boundary before the characters at the end of `item` that end a line,
/// which shaping leaves out, and starts `advance` again after them, from the last mandatory break.
fn end_item(boundaries: &mut Vec<Boundary>, text: &str, item: &Item, advance: &mut Advance) {
    let shaped_end = line_break_start(text, &item.range);
    if shaped_end > item.range.start && shaped_end < item.range.end {
        boundaries.push(Boundary::edge(shaped_end, *advance));
    }
    if shaped_end < item.range.end {
        *advance = Advance::default();
    }
}

/// Returns the offset of the mark that starts `range` of `text` after characters that shaping
/// hides in `font`, with the offset of the last character that can decide whether it moves when it
/// starts a right-to-left line, as [`Item::line_end_mark`] holds them.
fn line_end_mark(font: &Font, text: &str, range: Range<u32>) -> Option<(u32, u32)> {
    let (offset, mark, _) = shape::leading_mark(font, &text[bytes(&range)])?;
    let reach = shape::line_end_reach(font, text, index(range.start) + offset + mark.len_utf8());
    Some((range.start + offset_of(offset), offset_of(reach)))
}

/// Returns the direction of the first character of `text` whose bidi class is strong, skipping
/// the characters from an isolate initiator to its matching pop directional isolate, as rule P2
/// of UAX #9 finds it in a paragraph, or `None` when there is none.
fn first_strong_direction(text: &str) -> Option<WritingDirection> {
    let classes = CodePointMapData::<BidiClass>::new();
    let mut isolates = 0_usize;
    for character in text.chars() {
        match classes.get(character) {
            BidiClass::LeftToRightIsolate
            | BidiClass::RightToLeftIsolate
            | BidiClass::FirstStrongIsolate => isolates += 1,
            BidiClass::PopDirectionalIsolate => isolates = isolates.saturating_sub(1),
            BidiClass::LeftToRight if isolates == 0 => return Some(WritingDirection::LeftToRight),
            BidiClass::RightToLeft | BidiClass::ArabicLetter if isolates == 0 => {
                return Some(WritingDirection::RightToLeft);
            }
            _ => {}
        }
    }
    None
}

/// Whether TextKit 2 adds an empty line after `character` when it ends the text.
fn adds_empty_line(character: char) -> bool {
    ends_line(character) && character != '\u{0B}'
}

/// Returns where the characters that end a line start at the end of `range`, or the end of
/// `range` when it ends with none.
fn line_break_start(text: &str, range: &Range<u32>) -> u32 {
    let breaks: usize = text[bytes(range)]
        .chars()
        .rev()
        .take_while(|&character| ends_line(character))
        .map(char::len_utf8)
        .sum();
    range.end - offset_of(breaks)
}

/// How rule L1 treats a grapheme cluster, from the bidi classes of its characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reset {
    /// Every character is whitespace, which takes the paragraph's level when only whitespace or
    /// a separator follows it.
    Whitespace,
    /// A character is neither whitespace nor a separator, so the cluster keeps its level.
    Content,
    /// A character is a segment or paragraph separator, which takes the paragraph's level with
    /// the whitespace before it.
    Separator,
}

impl Reset {
    fn of(class: BidiClass) -> Self {
        if matches!(
            class,
            BidiClass::SegmentSeparator | BidiClass::ParagraphSeparator
        ) {
            Self::Separator
        } else if resets_at_line_end(class) {
            Self::Whitespace
        } else {
            Self::Content
        }
    }

    /// Adds the cluster in `cluster` to the separators, or to the whitespace that starts at
    /// `whitespace_start`.
    fn apply(
        self,
        cluster: Range<u32>,
        whitespace_start: &mut Option<u32>,
        separators: &mut Vec<Range<u32>>,
    ) {
        match self {
            Self::Whitespace => {
                whitespace_start.get_or_insert(cluster.start);
            }
            Self::Content => *whitespace_start = None,
            Self::Separator => {
                let start = whitespace_start.take().unwrap_or(cluster.start);
                push_merged(separators, start..cluster.end);
            }
        }
    }
}

/// Whether rule L1 gives a character of `class` the paragraph's level when only such characters
/// follow it on the line.
fn resets_at_line_end(class: BidiClass) -> bool {
    matches!(
        class,
        BidiClass::WhiteSpace
            | BidiClass::LeftToRightIsolate
            | BidiClass::RightToLeftIsolate
            | BidiClass::FirstStrongIsolate
            | BidiClass::PopDirectionalIsolate
            | BidiClass::BoundaryNeutral
            | BidiClass::LeftToRightEmbedding
            | BidiClass::RightToLeftEmbedding
            | BidiClass::LeftToRightOverride
            | BidiClass::RightToLeftOverride
            | BidiClass::PopDirectionalFormat
    )
}

/// Adds `range` to `ranges`, joining it with the last range when the two meet.
fn push_merged(ranges: &mut Vec<Range<u32>>, range: Range<u32>) {
    match ranges.last_mut() {
        Some(last) if last.end >= range.start => last.end = last.end.max(range.end),
        _ => ranges.push(range),
    }
}

/// Returns the glyphs in `glyphs` of `source` whose clusters start inside `range`, which lie
/// next to each other because clusters only grow, or only shrink in right-to-left text.
fn cluster_slice(
    source: &[ShapedGlyph],
    glyphs: Range<usize>,
    right_to_left: bool,
    range: Range<u32>,
) -> Range<usize> {
    let slice = &source[glyphs.clone()];
    let (start, end) = if right_to_left {
        (
            slice.partition_point(|glyph| glyph.cluster >= range.end),
            slice.partition_point(|glyph| glyph.cluster >= range.start),
        )
    } else {
        (
            slice.partition_point(|glyph| glyph.cluster < range.start),
            slice.partition_point(|glyph| glyph.cluster < range.end),
        )
    };
    glyphs.start + start..glyphs.start + end
}

/// Returns the length of `text` once it, its style runs `given`, the point sizes of their `fonts`
/// and `style` can be laid out, or the error that [`Typesetter::lay_out`] returns for them.
fn check_input(
    text: &str,
    given: &[StyleRun],
    fonts: &[FontInstance],
    style: &ParagraphStyle,
) -> Result<u32, Error> {
    let length = u32::try_from(text.len()).map_err(|_| Error::TextTooLong)?;
    check_style(style)?;
    check_runs(text, given, fonts.len())?;
    if given.iter().any(|run| {
        let size = fonts[usize::from(run.font)].point_size;
        !size.is_finite() || size < 0.0
    }) {
        return Err(Error::InvalidPointSize);
    }
    Ok(length)
}

/// Returns [`Error::InvalidMetrics`] when the font of one of `runs` has metrics that are not
/// finite.
fn check_metrics(runs: &[StyleRun], fonts: &[FontInstance]) -> Result<(), Error> {
    if runs.iter().any(|run| {
        fonts[usize::from(run.font)]
            .metrics
            .is_some_and(|metrics| !metrics.is_finite())
    }) {
        return Err(Error::InvalidMetrics);
    }
    Ok(())
}

fn check_style(style: &ParagraphStyle) -> Result<(), Error> {
    let valid = style.width >= 0.0
        && style.first_line_head_indent.is_finite()
        && style.head_indent.is_finite()
        && style.tail_indent.is_finite()
        && style.tab_stops.iter().all(|stop| stop.location.is_finite())
        && style.default_tab_interval.is_finite()
        && style.default_tab_interval >= 0.0
        && style.minimum_line_height.is_finite()
        && style.minimum_line_height >= 0.0
        && style.line_spacing.is_finite()
        && style.line_spacing >= 0.0;
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidStyle)
    }
}

/// Returns `runs`, or a copy of them that [`end_runs_with_clusters`] aligned when one of them ends
/// inside a grapheme cluster of `analysis`.
fn runs_ending_with_clusters<'a>(
    runs: &'a [StyleRun],
    analysis: &Analysis,
    length: u32,
) -> Cow<'a, [StyleRun]> {
    if runs
        .iter()
        .all(|run| analysis.is_grapheme_boundary(run.range.end))
    {
        Cow::Borrowed(runs)
    } else {
        let mut aligned = runs.to_vec();
        end_runs_with_clusters(&mut aligned, analysis, length);
        Cow::Owned(aligned)
    }
}

/// Moves the end of each of `runs` that lies inside a grapheme cluster of `analysis` to the end of
/// that cluster, so that the cluster takes the font and the style of its first character, and drops
/// the runs left without text. `runs` cover the `length` bytes of the analyzed text in order.
fn end_runs_with_clusters(runs: &mut Vec<StyleRun>, analysis: &Analysis, length: u32) {
    let mut start = 0;
    runs.retain_mut(|run| {
        let mut end = run.range.end.max(start);
        while end < length && !analysis.is_grapheme_boundary(end) {
            end += 1;
        }
        run.range = start..end;
        start = end;
        !run.range.is_empty()
    });
}

fn check_runs(text: &str, runs: &[StyleRun], fonts: usize) -> Result<(), Error> {
    let mut expected = 0;
    for run in runs {
        let valid = run.range.start == expected
            && run.range.end > run.range.start
            && text.is_char_boundary(index(run.range.end))
            && usize::from(run.font) < fonts;
        if !valid {
            return Err(Error::InvalidRuns);
        }
        expected = run.range.end;
    }
    if index(expected) == text.len() {
        Ok(())
    } else {
        Err(Error::InvalidRuns)
    }
}

fn shaping_error(error: shape::Error) -> Error {
    match error {
        shape::Error::InvalidRange => Error::InvalidRuns,
        shape::Error::InvalidPointSize => Error::InvalidPointSize,
        shape::Error::InvalidMatrix => Error::InvalidMatrix,
        _ => Error::Shaping,
    }
}

/// Returns the end of the [`SHAPING_CONTEXT`] characters after `offset` in `text`, which HarfRust
/// takes as context when it shapes text that ends at `offset`, or `u32::MAX` when fewer follow,
/// because shaping then also reads where `text` ends.
fn context_end(text: &str, offset: u32) -> u32 {
    let mut characters = text[index(offset)..].char_indices();
    match characters.nth(SHAPING_CONTEXT - 1) {
        Some((at, character)) => offset + offset_of(at + character.len_utf8()),
        None => u32::MAX,
    }
}

fn is_right_to_left(level: u8) -> bool {
    level % 2 == 1
}

/// Adds `length` to `spent` and returns `true` when the sum stays within twice [`MAX_REACH`]
/// times `measured_to`, or returns `false` and leaves `spent` as it was.
fn within_checks(spent: &mut u64, length: u32, measured_to: u32) -> bool {
    let checked = *spent + u64::from(length);
    if checked > u64::from(measured_to) * 2 * MAX_REACH as u64 {
        return false;
    }
    *spent = checked;
    true
}

/// Returns whether content that advances by `advance` points fits `width`, which it does up to
/// [`FIT_TOLERANCE`] past the width. Its edges span the magnitude of the advance, which glyphs
/// with negative advances can make negative.
fn fits_width(advance: f64, width: f64) -> bool {
    advance.abs() - FIT_TOLERANCE <= width
}

/// Where the line of a display formula puts the formula's rows and their tags, as [`place_rows`]
/// gives it.
#[derive(Debug, PartialEq)]
struct PlacedRows {
    /// The x of the formula's left edge from the left edge of the line's box.
    formula: f64,
    /// The rows and then the tags of the rows that have one, in the order of their glyphs.
    parts: Vec<PlacedPart>,
    /// How far down the tags below their rows move the last row.
    shift: f32,
    /// The left and right edges of the tags together from the formula's left edge.
    tags: (f64, f64),
    /// The height above the formula's baseline and the depth below it that the tags reach.
    extent: (f32, f32),
}

/// A row of a display formula or its tag on the formula's line.
#[derive(Debug, PartialEq)]
struct PlacedPart {
    glyphs: Range<usize>,
    rules: Range<usize>,
    /// The x that the part's glyphs and rules count from, from the formula's left edge.
    x: f64,
    /// The y that the part's glyphs and rules count from, below the formula's baseline.
    y: f32,
}

impl PlacedRows {
    /// Returns the part that holds the formula's glyph at `glyph`.
    fn part_of_glyph(&self, glyph: usize) -> Option<&PlacedPart> {
        let parts = &self.parts;
        parts.get(parts.partition_point(|part| part.glyphs.end <= glyph))
    }

    /// Returns the part that holds the formula's rule at `rule`.
    fn part_of_rule(&self, rule: usize) -> Option<&PlacedPart> {
        let parts = &self.parts;
        parts.get(parts.partition_point(|part| part.rules.end <= rule))
    }
}

/// Returns the room that a tag takes, which is none when its advance is negative.
fn tag_advance(tag: &FormulaTag) -> f64 {
    f64::from(tag.width).max(0.0)
}

/// Returns how much of the line a row takes to the left of its tag, which for a row of an `align`
/// starts at the left edge of the formula.
fn reach(row: &FormulaRow) -> f64 {
    let left = if row.centers { row.left } else { 0.0 };
    f64::from(row.right) - f64::from(left)
}

/// Returns the tag of `row` when it stays on the row's baseline on a line of `line_width`, which
/// holds the row, the tag and twice the tag's separation or a tag that takes no room.
fn tag_beside(row: &FormulaRow, line_width: f64) -> Option<&FormulaTag> {
    row.tag.as_ref().filter(|tag| {
        let width = tag_advance(tag);
        width <= 0.0
            || fits_width(
                reach(row) + width + 2.0 * f64::from(tag.separation),
                line_width,
            )
    })
}

/// Places the `rows` of a display formula of `width` and their tags on a line whose box has the
/// width and aligns in the direction that `line` gives, centering the formula when it is `closed`,
/// as amsmath 2.18f places the rows of `gather` and `align` in `\calc@shift@gather` and
/// `\calc@shift@align`. The first of them also places the `\eqno` of an `equation`, which is TeX's
/// own rule in sections 1199 to 1205 of TeX: The Program.
///
/// Each tag sits at the right edge of the line's box, beside its row when [`tag_beside`] finds room
/// there. Otherwise it moves below the row and moves the rows after it down.
///
/// A closed formula is centered in the line's box. A row that centers by itself is centered in the
/// room left of a tag beside it when the room beside the row is less than four times the tag's
/// width. When a row of an `align` would end within its tag's width of a tag beside it, all rows
/// move left so far that this row is in the middle between the left edge and its tag. An open
/// formula starts at the start edge, which in a right-to-left line lies before the tags beside it.
/// An empty tag, such as one that streaming has just opened, takes no room and moves nothing.
/// A formula wider than the line starts at its left edge. On a line of infinite width, the formula
/// starts at the left edge and the widest tag follows at twice the separation, so a line as wide
/// as their extent holds both.
fn place_rows(
    rows: &[FormulaRow],
    width: f64,
    (line_width, direction): (f64, WritingDirection),
    closed: bool,
) -> PlacedRows {
    let follows = !line_width.is_finite();
    let line_width = if follows {
        let tags = rows.iter().filter_map(|row| row.tag.as_ref());
        width
            + tags
                .map(|tag| tag_advance(tag) + 2.0 * f64::from(tag.separation))
                .fold(0.0, f64::max)
    } else {
        line_width
    };
    let closed = closed && !follows;
    let room = line_width - width;
    let centered = |row: &FormulaRow| {
        let room = line_width - reach(row);
        let tag_width = tag_beside(row, line_width).map_or(0.0, tag_advance);
        let room = if room < 4.0 * tag_width {
            room - tag_width
        } else {
            room
        };
        (room / 2.0).max(0.0)
    };
    let together = rows.iter().any(|row| !row.centers);
    let before_tag = |row: &FormulaRow| {
        tag_beside(row, line_width)
            .filter(|tag| tag_advance(tag) > 0.0)
            .map(|tag| {
                line_width - tag_advance(tag) - f64::from(tag.separation) - f64::from(row.right)
            })
    };
    let formula = if !fits_width(width, line_width) {
        0.0
    } else if closed && together {
        rows.iter().rev().fold(room / 2.0, |left, row| {
            let tag_width = tag_beside(row, line_width).map_or(0.0, tag_advance);
            let end = f64::from(row.right) + tag_width;
            if left + end + tag_width > line_width {
                left.min((line_width - end) / 2.0)
            } else {
                left
            }
        })
    } else if closed {
        rows.iter().map(centered).fold(f64::INFINITY, f64::min)
    } else if direction == WritingDirection::RightToLeft && !follows {
        rows.iter().filter_map(before_tag).fold(room, f64::min)
    } else {
        0.0
    }
    .max(0.0);
    let mut parts = Vec::with_capacity(2 * rows.len());
    let mut tags = Vec::with_capacity(rows.len());
    let mut shift = 0.0;
    let mut edges = (f64::INFINITY, f64::NEG_INFINITY);
    let mut extent = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for row in rows {
        let x = if !row.centers {
            0.0
        } else if closed {
            centered(row) - formula - f64::from(row.left)
        } else {
            before_tag(row).map_or(0.0, |left| (left - formula).min(0.0))
        };
        parts.push(PlacedPart {
            glyphs: row.glyphs.clone(),
            rules: row.rules.clone(),
            x,
            y: shift,
        });
        let Some(tag) = &row.tag else {
            continue;
        };
        let mut baseline = row.baseline + shift;
        if tag_beside(row, line_width).is_none() {
            baseline += tag.shifted_baseline;
            shift += tag.shift;
        }
        let x = (line_width - tag_advance(tag)).max(0.0) - formula;
        edges = (edges.0.min(x), edges.1.max(x + tag_advance(tag)));
        extent = (
            extent.0.max(tag.height - baseline),
            extent.1.max(tag.depth + baseline),
        );
        tags.push(PlacedPart {
            glyphs: tag.glyphs.clone(),
            rules: tag.rules.clone(),
            x,
            y: baseline,
        });
    }
    parts.append(&mut tags);
    PlacedRows {
        formula,
        parts,
        shift,
        tags: edges,
        extent,
    }
}

/// Returns whether the box, the glyphs, the rules and the rows of `layout` hold only finite
/// positions, advances and sizes, no rule has a negative width or height, and the rows and then
/// their tags hold the glyphs and rules of the layout in order, when it has rows. A tag's depth
/// cannot lie above its height, and its separation, its shifted baseline and its shift cannot be
/// negative.
fn layout_is_valid(layout: &FormulaLayout) -> bool {
    let mut end = (0, 0);
    let mut follows = |glyphs: &Range<usize>, rules: &Range<usize>| {
        let valid = (glyphs.start, rules.start) == end
            && glyphs.start <= glyphs.end
            && rules.start <= rules.end;
        end = (glyphs.end, rules.end);
        valid
    };
    let tags = || layout.rows.iter().filter_map(|row| row.tag.as_ref());
    let ordered = layout
        .rows
        .iter()
        .all(|row| follows(&row.glyphs, &row.rules))
        && tags().all(|tag| follows(&tag.glyphs, &tag.rules));
    let holds_all = layout.rows.is_empty() || end == (layout.glyphs.len(), layout.rules.len());
    [layout.width, layout.height, layout.depth]
        .iter()
        .all(|value| value.is_finite())
        && ordered
        && holds_all
        && layout.rows.iter().all(|row| {
            [row.left, row.right, row.baseline]
                .iter()
                .all(|value| value.is_finite())
                && row.left <= row.right
        })
        && tags().all(|tag| {
            [
                tag.width,
                tag.height,
                tag.depth,
                tag.separation,
                tag.shifted_baseline,
                tag.shift,
            ]
            .iter()
            .all(|value| value.is_finite())
                && tag.depth >= -tag.height
                && tag.separation >= 0.0
                && tag.shifted_baseline >= 0.0
                && tag.shift >= 0.0
        })
        && layout.glyphs.iter().all(|glyph| {
            [glyph.x, glyph.y, glyph.advance]
                .iter()
                .all(|value| value.is_finite())
        })
        && layout.rules.iter().all(|rule| {
            [rule.x, rule.y, rule.width, rule.height]
                .iter()
                .all(|value| value.is_finite())
                && rule.width >= 0.0
                && rule.height >= 0.0
        })
}

/// Converts a font unit value to `f32`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "font unit values come from 16-bit fields and their variations, far inside f32's range"
)]
fn font_units(value: F48Dot16) -> f32 {
    value.to_f64() as f32
}

/// Converts a range of byte offsets to the `usize` range that indexes the text.
fn bytes(range: &Range<u32>) -> Range<usize> {
    index(range.start)..index(range.end)
}

/// Converts a byte offset to the `usize` that indexes the text.
fn index(offset: u32) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

/// Converts a byte offset inside text that [`Typesetter::lay_out`] has checked to be shorter than
/// 4 GiB.
fn offset_of(offset: usize) -> u32 {
    u32::try_from(offset).unwrap_or(u32::MAX)
}

/// Converts an index into a line group's arrays, which hold at most a few thousand entries.
fn index_of(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}
