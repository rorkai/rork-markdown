//! The accessibility tree and the spoken form of one formula, which a host reads through
//! `rmd_formula_accessibility_create`.

use std::mem::{self, MaybeUninit};
use std::ptr;

use rork_markdown_math::{Formula, MathExpression, Mode, Spoken};

use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus, clear, guarded, input,
    panic_if_selected,
};

/// The kind of a node of a formula's accessibility tree, one of the `RMD_MATH_EXPRESSION_`
/// constants, each named after the subclass of `AXMathExpression` that the node stands for.
pub type RmdMathExpressionKind = u32;

/// A number, for `AXMathExpressionNumber`, whose text is the number.
pub const RMD_MATH_EXPRESSION_NUMBER: RmdMathExpressionKind = 0_u32;

/// An identifier such as a letter, for `AXMathExpressionIdentifier`, whose text is the
/// identifier.
pub const RMD_MATH_EXPRESSION_IDENTIFIER: RmdMathExpressionKind = 1_u32;

/// An operator, a delimiter or an accent, for `AXMathExpressionOperator`, whose text is the
/// operator.
pub const RMD_MATH_EXPRESSION_OPERATOR: RmdMathExpressionKind = 2_u32;

/// Text, from `\text` or from source that the core could not read, for `AXMathExpressionText`.
pub const RMD_MATH_EXPRESSION_TEXT: RmdMathExpressionKind = 3_u32;

/// A row, for `AXMathExpressionRow`, whose children are its expressions.
pub const RMD_MATH_EXPRESSION_ROW: RmdMathExpressionKind = 4_u32;

/// Expressions between two delimiters, for `AXMathExpressionFenced`.
///
/// Its first child is an operator that holds the opening delimiter and its last child an
/// operator that holds the closing one, and the children between them are its expressions. A
/// null delimiter is an operator with empty text.
pub const RMD_MATH_EXPRESSION_FENCED: RmdMathExpressionKind = 5_u32;

/// A fraction, for `AXMathExpressionFraction`, whose two children are its numerator and its
/// denominator.
pub const RMD_MATH_EXPRESSION_FRACTION: RmdMathExpressionKind = 6_u32;

/// A root, for `AXMathExpressionRoot`, whose two children are a row of the expressions under the
/// radical sign and the index, which is the number `2` for a square root.
pub const RMD_MATH_EXPRESSION_ROOT: RmdMathExpressionKind = 7_u32;

/// A base with scripts to its right, for `AXMathExpressionSubSuperscript`, whose three children
/// are rows of the base, the subscript and the superscript. A missing script is a row that holds
/// one empty row.
pub const RMD_MATH_EXPRESSION_SUB_SUPERSCRIPT: RmdMathExpressionKind = 8_u32;

/// A base with limits or an accent above and below it, for `AXMathExpressionUnderOver`, whose
/// three children are the base, what sits below it and what sits above it. A missing part is an
/// empty row.
pub const RMD_MATH_EXPRESSION_UNDER_OVER: RmdMathExpressionKind = 9_u32;

/// A table, for `AXMathExpressionTable`, whose children are its rows.
pub const RMD_MATH_EXPRESSION_TABLE: RmdMathExpressionKind = 10_u32;

/// A row of a table, for `AXMathExpressionTableRow`, whose children are its cells.
pub const RMD_MATH_EXPRESSION_TABLE_ROW: RmdMathExpressionKind = 11_u32;

/// A cell of a table, for `AXMathExpressionTableCell`, whose children are its expressions.
pub const RMD_MATH_EXPRESSION_TABLE_CELL: RmdMathExpressionKind = 12_u32;

/// One node of a formula's accessibility tree.
///
/// The nodes of a tree come in preorder, so each node is followed by its children, each with its
/// own children before the next. The first node is the root, a row of the formula's expressions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdMathExpressionNode {
    /// What the node is, one of the `RMD_MATH_EXPRESSION_` constants.
    pub kind: RmdMathExpressionKind,
    /// The number of the node's children.
    pub child_count: u32,
    /// The byte offset of the node's text in the formula's UTF-8 text, for a number, an
    /// identifier, an operator and text, and 0 for every other kind.
    pub text_start: u32,
    /// The length of the node's text in bytes, which is 0 for a kind without text.
    pub text_length: u32,
}

/// The kind of a token of a formula's spoken form, one of the `RMD_SPOKEN_` constants, each named
/// after the MathSpeak word or the piece of the formula that it stands for.
pub type RmdSpokenTokenKind = u32;

/// A character that the platform names, such as `+`, `x` or `α`, which is the token's text.
pub const RMD_SPOKEN_SYMBOL: RmdSpokenTokenKind = 0_u32;

/// A number, read as one number, which is the token's text.
pub const RMD_SPOKEN_NUMBER: RmdSpokenTokenKind = 1_u32;

/// An operator name in upright letters, such as `sin` or `lim`, read as a word, which is the
/// token's text.
pub const RMD_SPOKEN_NAME: RmdSpokenTokenKind = 2_u32;

/// Text from `\text`, or source that the core could not read, read as written, which is the
/// token's text.
pub const RMD_SPOKEN_TEXT: RmdSpokenTokenKind = 3_u32;

/// The negation that `\not` puts on the next symbol, which MathSpeak reads as "not".
pub const RMD_SPOKEN_NOT: RmdSpokenTokenKind = 4_u32;

/// The start of a fraction, MathSpeak's `StartFraction`.
pub const RMD_SPOKEN_START_FRACTION: RmdSpokenTokenKind = 5_u32;

/// The bar of a fraction between its numerator and its denominator, MathSpeak's "Over".
pub const RMD_SPOKEN_OVER: RmdSpokenTokenKind = 6_u32;

/// The end of a fraction, MathSpeak's `EndFraction`.
pub const RMD_SPOKEN_END_FRACTION: RmdSpokenTokenKind = 7_u32;

/// The start of a binomial coefficient, MathSpeak's `StartBinomialOrMatrix`.
pub const RMD_SPOKEN_START_BINOMIAL: RmdSpokenTokenKind = 8_u32;

/// The point between the two parts of a binomial coefficient, MathSpeak's "Choose".
pub const RMD_SPOKEN_CHOOSE: RmdSpokenTokenKind = 9_u32;

/// The end of a binomial coefficient, MathSpeak's `EndBinomialOrMatrix`.
pub const RMD_SPOKEN_END_BINOMIAL: RmdSpokenTokenKind = 10_u32;

/// The index of a root, which comes before the root, MathSpeak's `RootIndex`.
pub const RMD_SPOKEN_ROOT_INDEX: RmdSpokenTokenKind = 11_u32;

/// The start of a root, MathSpeak's `StartRoot`.
pub const RMD_SPOKEN_START_ROOT: RmdSpokenTokenKind = 12_u32;

/// The end of a root, MathSpeak's `EndRoot`.
pub const RMD_SPOKEN_END_ROOT: RmdSpokenTokenKind = 13_u32;

/// The start of a superscript, MathSpeak's "Superscript".
pub const RMD_SPOKEN_SUPERSCRIPT: RmdSpokenTokenKind = 14_u32;

/// The start of a subscript, MathSpeak's "Subscript".
pub const RMD_SPOKEN_SUBSCRIPT: RmdSpokenTokenKind = 15_u32;

/// The return from a script to the level of its base, MathSpeak's "Baseline".
pub const RMD_SPOKEN_BASELINE: RmdSpokenTokenKind = 16_u32;

/// The start of what sits below a base, MathSpeak's "Underscript".
pub const RMD_SPOKEN_UNDERSCRIPT: RmdSpokenTokenKind = 17_u32;

/// The start of what sits above a base, MathSpeak's "Overscript".
pub const RMD_SPOKEN_OVERSCRIPT: RmdSpokenTokenKind = 18_u32;

/// The end of what sits above or below a base, MathSpeak's "Endscripts".
pub const RMD_SPOKEN_ENDSCRIPTS: RmdSpokenTokenKind = 19_u32;

/// The start of a base that carries an accent above it, MathSpeak's `ModifyingAbove`.
pub const RMD_SPOKEN_MODIFYING_ABOVE: RmdSpokenTokenKind = 20_u32;

/// The start of a base that carries an accent below it, MathSpeak's `ModifyingBelow`.
pub const RMD_SPOKEN_MODIFYING_BELOW: RmdSpokenTokenKind = 21_u32;

/// The point between a base and its accent, MathSpeak's "With".
pub const RMD_SPOKEN_WITH: RmdSpokenTokenKind = 22_u32;

/// The start of a matrix, MathSpeak's `Start 2 By 3 Matrix`, whose size the token's `rows` and
/// `columns` give.
pub const RMD_SPOKEN_START_MATRIX: RmdSpokenTokenKind = 23_u32;

/// The end of a matrix, MathSpeak's `EndMatrix`.
pub const RMD_SPOKEN_END_MATRIX: RmdSpokenTokenKind = 24_u32;

/// The start of a set of aligned lines, such as `aligned` or `cases`, MathSpeak's `StartLayout`.
pub const RMD_SPOKEN_START_LAYOUT: RmdSpokenTokenKind = 25_u32;

/// The end of a set of aligned lines, MathSpeak's `EndLayout`.
pub const RMD_SPOKEN_END_LAYOUT: RmdSpokenTokenKind = 26_u32;

/// The start of a row of a matrix or a line of a layout, MathSpeak's `1st Row`, whose number the
/// token's `rows` gives, counted from 1.
pub const RMD_SPOKEN_ROW: RmdSpokenTokenKind = 27_u32;

/// The start of a cell of a matrix or of cases, MathSpeak's `1st Column`, whose number the
/// token's `columns` gives, counted from 1.
pub const RMD_SPOKEN_COLUMN: RmdSpokenTokenKind = 28_u32;

/// One token of a formula's spoken form, which a platform turns into words in the reader's
/// language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdSpokenToken {
    /// What the token is, one of the `RMD_SPOKEN_` constants.
    pub kind: RmdSpokenTokenKind,
    /// The byte offset of the token's text in the formula's UTF-8 text, for a symbol, a number, a
    /// name and text, and 0 for every other kind.
    pub text_start: u32,
    /// The length of the token's text in bytes, which is 0 for a kind without text.
    pub text_length: u32,
    /// The number of rows of a matrix that starts, or the number of the row that starts, counted
    /// from 1, and 0 for every other kind.
    pub rows: u32,
    /// The number of columns of a matrix that starts, or the number of the cell that starts,
    /// counted from 1, and 0 for every other kind.
    pub columns: u32,
}

/// The accessibility tree and the spoken form of one formula, which
/// `rmd_formula_accessibility_create` reads from the formula's TeX and
/// `rmd_formula_accessibility_free` frees.
#[derive(Debug)]
pub struct RmdFormulaAccessibility {
    nodes: Box<[RmdMathExpressionNode]>,
    tokens: Box<[RmdSpokenToken]>,
    text: Box<str>,
}

impl RmdFormulaAccessibility {
    /// Reads the accessibility of a formula from its TeX.
    ///
    /// A formula past one of the limits that the math crate checks while it parses lays out as its
    /// source, so its tree is a row of one text node and its spoken form one text token, each with
    /// the whole source.
    fn new(source: &str, display: bool, closed: bool) -> Self {
        let mode = if display { Mode::Display } else { Mode::Inline };
        let formula = if closed {
            Formula::parse(source, mode)
        } else {
            Formula::parse_open(source, mode)
        };
        let mut writer = Writer::default();
        if let Ok(formula) = formula {
            writer.expression(&formula.expression());
            for token in formula.spoken_form() {
                writer.token(&token);
            }
        } else {
            let text = MathExpression::Text(source.to_owned());
            writer.expression(&MathExpression::Row(vec![text]));
            writer.token(&Spoken::Text(source.to_owned()));
        }
        Self {
            nodes: writer.nodes.into_boxed_slice(),
            tokens: writer.tokens.into_boxed_slice(),
            text: writer.text.into_boxed_str(),
        }
    }
}

/// Flattens a formula's tree and spoken form into the arrays and the text that the exports lend.
#[derive(Default)]
struct Writer {
    nodes: Vec<RmdMathExpressionNode>,
    tokens: Vec<RmdSpokenToken>,
    text: String,
}

impl Writer {
    /// Adds `text` to the formula's text and returns its byte offset and length.
    fn text(&mut self, text: &str) -> (u32, u32) {
        let start = self.text.len();
        self.text.push_str(text);
        (offset(start), offset(text.len()))
    }

    /// Adds a node without children that holds `text`.
    fn leaf(&mut self, kind: RmdMathExpressionKind, text: &str) {
        let (text_start, text_length) = self.text(text);
        self.nodes.push(RmdMathExpressionNode {
            kind,
            child_count: 0,
            text_start,
            text_length,
        });
    }

    /// Adds a node and the children that `children` adds, and counts them.
    fn parent(&mut self, kind: RmdMathExpressionKind, children: impl FnOnce(&mut Self) -> usize) {
        let index = self.nodes.len();
        self.nodes.push(RmdMathExpressionNode {
            kind,
            ..RmdMathExpressionNode::default()
        });
        let count = children(self);
        self.nodes[index].child_count = offset(count);
    }

    /// Adds the expressions of a list in order and returns how many it added.
    fn list(&mut self, expressions: &[MathExpression]) -> usize {
        for expression in expressions {
            self.expression(expression);
        }
        expressions.len()
    }

    /// Adds a row of the expressions of a list.
    fn row(&mut self, expressions: &[MathExpression]) {
        self.parent(RMD_MATH_EXPRESSION_ROW, |writer| writer.list(expressions));
    }

    /// Adds an expression and its children.
    fn expression(&mut self, expression: &MathExpression) {
        match expression {
            MathExpression::Number(text) => self.leaf(RMD_MATH_EXPRESSION_NUMBER, text),
            MathExpression::Identifier(text) => self.leaf(RMD_MATH_EXPRESSION_IDENTIFIER, text),
            MathExpression::Operator(text) => self.leaf(RMD_MATH_EXPRESSION_OPERATOR, text),
            MathExpression::Text(text) => self.leaf(RMD_MATH_EXPRESSION_TEXT, text),
            MathExpression::Row(expressions) => self.row(expressions),
            MathExpression::Fenced {
                expressions,
                open,
                close,
            } => self.parent(RMD_MATH_EXPRESSION_FENCED, |writer| {
                writer.leaf(RMD_MATH_EXPRESSION_OPERATOR, open);
                let count = writer.list(expressions);
                writer.leaf(RMD_MATH_EXPRESSION_OPERATOR, close);
                count + 2
            }),
            MathExpression::Fraction {
                numerator,
                denominator,
            } => self.parent(RMD_MATH_EXPRESSION_FRACTION, |writer| {
                writer.expression(numerator);
                writer.expression(denominator);
                2
            }),
            MathExpression::Root { radicand, index } => {
                self.parent(RMD_MATH_EXPRESSION_ROOT, |writer| {
                    writer.row(radicand);
                    writer.expression(index);
                    2
                });
            }
            MathExpression::SubSuperscript {
                base,
                subscript,
                superscript,
            } => self.parent(RMD_MATH_EXPRESSION_SUB_SUPERSCRIPT, |writer| {
                writer.row(base);
                writer.row(subscript);
                writer.row(superscript);
                3
            }),
            MathExpression::UnderOver { base, under, over } => {
                self.parent(RMD_MATH_EXPRESSION_UNDER_OVER, |writer| {
                    writer.expression(base);
                    writer.expression(under);
                    writer.expression(over);
                    3
                });
            }
            MathExpression::Table { rows } => self.parent(RMD_MATH_EXPRESSION_TABLE, |writer| {
                for cells in rows {
                    writer.parent(RMD_MATH_EXPRESSION_TABLE_ROW, |writer| {
                        for cell in cells {
                            writer
                                .parent(RMD_MATH_EXPRESSION_TABLE_CELL, |writer| writer.list(cell));
                        }
                        cells.len()
                    });
                }
                rows.len()
            }),
        }
    }

    /// Returns a token of the spoken form that holds `text`, which it adds to the formula's text.
    fn text_token(&mut self, kind: RmdSpokenTokenKind, text: &str) -> RmdSpokenToken {
        let (text_start, text_length) = self.text(text);
        RmdSpokenToken {
            kind,
            text_start,
            text_length,
            ..RmdSpokenToken::default()
        }
    }

    /// Adds a token of the spoken form.
    fn token(&mut self, token: &Spoken) {
        let bare = |kind| RmdSpokenToken {
            kind,
            ..RmdSpokenToken::default()
        };
        let entry = match token {
            Spoken::Symbol(character) => {
                self.text_token(RMD_SPOKEN_SYMBOL, character.encode_utf8(&mut [0; 4]))
            }
            Spoken::Number(number) => self.text_token(RMD_SPOKEN_NUMBER, number),
            Spoken::Name(name) => self.text_token(RMD_SPOKEN_NAME, name),
            Spoken::Text(text) => self.text_token(RMD_SPOKEN_TEXT, text),
            Spoken::StartMatrix { rows, columns } => RmdSpokenToken {
                rows: offset(*rows),
                columns: offset(*columns),
                ..bare(RMD_SPOKEN_START_MATRIX)
            },
            Spoken::Row(row) => RmdSpokenToken {
                rows: offset(*row),
                ..bare(RMD_SPOKEN_ROW)
            },
            Spoken::Column(column) => RmdSpokenToken {
                columns: offset(*column),
                ..bare(RMD_SPOKEN_COLUMN)
            },
            Spoken::Not => bare(RMD_SPOKEN_NOT),
            Spoken::StartFraction => bare(RMD_SPOKEN_START_FRACTION),
            Spoken::Over => bare(RMD_SPOKEN_OVER),
            Spoken::EndFraction => bare(RMD_SPOKEN_END_FRACTION),
            Spoken::StartBinomial => bare(RMD_SPOKEN_START_BINOMIAL),
            Spoken::Choose => bare(RMD_SPOKEN_CHOOSE),
            Spoken::EndBinomial => bare(RMD_SPOKEN_END_BINOMIAL),
            Spoken::RootIndex => bare(RMD_SPOKEN_ROOT_INDEX),
            Spoken::StartRoot => bare(RMD_SPOKEN_START_ROOT),
            Spoken::EndRoot => bare(RMD_SPOKEN_END_ROOT),
            Spoken::Superscript => bare(RMD_SPOKEN_SUPERSCRIPT),
            Spoken::Subscript => bare(RMD_SPOKEN_SUBSCRIPT),
            Spoken::Baseline => bare(RMD_SPOKEN_BASELINE),
            Spoken::Underscript => bare(RMD_SPOKEN_UNDERSCRIPT),
            Spoken::Overscript => bare(RMD_SPOKEN_OVERSCRIPT),
            Spoken::Endscripts => bare(RMD_SPOKEN_ENDSCRIPTS),
            Spoken::ModifyingAbove => bare(RMD_SPOKEN_MODIFYING_ABOVE),
            Spoken::ModifyingBelow => bare(RMD_SPOKEN_MODIFYING_BELOW),
            Spoken::With => bare(RMD_SPOKEN_WITH),
            Spoken::EndMatrix => bare(RMD_SPOKEN_END_MATRIX),
            Spoken::StartLayout => bare(RMD_SPOKEN_START_LAYOUT),
            Spoken::EndLayout => bare(RMD_SPOKEN_END_LAYOUT),
        };
        self.tokens.push(entry);
    }
}

/// Reads the accessibility tree and the spoken form of one formula from its TeX.
///
/// `source` holds the formula's content as UTF-8, without its delimiters and, for an inline
/// formula, without the U+2066 and U+2069 around it in the paragraph's text. `display` is true for
/// a display formula and `closed` once the formula's closing delimiter has arrived, as in the
/// formula's `RmdFormula`. A formula past one of the limits that the math crate checks while it
/// parses, such as the length of the source or the depth of its groups, lays out as its source, so
/// its tree is a row of one text node and its spoken form one text token, each holding the whole
/// source. A display list can show a formula as its source for other reasons,
/// such as its `shows_source`, and this call still reads such a formula's tree, so the host gives
/// each formula that `rmd_display_list_formulas_shown_as_source` names that row of text itself.
///
/// On `RMD_OK`, `*out_accessibility` holds an object that the caller owns and frees with
/// `rmd_formula_accessibility_free`. The call returns `RMD_INVALID_ARGUMENT` when
/// `out_accessibility` is null, when `source` is null with a nonzero `len` and when the bytes are
/// not UTF-8. It reads `source` only while it runs. A panic leaves `*out_accessibility` null.
///
/// # Safety
///
/// `source` points to `len` readable bytes that stay unchanged during the call and do not overlap
/// `out_accessibility`, unless `len` is 0. `out_accessibility` is null or points to aligned storage
/// for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_formula_accessibility_create(
    source: *const u8,
    len: usize,
    display: bool,
    closed: bool,
    out_accessibility: Option<&mut MaybeUninit<*mut RmdFormulaAccessibility>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_accessibility) = clear(out_accessibility, ptr::null_mut()) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `source` points to `len` readable bytes unless `len`
        // is 0, and `input` checks the null pointer.
        let bytes = unsafe { input(source, len) };
        let Some(source) = bytes.and_then(|bytes| std::str::from_utf8(bytes).ok()) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::FormulaAccessibilityCreate);
        let accessibility = RmdFormulaAccessibility::new(source, display, closed);
        *out_accessibility = Box::into_raw(Box::new(accessibility));
        RMD_OK
    })
}

/// Returns a pointer to the nodes of a formula's accessibility tree and their count.
///
/// The nodes come in preorder, as `RmdMathExpressionNode` describes, and there is always at least
/// the root. The text of a node lies in the bytes that `rmd_formula_accessibility_text` returns.
/// `*out_nodes` points into the object, which still owns the nodes, so the caller never frees that
/// pointer. The nodes stay valid and unchanged until the object is freed. The call borrows
/// `accessibility` only while it runs. A panic leaves both outputs empty.
///
/// # Safety
///
/// `accessibility` is null or an object from `rmd_formula_accessibility_create` that is not being
/// freed. `out_nodes` and `out_count` are null or point to aligned storage for their types, which
/// may be uninitialized. The two outputs do not overlap, and nothing else reads or writes them
/// during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_formula_accessibility_expression(
    accessibility: Option<&RmdFormulaAccessibility>,
    out_nodes: Option<&mut MaybeUninit<*const RmdMathExpressionNode>>,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_nodes = clear(out_nodes, ptr::null());
        let out_count = clear(out_count, 0);
        let (Some(accessibility), Some(out_nodes), Some(out_count)) =
            (accessibility, out_nodes, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::FormulaAccessibilityExpression);
        *out_nodes = accessibility.nodes.as_ptr();
        *out_count = accessibility.nodes.len();
        RMD_OK
    })
}

/// Returns a pointer to the tokens of a formula's spoken form and their count.
///
/// A formula with no content has no tokens. The text of a token lies in the bytes that
/// `rmd_formula_accessibility_text` returns. `*out_tokens` points into the object, which still
/// owns the tokens, so the caller never frees that pointer. The tokens stay valid and unchanged
/// until the object is freed. The call borrows `accessibility` only while it runs. A panic leaves
/// both outputs empty.
///
/// # Safety
///
/// `accessibility` is null or an object from `rmd_formula_accessibility_create` that is not being
/// freed. `out_tokens` and `out_count` are null or point to aligned storage for their types,
/// which may be uninitialized. The two outputs do not overlap, and nothing else reads or writes
/// them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_formula_accessibility_spoken_form(
    accessibility: Option<&RmdFormulaAccessibility>,
    out_tokens: Option<&mut MaybeUninit<*const RmdSpokenToken>>,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_tokens = clear(out_tokens, ptr::null());
        let out_count = clear(out_count, 0);
        let (Some(accessibility), Some(out_tokens), Some(out_count)) =
            (accessibility, out_tokens, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::FormulaAccessibilitySpokenForm);
        *out_tokens = accessibility.tokens.as_ptr();
        *out_count = accessibility.tokens.len();
        RMD_OK
    })
}

/// Returns a pointer to the UTF-8 text that the nodes and tokens of a formula point into, and its
/// length in bytes.
///
/// The range of each node and token starts and ends on a character boundary. `*out_bytes` points
/// into the object, which still owns the bytes, so the caller never frees that pointer. The bytes
/// stay valid and unchanged until the object is freed. The call borrows `accessibility` only
/// while it runs. A panic leaves both outputs empty.
///
/// # Safety
///
/// `accessibility` is null or an object from `rmd_formula_accessibility_create` that is not being
/// freed. `out_bytes` and `out_len` are null or point to aligned storage for their types, which
/// may be uninitialized. The two outputs do not overlap, and nothing else reads or writes them
/// during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_formula_accessibility_text(
    accessibility: Option<&RmdFormulaAccessibility>,
    out_bytes: Option<&mut MaybeUninit<*const u8>>,
    out_len: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_bytes = clear(out_bytes, ptr::null());
        let out_len = clear(out_len, 0);
        let (Some(accessibility), Some(out_bytes), Some(out_len)) =
            (accessibility, out_bytes, out_len)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::FormulaAccessibilityText);
        *out_bytes = accessibility.text.as_ptr();
        *out_len = accessibility.text.len();
        RMD_OK
    })
}

/// Frees a formula's accessibility and sets the caller's pointer to null.
///
/// The call takes ownership of the object that `*accessibility` holds, and the pointer is invalid
/// once the call begins, whatever status it returns.
///
/// If `accessibility` itself is null, the call returns `RMD_INVALID_ARGUMENT`. If it points to a
/// null pointer, the call does nothing and returns `RMD_OK`, so freeing again through the same
/// cleared pointer is safe. If freeing the object panics, the call returns `RMD_PANIC` and the
/// rest of it leaks.
///
/// # Safety
///
/// `accessibility` is null or points to a pointer that is null or holds an object from
/// `rmd_formula_accessibility_create`. No other thread is using that object, nothing else frees
/// it, and no pointer that its other calls returned is read once the call begins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_formula_accessibility_free(
    accessibility: Option<&mut *mut RmdFormulaAccessibility>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = accessibility else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library,
            // that nothing else frees it and that nothing still reads what it lent. The caller's
            // pointer is already null.
            let accessibility = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::FormulaAccessibilityFree);
            drop(accessibility);
        }
        RMD_OK
    })
}

/// Converts a length or a count to the `u32` of the ABI.
///
/// The math crate's limits keep every count and offset of a formula far below `u32::MAX`, so the
/// value never saturates.
fn offset(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}
