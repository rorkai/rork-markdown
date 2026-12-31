//! The functions of the Kotlin object `CoreCallbacks`, which the core calls while it lays out text.

use std::panic;
use std::sync::OnceLock;

use rork_markdown_layout::block_text::ImageRequest;
use rork_markdown_layout::document::CodeViewKind;
use rork_markdown_layout::images::ImageSize;

use crate::Failure;
use crate::drawing::whole;
use crate::jni::{Environment, KeptBuffer, StaticMethod, VirtualMachine};

/// The functions, which [`Callbacks::register`] finds while the library loads.
static CALLBACKS: OnceLock<Callbacks> = OnceLock::new();

/// The style and the languages that Android picks a font for.
pub struct FontRequest<'a> {
    /// The number of the typeface in the Kotlin object `Typefaces`.
    pub typeface: u32,
    pub weight: u16,
    pub italic: bool,
    /// BCP 47 tags in the order of preference, with commas between them.
    pub languages: &'a str,
    /// Whether the font of the style itself lacks the text, so that it needs another one.
    pub is_fallback: bool,
}

/// The Kotlin functions and the virtual machine that runs them.
pub struct Callbacks {
    machine: *mut VirtualMachine,
    pick_font: StaticMethod,
    font_in_memory: StaticMethod,
    font_bytes: StaticMethod,
    math_font: StaticMethod,
    line_breaks: StaticMethod,
    word_breaks: StaticMethod,
    image_size: StaticMethod,
    code_view: StaticMethod,
}

// SAFETY: JNI allows the virtual machine on every thread, and it lives as long as the process.
unsafe impl Send for Callbacks {}
// SAFETY: As above.
unsafe impl Sync for Callbacks {}

impl Callbacks {
    /// Finds the functions, or returns `None` after the virtual machine threw, because Kotlin
    /// declares one of them differently.
    ///
    /// # Safety
    ///
    /// `machine` is the virtual machine that `environment` belongs to.
    pub unsafe fn register(machine: *mut VirtualMachine, environment: &Environment) -> Option<()> {
        let class = c"com/rork/markdown/core/CoreCallbacks";
        let callbacks = Self {
            machine,
            pick_font: environment.static_method(class, c"pickFont", c"(IIZZ[B[B)[B")?,
            font_in_memory: environment.static_method(
                class,
                c"fontInMemory",
                c"(II)Landroid/graphics/fonts/Font;",
            )?,
            font_bytes: environment.static_method(
                class,
                c"fontBytes",
                c"(Landroid/graphics/fonts/Font;)Ljava/nio/ByteBuffer;",
            )?,
            math_font: environment.static_method(class, c"mathFont", c"()Ljava/nio/ByteBuffer;")?,
            line_breaks: environment.static_method(class, c"lineBreaks", c"([B)[I")?,
            word_breaks: environment.static_method(class, c"wordBreaks", c"([B)[I")?,
            image_size: environment.static_method(class, c"imageSize", c"([BII)[I")?,
            code_view: environment.static_method(class, c"codeView", c"([B)[I")?,
        };
        CALLBACKS.get_or_init(|| callbacks);
        Some(())
    }
}

/// Returns the font that Android picks for the start of `text`, in the form that the Kotlin class
/// `AndroidFont` writes, or `None` on a thread that the virtual machine does not know.
pub fn pick_font(request: &FontRequest<'_>, text: &str) -> Option<Vec<u8>> {
    call(|callbacks, environment| {
        let arguments = [
            request.typeface.cast_signed().into(),
            i32::from(request.weight).into(),
            request.italic.into(),
            request.is_fallback.into(),
            environment.byte_array(request.languages.as_bytes())?.into(),
            environment.byte_array(text.as_bytes())?.into(),
        ];
        // SAFETY: The signature names the same types in the same order.
        let font = unsafe { environment.call(&callbacks.pick_font, &arguments) }?;
        environment.all_bytes(font)
    })
}

/// Returns the bytes of a font by the number of its typeface and by its own, or `None` on a thread
/// that the virtual machine does not know.
///
/// The Kotlin class `FontState` keeps the typeface with its fonts, and every call and every job that
/// can ask for a font keeps that object.
pub fn font_in_memory(typeface: u32, number: i32) -> Option<KeptBuffer> {
    call(|callbacks, environment| {
        let arguments = [typeface.cast_signed().into(), number.into()];
        // SAFETY: The first function takes two integers, and the second one the font that the first
        // one returned. The font has the bytes. The documentation of `MarkdownStyle` asks an app not
        // to write into those of a font that it made, and Android draws with the same bytes.
        unsafe {
            let font = environment.call(&callbacks.font_in_memory, &arguments)?;
            let buffer = environment.call(&callbacks.font_bytes, &[font.into()])?;
            Ok(environment.keep_buffer(callbacks.machine, font, buffer))
        }
    })
    .flatten()
}

/// Returns the file of the math font, or `None` when the app does not have it or on a thread that
/// the virtual machine does not know.
pub fn math_font() -> Option<KeptBuffer> {
    call(|callbacks, environment| {
        // SAFETY: The function takes nothing, and nothing writes into the file of the library.
        unsafe {
            let buffer = environment.call(&callbacks.math_font, &[])?;
            Ok(environment.keep_buffer(callbacks.machine, buffer, buffer))
        }
    })
    .flatten()
}

/// Returns the offsets in UTF-16 code units where a line can start in `text`, or `None` on a thread
/// that the virtual machine does not know.
pub fn line_breaks(text: &str) -> Option<Vec<i32>> {
    breaks(text, |callbacks| &callbacks.line_breaks)
}

/// Returns the offsets in UTF-16 code units where a word or the text between two words ends in
/// `text`, or `None` on a thread that the virtual machine does not know.
pub fn word_breaks(text: &str) -> Option<Vec<i32>> {
    breaks(text, |callbacks| &callbacks.word_breaks)
}

/// Calls a function that takes a text as UTF-8 and returns some offsets in it.
fn breaks(text: &str, method: impl FnOnce(&Callbacks) -> &StaticMethod) -> Option<Vec<i32>> {
    call(|callbacks, environment| {
        let arguments = [environment.byte_array(text.as_bytes())?.into()];
        // SAFETY: Each of these functions takes one byte array.
        let breaks = unsafe { environment.call(method(callbacks), &arguments) }?;
        environment.integers(breaks)
    })
}

/// Returns what the app knows about the size of an image in pixels.
///
/// `image` is what the Kotlin class `ImageReader` reads. The size is also unknown on a thread that the
/// virtual machine does not know.
pub fn image_size(image: &[u8], request: &ImageRequest) -> ImageSize {
    let size = call(|callbacks, environment| {
        let arguments = [
            environment.byte_array(image)?.into(),
            whole(request.maximum_width.floor()).into(),
            whole(request.line_height).into(),
        ];
        // SAFETY: The signature names the same types in the same order.
        let size = unsafe { environment.call(&callbacks.image_size, &arguments) }?;
        environment.integers(size)
    });
    match size.as_deref() {
        Some(&[width, height]) => ImageSize::Known(width.into(), height.into()),
        _ => ImageSize::Unknown,
    }
}

/// Returns when a view of the app shows code in a language, or `None` when the app does not draw it.
///
/// It does not on a thread that the virtual machine does not know. The language is empty for a block
/// that names none.
pub fn code_view(language: Option<&str>) -> Option<CodeViewKind> {
    let answer = call(|callbacks, environment| {
        let language = language.unwrap_or_default().as_bytes();
        let arguments = [environment.byte_array(language)?.into()];
        // SAFETY: The signature names the same type.
        let answer = unsafe { environment.call(&callbacks.code_view, &arguments) }?;
        environment.integers(answer)
    });
    let is_live = *answer?.first()? != 0;
    Some(if is_live {
        CodeViewKind::Live
    } else {
        CodeViewKind::WhenClosed
    })
}

/// Calls Kotlin on the thread of the layout.
///
/// The layout has no way to fail in the middle, so an exception of Kotlin unwinds it up to the call
/// from Kotlin that started it. The exception then goes on there.
fn call<T>(body: impl FnOnce(&Callbacks, &Environment) -> Result<T, Failure>) -> Option<T> {
    let callbacks = CALLBACKS.get()?;
    // SAFETY: The virtual machine lives as long as the process, and the environment is used only
    // here.
    let environment = unsafe { Environment::of(callbacks.machine) }?;
    match environment.frame(|| body(callbacks, &environment)) {
        Ok(value) => Some(value),
        Err(failure) => panic::resume_unwind(Box::new(failure)),
    }
}
