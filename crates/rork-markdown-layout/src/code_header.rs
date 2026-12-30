//! The row above the code of a code block, which names the language and has a button that copies the
//! code.
//!
//! A platform draws the row. The names and the measures come from here, so that it looks the same on
//! each of them.
//!
//! # Example
//!
//! ```
//! use rork_markdown_layout::code_header::{CodeHeader, NameFont, language_name};
//! use rork_markdown_layout::style::Padding;
//!
//! let font = NameFont { size: 13.0, line_height: 15.5, ascent: 12.4 };
//! let header = CodeHeader::new(&font, 1.0);
//! assert_eq!(header.height, 36.0);
//!
//! let padding = Padding { left: 16.0, right: 16.0, ..Padding::default() };
//! let place = header.place(300.0, &padding, false, 44.0);
//! assert_eq!(place.touch_area.right, 300.0);
//! assert_eq!(language_name("js"), Some("JavaScript"));
//! ```

use std::borrow::Cow;

use crate::analysis::grapheme_cluster_ends;
use crate::geometry::Extent;
use crate::style::Padding;

/// The names of the languages, each with the words that code blocks give for it.
const LANGUAGES: &str = "\
AppleScript: applescript\n\
Assembly: asm assembly\n\
Astro: astro\n\
Bash: bash\n\
Batch: bat batch cmd\n\
C: c\n\
C#: c# cs csharp\n\
C++: c++ cc cpp cxx hpp\n\
Clojure: clj clojure\n\
CMake: cmake\n\
CoffeeScript: coffee coffeescript\n\
Console: console\n\
CSS: css\n\
CSV: csv\n\
Dart: dart\n\
Diff: diff patch\n\
Dockerfile: docker dockerfile\n\
Elixir: elixir ex exs\n\
Elm: elm\n\
Erlang: erl erlang\n\
F#: f# fs fsharp\n\
Fortran: f90 fortran\n\
GLSL: glsl\n\
Go: go golang\n\
Gradle: gradle\n\
GraphQL: gql graphql\n\
Groovy: groovy\n\
Haskell: haskell hs\n\
HCL: hcl\n\
HLSL: hlsl\n\
HTML: htm html\n\
HTTP: http\n\
INI: ini\n\
Java: java\n\
JavaScript: cjs javascript js mjs\n\
JSON: json\n\
JSON5: json5\n\
JSONC: jsonc\n\
JSX: jsx\n\
Julia: jl julia\n\
Kotlin: kotlin kt kts\n\
LaTeX: latex\n\
Less: less\n\
Lisp: lisp\n\
Lua: lua\n\
Makefile: make makefile\n\
Markdown: markdown md\n\
MATLAB: matlab\n\
MDX: mdx\n\
Mermaid: mermaid\n\
Metal: metal\n\
nginx: nginx\n\
Nix: nix\n\
Objective-C: objc objective-c objectivec\n\
Objective-C++: mm objc++ objcpp objective-c++\n\
OCaml: ml ocaml\n\
Pascal: pascal\n\
Perl: perl pl\n\
PHP: php\n\
PowerShell: powershell ps1 pwsh\n\
Prisma: prisma\n\
Protocol Buffers: proto protobuf\n\
Python: py python python3\n\
R: r\n\
Ruby: rb ruby\n\
Rust: rs rust\n\
Sass: sass\n\
Scala: scala\n\
SCSS: scss\n\
Shell: sh shell\n\
Solidity: sol solidity\n\
SQL: sql\n\
Svelte: svelte\n\
SVG: svg\n\
Swift: swift\n\
Terraform: terraform tf\n\
TeX: tex\n\
Text: plain plaintext text txt\n\
TOML: toml\n\
TSX: tsx\n\
TypeScript: cts mts ts typescript\n\
Visual Basic: vb\n\
Vue: vue\n\
WebAssembly: wasm wat\n\
WGSL: wgsl\n\
XML: xml\n\
YAML: yaml yml\n\
Zig: zig\n\
Zsh: zsh\n";

/// Returns the name that people know a language by, or `None` for a word that is not in the list.
///
/// `word` is the first word after the fence of a code block, such as `js` for "JavaScript". The case
/// of its letters does not matter. A platform shows a word without a name as it is.
#[must_use]
pub fn language_name(word: &str) -> Option<&'static str> {
    LANGUAGES.lines().find_map(|language| {
        let (name, words) = language.split_once(": ")?;
        let mut words = words.split(' ');
        words
            .any(|known| known.eq_ignore_ascii_case(word))
            .then_some(name)
    })
}

/// Returns a name that fits a width, which ends with "…" where the rest of it has no room.
///
/// `measure` returns the width of a text in the font of the name. The cut lies between two
/// characters as a reader counts them. The name is empty when not even "…" has room.
///
/// A row shows no more than the first 500 characters, so that a very long word costs little time.
pub fn fitted_name(name: &str, width: f64, mut measure: impl FnMut(&str) -> f64) -> Cow<'_, str> {
    const MOST_CHARACTERS: usize = 500;
    let mut ends = vec![0];
    ends.extend(grapheme_cluster_ends(name).take(MOST_CHARACTERS));
    if ends.last() == Some(&name.len()) && measure(name) <= width {
        return Cow::Borrowed(name);
    }
    let cut = |end: usize| format!("{}\u{2026}", &name[..end]);
    let fitting = ends.partition_point(|&end| measure(&cut(end)) <= width);
    let end = fitting.checked_sub(1).map(|last| ends[last]);
    Cow::Owned(end.map_or_default(cut))
}

/// The font of the name in the row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NameFont {
    /// The size of the font.
    pub size: f64,
    /// The height of a line in the font.
    pub line_height: f64,
    /// The distance from the top of a line to its baseline.
    pub ascent: f64,
}

/// The measures of the row above the code.
///
/// The row lies inside the top edge of the block, and the space above the code starts below it. The
/// name and the symbol of the button lie in the middle of its height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CodeHeader {
    /// The height of the row.
    pub height: f64,
    /// The distance from the top of the row to the baseline of the name.
    pub baseline: f64,
    /// The size of the font whose symbol for a copy fits beside the name.
    pub symbol_size: f64,
}

impl CodeHeader {
    /// The space above and below the name together, in points.
    const SPACE: f64 = 20.0;

    /// Measures the row for the font of the name.
    ///
    /// The lengths of the font and of the row are in the same unit, and `point_length` is the length
    /// of a point in it. The height is a whole number of these units.
    #[must_use]
    pub fn new(font: &NameFont, point_length: f64) -> Self {
        let height = font.line_height.ceil() + (Self::SPACE * point_length).round();
        Self {
            height,
            baseline: (height - font.line_height) / 2.0 + font.ascent,
            symbol_size: (font.size * 11.0 / 13.0).round(),
        }
    }

    /// Returns where the name and the button lie in a row.
    ///
    /// The symbol of the button ends where the lines of the code do. A touch beside it means the
    /// button too, up to the edge of the block and at least over `shortest_side`, or over the whole
    /// width of a narrower block. Below the row, a touch selects code.
    ///
    /// `width` is the width of the block and `padding` the space around its code. In a layout from
    /// right to left, the name lies at the right edge and the button at the left one.
    #[must_use]
    pub fn place(
        &self,
        width: f64,
        padding: &Padding,
        is_right_to_left: bool,
        shortest_side: f64,
    ) -> CodeHeaderPlace {
        let (leading, trailing) = if is_right_to_left {
            (padding.right, padding.left)
        } else {
            (padding.left, padding.right)
        };
        let touch_width = shortest_side.max(trailing + 2.0 * self.symbol_size);
        let touch_start = (width - touch_width).max(0.0);
        let extent = |start: f64, end: f64| {
            let end = end.max(start);
            let (left, right) = if is_right_to_left {
                (width - end, width - start)
            } else {
                (start, end)
            };
            Extent { left, right }
        };
        CodeHeaderPlace {
            name: extent(leading, touch_start),
            button: extent(touch_start, width - trailing),
            touch_area: extent(touch_start, width),
        }
    }
}

/// Where the parts of a row lie, each over the whole height of the row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CodeHeaderPlace {
    /// The room for the name.
    pub name: Extent,
    /// The room for the symbol of the button, which ends where the lines of the code do.
    pub button: Extent,
    /// The part of the row where a touch means the button.
    pub touch_area: Extent,
}
