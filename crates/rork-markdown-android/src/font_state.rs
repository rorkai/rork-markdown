//! The functions behind the Kotlin class `FontState`, and the fonts of the system for the layout.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError, Weak};

use rork_markdown_layout::analysis::BreakIterator;
use rork_markdown_layout::fallback::BaseCoverage;
use rork_markdown_layout::font::Font;
use rork_markdown_layout::font_state::{self, FontFallback, Host, ParagraphText};
use rork_markdown_layout::language::Languages;
use rork_markdown_layout::shape::{FeatureSetting, FontInstance};
use rork_markdown_layout::typesetter::{ParagraphStyle, StyleRun};

use crate::callbacks::{self, FontRequest};
use crate::font_file::{self, FontFile, MappedFile};
use crate::jni::{Environment, NativeMethod, RawEnvironment, Reference};
use crate::style::{FIRST_OF_APP, SANS_SERIF};
use crate::{Failure, call, free, give, share};

/// The distance in pixels between the tab stops of a text, which is that of a `TextView`.
const TAB_INTERVAL: f64 = 20.0;

/// The characters that Android keeps in the fallback font of the character before them.
///
/// The table names the versions of Android that it was checked on, and a test on the emulators
/// compares it with Android.
static KEPT_IN_FALLBACK_FONT: LazyLock<Vec<char>> = LazyLock::new(|| {
    include_str!("../tables/kept-in-fallback-font.txt")
        .lines()
        .filter_map(|line| u32::from_str_radix(line.split(' ').next()?, 16).ok())
        .filter_map(char::from_u32)
        .collect()
});

/// The math font, once a text needed it and the app had it.
static MATH_FONT: OnceLock<Font> = OnceLock::new();

/// Returns the functions that `CoreLibrary` declares for a font state.
pub fn functions() -> [NativeMethod; 6] {
    [
        NativeMethod::new(c"fontStateCreate", c"([B)J", create as *const _),
        NativeMethod::new(c"fontStateAddFont", c"(JIIZF)I", add_font as *const _),
        NativeMethod::new(c"fontStateFont", c"(JI)[B", font as *const _),
        NativeMethod::new(c"fontStateFontCount", c"(J)I", font_count as *const _),
        NativeMethod::new(c"fontStateLayout", c"(J[B[ID[B)[B", layout as *const _),
        NativeMethod::new(c"fontStateFree", c"(J)V", free_state as *const _),
    ]
}

/// The font state of a Kotlin `FontState`, with the fonts of the system that it holds.
#[derive(Clone)]
pub struct FontState {
    pub state: Arc<font_state::FontState>,
    pub fonts: Arc<AndroidFonts>,
}

impl FontState {
    fn new(languages: String) -> Self {
        let state = Arc::new(font_state::FontState::new());
        let fonts = Arc::new(AndroidFonts {
            state: Arc::downgrade(&state),
            shaping_languages: Languages::from_tags(&languages),
            languages,
            added: Mutex::default(),
        });
        let fallback: Arc<dyn FontFallback> = Arc::clone(&fonts) as _;
        state.set_fallback(Some(fallback));
        state.set_break_iterator(Some(Arc::new(SystemBreaks)));
        Self { state, fonts }
    }

    /// Lays out a paragraph and returns the line groups of its display list, one after another.
    fn layout(
        &self,
        text: &str,
        runs: &[StyleRun],
        width: f64,
        language: Option<&str>,
    ) -> Result<Vec<u8>, Failure> {
        let paragraph = ParagraphText {
            text,
            runs,
            ..ParagraphText::default()
        };
        let style = ParagraphStyle {
            width,
            language,
            tab_stops: &[],
            default_tab_interval: TAB_INTERVAL,
            ..ParagraphStyle::default()
        };
        let display_list = self
            .state
            .layout_paragraph(&paragraph, &style, &*self.fonts)
            .map_err(|error| Failure::IllegalArgument(error.to_string()))?;
        Ok((0..display_list.line_group_count())
            .filter_map(|index| display_list.line_group(index))
            .flatten()
            .copied()
            .collect())
    }
}

/// What a font was picked for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontStyle {
    /// The number of the typeface in the Kotlin object `Typefaces`.
    pub typeface: u32,
    /// The weight from 1 to 1000, where 400 is regular and 700 is bold.
    pub weight: u16,
    pub italic: bool,
    /// Whether all digits have one width.
    pub has_monospaced_digits: bool,
    /// The size in pixels, as the bits of an `f32`.
    pub size: u32,
}

/// A font of the system or the math font in one size.
#[derive(Clone, PartialEq, Eq, Hash)]
struct AddedFont {
    style: FontStyle,
    /// The font as the Kotlin class `AndroidFont` writes it, or nothing for the math font.
    description: Arc<[u8]>,
}

impl AddedFont {
    fn is_in_memory(&self) -> bool {
        Description::read(&self.description).is_some_and(|font| font.file.as_os_str().is_empty())
    }
}

/// The fonts of the system in a font state, which adds those that a text needs.
pub struct AndroidFonts {
    /// The state, which holds this value as its fallback and would never be freed otherwise.
    state: Weak<font_state::FontState>,
    /// The languages of the device, as BCP 47 tags with commas between them.
    languages: String,
    /// The same languages, for the letter forms that every font takes from them.
    shaping_languages: Languages,
    added: Mutex<AddedFonts>,
}

#[derive(Default)]
struct AddedFonts {
    /// Each font at the index that it has in the state.
    fonts: Vec<AddedFont>,
    indices: HashMap<AddedFont, u16>,
    /// The index of the font that each style has for Latin letters.
    ///
    /// Every new document asks for all of them, and Android takes most of a millisecond to pick them.
    of_styles: Vec<(FontStyle, u16)>,
    /// The fonts at their places on their axes, each with its description.
    ///
    /// All sizes of a font share one, because it keeps what the layout reads from its tables. A
    /// text has few fonts, so a search through all of them takes less code than a map.
    opened: Vec<(Arc<[u8]>, Font)>,
    /// The files by the paths of those of the system and by the numbers of the fonts in memory.
    files: HashMap<(PathBuf, i32), OpenedFile>,
}

/// A font file with the fonts that were read from it.
struct OpenedFile {
    file: Arc<FontFile>,
    /// The font at each index of the file, before it moves along its axes.
    fonts: HashMap<u32, Font>,
}

impl AndroidFonts {
    /// Returns the index of the font that a style has for Latin letters, or `None` when the layout
    /// cannot read it.
    ///
    /// A typeface of an app can lack these letters. The style then has the first font of the typeface,
    /// which Android picks for a space. Otherwise the layout would take the digits and the marks from
    /// the font that has the letters, because that one has them too.
    pub fn font(&self, style: FontStyle) -> Option<u16> {
        let added = || self.added.lock().unwrap_or_else(PoisonError::into_inner);
        let known = added()
            .of_styles
            .iter()
            .find(|known| known.0 == style)
            .copied();
        if let Some((_, font)) = known {
            return Some(font);
        }
        let font = self.pick_for_latin(style)?;
        added().of_styles.push((style, font));
        Some(font)
    }

    fn pick_for_latin(&self, style: FontStyle) -> Option<u16> {
        if style.typeface >= FIRST_OF_APP {
            let fonts = [" ", "a"].map(|text| self.pick(&style, None, text, false));
            let is_of_app = |index: &u16| self.get(*index).is_some_and(|font| font.is_in_memory());
            if let Some(font) = fonts.into_iter().flatten().find(is_of_app) {
                return Some(font);
            }
        }
        self.pick(&style, None, "a", false)
    }

    /// Returns the index of the math font in a size in pixels, or `None` when the app does not have
    /// it.
    pub fn math_font(&self, size: f32) -> Option<u16> {
        self.add(AddedFont {
            style: FontStyle {
                typeface: SANS_SERIF,
                weight: 400,
                italic: false,
                has_monospaced_digits: false,
                size: size.to_bits(),
            },
            description: Arc::default(),
        })
    }

    /// Returns the index of the font that Android picks for the start of `text`, or `None` when the
    /// layout cannot read it.
    ///
    /// A font of the system takes the place of one of the app that the layout cannot read. Without
    /// either, the text shows the sign for a missing glyph for as long as the state lives. Every app
    /// may read the fonts of the system, and one glyph is no reason to end the whole layout.
    ///
    /// `is_fallback` tells whether the font of the style lacks the text.
    fn pick(
        &self,
        style: &FontStyle,
        language: Option<&str>,
        text: &str,
        is_fallback: bool,
    ) -> Option<u16> {
        let languages = language.map(|language| format!("{language},{}", self.languages));
        let request = FontRequest {
            typeface: style.typeface,
            weight: style.weight,
            italic: style.italic,
            languages: languages.as_ref().unwrap_or(&self.languages),
            is_fallback,
        };
        let description = callbacks::pick_font(&request, text)?.into();
        let added = self.add(AddedFont {
            style: *style,
            description,
        });
        if added.is_some() || style.typeface == SANS_SERIF {
            return added;
        }
        let style = FontStyle {
            typeface: SANS_SERIF,
            ..*style
        };
        self.pick(&style, language, text, is_fallback)
    }

    /// Returns the index of a font, and adds the font when the state does not have it yet.
    fn add(&self, font: AddedFont) -> Option<u16> {
        let state = self.state.upgrade()?;
        let math = font.description.is_empty().then(math_font);
        let mut added = self.added.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(index) = added.indices.get(&font) {
            return Some(*index);
        }
        let opened = match math {
            Some(math) => math?,
            None => added.open(&font.description, font.style.typeface)?,
        };
        let size = f32::from_bits(font.style.size);
        let digits = FeatureSetting {
            tag: *b"tnum",
            value: 1,
        };
        let instance = FontInstance {
            languages: self.shaping_languages.clone(),
            features: Vec::from_iter(font.style.has_monospaced_digits.then_some(digits)),
            ..FontInstance::with_point_size(opened, size)
        };
        let index = state.add_font(instance)?;
        added.fonts.push(font.clone());
        added.indices.insert(font, index);
        Some(index)
    }

    /// Returns the font at an index.
    fn get(&self, index: u16) -> Option<AddedFont> {
        let added = self.added.lock().unwrap_or_else(PoisonError::into_inner);
        added.fonts.get(usize::from(index)).cloned()
    }

    /// Returns the number of fonts, where each size of a font counts on its own.
    fn count(&self) -> usize {
        let added = self.added.lock().unwrap_or_else(PoisonError::into_inner);
        added.fonts.len()
    }
}

/// Returns the math font, or `None` when the app does not have it.
fn math_font() -> Option<Font> {
    if let Some(font) = MATH_FONT.get() {
        return Some(font.clone());
    }
    let file = FontFile::Kept(callbacks::math_font()?);
    let font = font_file::font(&Arc::new(file), 0)?;
    Some(MATH_FONT.get_or_init(|| font).clone())
}

impl AddedFonts {
    /// Returns a font of a typeface at its place on its axes.
    ///
    /// Each file is mapped only once, because the file of the Chinese, Japanese and Korean fonts
    /// holds a font for each language and takes 20 MB of addresses.
    fn open(&mut self, bytes: &Arc<[u8]>, typeface: u32) -> Option<Font> {
        if let Some((_, font)) = self.opened.iter().find(|(known, _)| known == bytes) {
            return Some(font.clone());
        }
        let description = Description::read(bytes)?;
        let Description { file, source, .. } = description;
        let OpenedFile { file, fonts } = match self.files.entry((file.to_owned(), source)) {
            Entry::Occupied(file) => file.into_mut(),
            Entry::Vacant(place) => {
                let file = if file.as_os_str().is_empty() {
                    FontFile::Kept(callbacks::font_in_memory(typeface, source)?)
                } else {
                    FontFile::Mapped(MappedFile::open(file)?)
                };
                place.insert(OpenedFile {
                    file: Arc::new(file),
                    fonts: HashMap::new(),
                })
            }
        };
        let font = match fonts.entry(description.index) {
            Entry::Occupied(font) => font.into_mut(),
            Entry::Vacant(place) => place.insert(font_file::font(file, description.index)?),
        };
        let font = font.with_variation(&description.axes);
        self.opened.push((Arc::clone(bytes), font.clone()));
        Some(font)
    }
}

impl FontFallback for AndroidFonts {
    fn fallback_font(&self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16> {
        self.pick(&self.get(base)?.style, language, cluster, true)
    }

    /// Returns `None`, because Android has no such list. It picks a font for the whole cluster, and
    /// a variation selector in the cluster counts for that.
    fn cascade_font(&self, _: u16, _: Option<&str>, _: usize) -> Option<u16> {
        None
    }

    /// Decides by the first character alone. Android keeps a comma after a Korean word in the font
    /// of that word, although the font of the text has a comma, and it picks a font anew for an
    /// arrow.
    fn keeps_fallback_font(&self, cluster: &str, _: BaseCoverage) -> bool {
        cluster.starts_with(|first| KEPT_IN_FALLBACK_FONT.contains(&first))
    }
}

impl Host for AndroidFonts {
    fn sized_font(&self, font: u16, point_size: f32) -> Option<u16> {
        let mut font = self.get(font)?;
        font.style.size = point_size.to_bits();
        self.add(font)
    }

    /// Returns `true`, because a `TextView` shapes the text on both sides of such a change apart.
    fn splits_ligature(&self, _: u16, _: &[u16], _: usize) -> bool {
        true
    }
}

/// The lines and the words that Android finds with its dictionaries.
pub struct SystemBreaks;

impl BreakIterator for SystemBreaks {
    fn line_breaks(&self, text: &str, breaks: &mut Vec<usize>) {
        let units = callbacks::line_breaks(text).unwrap_or_default();
        breaks.extend(byte_offsets(text, units));
    }

    fn word_breaks(&self, text: &str, breaks: &mut Vec<usize>) {
        let units = callbacks::word_breaks(text).unwrap_or_default();
        breaks.extend(byte_offsets(text, units));
    }
}

/// Returns the byte offsets of some offsets in UTF-16 code units, which are in increasing order,
/// without those inside a character.
fn byte_offsets(text: &str, units: Vec<i32>) -> Vec<usize> {
    let mut units = units
        .into_iter()
        .filter_map(|unit| usize::try_from(unit).ok());
    let mut next = units.next();
    let mut unit = 0;
    let mut offsets = Vec::new();
    let ends = [(text.len(), '\0')];
    for (offset, character) in text.char_indices().chain(ends) {
        while next.is_some_and(|next| next < unit) {
            next = units.next();
        }
        if next == Some(unit) {
            offsets.push(offset);
        }
        unit += character.len_utf16();
    }
    offsets
}

/// The part of a font that the layout reads, from the bytes that the Kotlin class `AndroidFont`
/// writes.
///
/// The bytes also say whether Android makes the glyphs bolder or slants them. Neither moves a glyph,
/// so only the renderer needs to know.
struct Description<'a> {
    /// The path of a file of the system, which is empty for a font in memory.
    file: &'a Path,
    /// The number of a font in memory.
    source: i32,
    /// The index of the font in the file.
    index: u32,
    axes: Vec<([u8; 4], f32)>,
}

impl<'a> Description<'a> {
    fn read(mut bytes: &'a [u8]) -> Option<Self> {
        let mut number = || {
            let (number, rest) = bytes.split_first_chunk::<4>()?;
            bytes = rest;
            Some(*number)
        };
        let index = u32::from_be_bytes(number()?);
        let _is_made_bolder = number()?;
        let _is_slanted = number()?;
        let source = i32::from_be_bytes(number()?);
        let count = u32::from_be_bytes(number()?);
        let axes = (0..count)
            .map(|_| Some((number()?, f32::from_be_bytes(number()?))))
            .collect::<Option<_>>()?;
        Some(Self {
            file: Path::new(OsStr::from_bytes(bytes)),
            source,
            index,
            axes,
        })
    }
}

/// Copies a string that Kotlin passes as UTF-8.
fn string(environment: &Environment, bytes: Reference) -> Result<String, Failure> {
    String::from_utf8(environment.all_bytes(bytes)?)
        .map_err(|_| Failure::IllegalArgument("The text is not UTF-8.".to_owned()))
}

/// Reads the runs of a text, each as its length in bytes, its font and its style.
fn runs(numbers: &[i32]) -> Option<Vec<StyleRun>> {
    let mut start = 0_u32;
    let runs = numbers.chunks(3).map(|run| {
        let [length, font, style] = *run else {
            return None;
        };
        let end = start.checked_add(u32::try_from(length).ok()?)?;
        let range = start..end;
        start = end;
        Some(StyleRun {
            range,
            font: u16::try_from(font).ok()?,
            style: u16::try_from(style).ok()?,
        })
    });
    runs.collect()
}

unsafe extern "system" fn create(
    environment: *mut RawEnvironment,
    _library: Reference,
    languages: Reference,
) -> i64 {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe {
        call(environment, |environment| {
            Ok(give(FontState::new(string(environment, languages)?)))
        })
    }
}

unsafe extern "system" fn add_font(
    environment: *mut RawEnvironment,
    _library: Reference,
    state: i64,
    typeface: i32,
    weight: i32,
    italic: u8,
    size: f32,
) -> i32 {
    // SAFETY: The virtual machine passes the environment of the thread, and `FontState` a state
    // that nothing frees during the call.
    unsafe {
        call(environment, |_| {
            let style = FontStyle {
                typeface: typeface.cast_unsigned(),
                weight: u16::try_from(weight.clamp(1, 1000)).unwrap_or(400),
                italic: italic != 0,
                has_monospaced_digits: false,
                size: size.to_bits(),
            };
            let index = share::<FontState>(state).fonts.font(style);
            index.map(i32::from).ok_or_else(|| {
                Failure::IllegalState("The core cannot read the font of the system.".to_owned())
            })
        })
    }
}

/// Returns the size of a font as an `f32` that starts with its highest byte. The font follows as the
/// Kotlin class `AndroidFont` writes it, unless it is the math font.
unsafe extern "system" fn font(
    environment: *mut RawEnvironment,
    _library: Reference,
    state: i64,
    index: i32,
) -> Reference {
    // SAFETY: As in `add_font`.
    unsafe {
        call(environment, |environment| {
            let font = u16::try_from(index)
                .ok()
                .and_then(|index| share::<FontState>(state).fonts.get(index))
                .ok_or_else(|| Failure::IllegalArgument(format!("There is no font {index}.")))?;
            let size = font.style.size.to_be_bytes();
            environment.byte_array(&[&size, &*font.description].concat())
        })
    }
}

unsafe extern "system" fn font_count(
    environment: *mut RawEnvironment,
    _library: Reference,
    state: i64,
) -> i32 {
    // SAFETY: As in `add_font`.
    unsafe {
        call(environment, |_| {
            let count = share::<FontState>(state).fonts.count();
            Ok(i32::try_from(count).unwrap_or(i32::MAX))
        })
    }
}

unsafe extern "system" fn layout(
    environment: *mut RawEnvironment,
    _library: Reference,
    state: i64,
    text: Reference,
    numbers: Reference,
    width: f64,
    language: Reference,
) -> Reference {
    // SAFETY: As in `add_font`.
    unsafe {
        call(environment, |environment| {
            let text = string(environment, text)?;
            let language = if language.is_null() {
                None
            } else {
                Some(string(environment, language)?)
            };
            let runs = runs(&environment.integers(numbers)?).ok_or_else(|| {
                Failure::IllegalArgument("A run has a number that is out of range.".to_owned())
            })?;
            let state = share::<FontState>(state);
            environment.byte_array(&state.layout(&text, &runs, width, language.as_deref())?)
        })
    }
}

unsafe extern "system" fn free_state(
    environment: *mut RawEnvironment,
    _library: Reference,
    state: i64,
) {
    // SAFETY: As in `add_font`. Nothing uses the address again.
    unsafe {
        call(environment, |_| {
            free::<FontState>(state);
            Ok(())
        });
    }
}
