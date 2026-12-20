//! Tests of the exports that lend a formula's accessibility tree and spoken form.

use std::collections::BTreeSet;

use rork_markdown_math::{Formula, MathExpression, Mode, Spoken};

use super::*;

/// A formula's accessibility from `rmd_formula_accessibility_create`, freed when it is dropped.
struct Accessibility(*mut RmdFormulaAccessibility);

impl Accessibility {
    fn new(source: &str, display: bool, closed: bool) -> Self {
        let mut accessibility = MaybeUninit::new(ptr::dangling_mut());
        // SAFETY: `source` points to its bytes, and `accessibility` is aligned storage for a
        // pointer.
        let status = unsafe {
            rmd_formula_accessibility_create(
                source.as_ptr(),
                source.len(),
                display,
                closed,
                Some(&mut accessibility),
            )
        };
        assert_eq!(status, RMD_OK);
        // SAFETY: `rmd_formula_accessibility_create` writes its output before anything else.
        Self(unsafe { accessibility.assume_init() })
    }

    fn object(&self) -> Option<&RmdFormulaAccessibility> {
        // SAFETY: The pointer came from `rmd_formula_accessibility_create`, and only `drop` frees
        // it.
        unsafe { self.0.as_ref() }
    }

    fn nodes(&self) -> &[RmdMathExpressionNode] {
        let mut nodes = MaybeUninit::new(ptr::dangling());
        let mut count = MaybeUninit::new(usize::MAX);
        // SAFETY: The object is alive, and both outputs are aligned storage.
        let status = unsafe {
            rmd_formula_accessibility_expression(self.object(), Some(&mut nodes), Some(&mut count))
        };
        assert_eq!(status, RMD_OK);
        // SAFETY: The call wrote both outputs, and the nodes stay with the object, which outlives
        // the slice.
        unsafe { std::slice::from_raw_parts(nodes.assume_init(), count.assume_init()) }
    }

    fn tokens(&self) -> &[RmdSpokenToken] {
        let mut tokens = MaybeUninit::new(ptr::dangling());
        let mut count = MaybeUninit::new(usize::MAX);
        // SAFETY: The object is alive, and both outputs are aligned storage.
        let status = unsafe {
            rmd_formula_accessibility_spoken_form(
                self.object(),
                Some(&mut tokens),
                Some(&mut count),
            )
        };
        assert_eq!(status, RMD_OK);
        // SAFETY: As in `nodes`.
        unsafe { std::slice::from_raw_parts(tokens.assume_init(), count.assume_init()) }
    }

    fn text(&self) -> &str {
        let mut bytes = MaybeUninit::new(ptr::dangling());
        let mut len = MaybeUninit::new(usize::MAX);
        // SAFETY: The object is alive, and both outputs are aligned storage.
        let status = unsafe {
            rmd_formula_accessibility_text(self.object(), Some(&mut bytes), Some(&mut len))
        };
        assert_eq!(status, RMD_OK);
        // SAFETY: As in `nodes`.
        let bytes = unsafe { std::slice::from_raw_parts(bytes.assume_init(), len.assume_init()) };
        std::str::from_utf8(bytes).unwrap()
    }

    /// Reads the nodes back into the math crate's tree.
    fn expression(&self) -> MathExpression {
        let mut reader = Reader {
            nodes: self.nodes(),
            text: self.text(),
            next: 0,
        };
        let expression = reader.expression();
        assert_eq!(
            reader.next,
            reader.nodes.len(),
            "nodes after the root's last child"
        );
        expression
    }

    /// Reads the tokens back into the math crate's spoken form.
    fn spoken_form(&self) -> Vec<Spoken> {
        let text = self.text();
        self.tokens()
            .iter()
            .map(|token| {
                let start = token.text_start as usize;
                let value = text[start..start + token.text_length as usize].to_owned();
                let (rows, columns) = (token.rows as usize, token.columns as usize);
                match token.kind {
                    RMD_SPOKEN_SYMBOL => {
                        let mut characters = value.chars();
                        let character = characters.next().unwrap();
                        assert_eq!(characters.next(), None);
                        Spoken::Symbol(character)
                    }
                    RMD_SPOKEN_NUMBER => Spoken::Number(value),
                    RMD_SPOKEN_NAME => Spoken::Name(value),
                    RMD_SPOKEN_TEXT => Spoken::Text(value),
                    RMD_SPOKEN_START_MATRIX => Spoken::StartMatrix { rows, columns },
                    RMD_SPOKEN_ROW => Spoken::Row(rows),
                    RMD_SPOKEN_COLUMN => Spoken::Column(columns),
                    kind => {
                        assert_eq!((value.as_str(), rows, columns), ("", 0, 0));
                        MARKERS
                            .iter()
                            .find(|(marker, _)| *marker == kind)
                            .map(|(_, spoken)| spoken.clone())
                            .unwrap()
                    }
                }
            })
            .collect()
    }
}

impl Drop for Accessibility {
    fn drop(&mut self) {
        // SAFETY: The pointer came from `rmd_formula_accessibility_create`, and nothing reads what
        // it lent once the test drops it.
        let status = unsafe { rmd_formula_accessibility_free(Some(&mut self.0)) };
        assert_eq!((status, self.0), (RMD_OK, ptr::null_mut()));
    }
}

/// The tokens that hold no text or number, with the kind that each one takes.
const MARKERS: [(RmdSpokenTokenKind, Spoken); 22] = [
    (RMD_SPOKEN_NOT, Spoken::Not),
    (RMD_SPOKEN_START_FRACTION, Spoken::StartFraction),
    (RMD_SPOKEN_OVER, Spoken::Over),
    (RMD_SPOKEN_END_FRACTION, Spoken::EndFraction),
    (RMD_SPOKEN_START_BINOMIAL, Spoken::StartBinomial),
    (RMD_SPOKEN_CHOOSE, Spoken::Choose),
    (RMD_SPOKEN_END_BINOMIAL, Spoken::EndBinomial),
    (RMD_SPOKEN_ROOT_INDEX, Spoken::RootIndex),
    (RMD_SPOKEN_START_ROOT, Spoken::StartRoot),
    (RMD_SPOKEN_END_ROOT, Spoken::EndRoot),
    (RMD_SPOKEN_SUPERSCRIPT, Spoken::Superscript),
    (RMD_SPOKEN_SUBSCRIPT, Spoken::Subscript),
    (RMD_SPOKEN_BASELINE, Spoken::Baseline),
    (RMD_SPOKEN_UNDERSCRIPT, Spoken::Underscript),
    (RMD_SPOKEN_OVERSCRIPT, Spoken::Overscript),
    (RMD_SPOKEN_ENDSCRIPTS, Spoken::Endscripts),
    (RMD_SPOKEN_MODIFYING_ABOVE, Spoken::ModifyingAbove),
    (RMD_SPOKEN_MODIFYING_BELOW, Spoken::ModifyingBelow),
    (RMD_SPOKEN_WITH, Spoken::With),
    (RMD_SPOKEN_END_MATRIX, Spoken::EndMatrix),
    (RMD_SPOKEN_START_LAYOUT, Spoken::StartLayout),
    (RMD_SPOKEN_END_LAYOUT, Spoken::EndLayout),
];

/// Reads preorder nodes back into a tree.
struct Reader<'a> {
    nodes: &'a [RmdMathExpressionNode],
    text: &'a str,
    next: usize,
}

impl Reader<'_> {
    fn take(&mut self) -> RmdMathExpressionNode {
        let node = self.nodes[self.next];
        self.next += 1;
        node
    }

    fn text(&self, node: RmdMathExpressionNode) -> String {
        let start = node.text_start as usize;
        self.text[start..start + node.text_length as usize].to_owned()
    }

    fn children(&mut self, count: u32) -> Vec<MathExpression> {
        (0..count).map(|_| self.expression()).collect()
    }

    fn of_kind(&mut self, kind: RmdMathExpressionKind) -> RmdMathExpressionNode {
        let node = self.take();
        assert_eq!(node.kind, kind);
        node
    }

    fn row(&mut self) -> Vec<MathExpression> {
        let node = self.of_kind(RMD_MATH_EXPRESSION_ROW);
        self.children(node.child_count)
    }

    fn operator(&mut self) -> String {
        let node = self.of_kind(RMD_MATH_EXPRESSION_OPERATOR);
        assert_eq!(node.child_count, 0);
        self.text(node)
    }

    fn boxed(&mut self) -> Box<MathExpression> {
        Box::new(self.expression())
    }

    fn expression(&mut self) -> MathExpression {
        let node = self.take();
        let count = node.child_count;
        if node.kind > RMD_MATH_EXPRESSION_TEXT {
            assert_eq!((node.text_start, node.text_length), (0, 0));
        }
        match node.kind {
            RMD_MATH_EXPRESSION_NUMBER => MathExpression::Number(self.text(node)),
            RMD_MATH_EXPRESSION_IDENTIFIER => MathExpression::Identifier(self.text(node)),
            RMD_MATH_EXPRESSION_OPERATOR => MathExpression::Operator(self.text(node)),
            RMD_MATH_EXPRESSION_TEXT => MathExpression::Text(self.text(node)),
            RMD_MATH_EXPRESSION_ROW => MathExpression::Row(self.children(count)),
            RMD_MATH_EXPRESSION_FENCED => {
                let open = self.operator();
                let expressions = self.children(count - 2);
                let close = self.operator();
                MathExpression::Fenced {
                    expressions,
                    open,
                    close,
                }
            }
            RMD_MATH_EXPRESSION_FRACTION => {
                assert_eq!(count, 2);
                MathExpression::Fraction {
                    numerator: self.boxed(),
                    denominator: self.boxed(),
                }
            }
            RMD_MATH_EXPRESSION_ROOT => {
                assert_eq!(count, 2);
                MathExpression::Root {
                    radicand: self.row(),
                    index: self.boxed(),
                }
            }
            RMD_MATH_EXPRESSION_SUB_SUPERSCRIPT => {
                assert_eq!(count, 3);
                MathExpression::SubSuperscript {
                    base: self.row(),
                    subscript: self.row(),
                    superscript: self.row(),
                }
            }
            RMD_MATH_EXPRESSION_UNDER_OVER => {
                assert_eq!(count, 3);
                MathExpression::UnderOver {
                    base: self.boxed(),
                    under: self.boxed(),
                    over: self.boxed(),
                }
            }
            RMD_MATH_EXPRESSION_TABLE => {
                let rows = (0..count)
                    .map(|_| {
                        let row = self.of_kind(RMD_MATH_EXPRESSION_TABLE_ROW);
                        (0..row.child_count)
                            .map(|_| {
                                let cell = self.of_kind(RMD_MATH_EXPRESSION_TABLE_CELL);
                                self.children(cell.child_count)
                            })
                            .collect()
                    })
                    .collect();
                MathExpression::Table { rows }
            }
            kind => panic!("a node of the unknown kind {kind}"),
        }
    }
}

/// Formulas that together hold every kind of node and token.
const FORMULAS: [(&str, bool); 12] = [
    (r"\sqrt{x+1} + \sqrt[3]{8}", false),
    (r"\binom{n}{k} = \frac{n!}{k!(n-k)!}", false),
    (r"x_i^2 + y_1 + z^{10}", false),
    (r"\sum_{i=1}^{n} i = \lim_{x \to 0} \sin x", true),
    (r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}", true),
    (r"\left( \frac{a}{b} \right]", false),
    (r"\text{if } x \not\in A \not a", false),
    (r"\hat{x} + \underline{y}", false),
    (
        r"f(x) = \begin{cases} 1 & x > 0 \\ 0 & \text{else} \end{cases}",
        true,
    ),
    (r"\begin{aligned} a &= b \\ c &= d \end{aligned}", true),
    (r"\left. x \middle| y \right.", false),
    ("", false),
];

#[test]
fn every_formula_reads_back_as_the_math_crate_gives_it() {
    let _exclusive = exclusive();
    let mut node_kinds = BTreeSet::new();
    let mut token_kinds = BTreeSet::new();
    for (source, display) in FORMULAS {
        let mode = if display { Mode::Display } else { Mode::Inline };
        let formula = Formula::parse(source, mode).unwrap();
        let accessibility = Accessibility::new(source, display, true);
        assert_eq!(accessibility.expression(), formula.expression(), "{source}");
        assert_eq!(
            accessibility.spoken_form(),
            formula.spoken_form(),
            "{source}"
        );
        node_kinds.extend(accessibility.nodes().iter().map(|node| node.kind));
        token_kinds.extend(accessibility.tokens().iter().map(|token| token.kind));
    }
    assert_eq!(node_kinds, (0..=RMD_MATH_EXPRESSION_TABLE_CELL).collect());
    assert_eq!(token_kinds, (0..=RMD_SPOKEN_COLUMN).collect());
}

#[test]
fn the_nodes_of_a_binomial_and_a_root_come_in_preorder() {
    let _exclusive = exclusive();
    let accessibility = Accessibility::new(r"\binom{n}{k}\sqrt{x}", false, true);
    let nodes: Vec<_> = accessibility
        .nodes()
        .iter()
        .map(|node| {
            let start = node.text_start as usize;
            let text = &accessibility.text()[start..start + node.text_length as usize];
            (node.kind, node.child_count, text)
        })
        .collect();
    assert_eq!(
        nodes,
        [
            (RMD_MATH_EXPRESSION_ROW, 2, ""),
            (RMD_MATH_EXPRESSION_FENCED, 3, ""),
            (RMD_MATH_EXPRESSION_OPERATOR, 0, "("),
            (RMD_MATH_EXPRESSION_TABLE, 2, ""),
            (RMD_MATH_EXPRESSION_TABLE_ROW, 1, ""),
            (RMD_MATH_EXPRESSION_TABLE_CELL, 1, ""),
            (RMD_MATH_EXPRESSION_IDENTIFIER, 0, "n"),
            (RMD_MATH_EXPRESSION_TABLE_ROW, 1, ""),
            (RMD_MATH_EXPRESSION_TABLE_CELL, 1, ""),
            (RMD_MATH_EXPRESSION_IDENTIFIER, 0, "k"),
            (RMD_MATH_EXPRESSION_OPERATOR, 0, ")"),
            (RMD_MATH_EXPRESSION_ROOT, 2, ""),
            (RMD_MATH_EXPRESSION_ROW, 1, ""),
            (RMD_MATH_EXPRESSION_IDENTIFIER, 0, "x"),
            (RMD_MATH_EXPRESSION_NUMBER, 0, "2"),
        ]
    );
}

#[test]
fn an_open_formula_reads_as_it_streams_and_one_past_a_limit_reads_as_its_source() {
    let _exclusive = exclusive();
    let open = Formula::parse_open(r"\frac{a}{", Mode::Inline).unwrap();
    let accessibility = Accessibility::new(r"\frac{a}{", false, false);
    assert_eq!(accessibility.expression(), open.expression());
    assert_eq!(accessibility.spoken_form(), open.spoken_form());

    let source = "x".repeat(8_193);
    assert!(Formula::parse(&source, Mode::Display).is_err());
    let accessibility = Accessibility::new(&source, true, true);
    assert_eq!(
        accessibility.expression(),
        MathExpression::Row(vec![MathExpression::Text(source.clone())])
    );
    assert_eq!(accessibility.spoken_form(), [Spoken::Text(source)]);
}

#[test]
fn a_null_or_malformed_argument_returns_invalid_and_empties_the_outputs() {
    let _exclusive = exclusive();
    let invalid = [0xFF_u8];
    // SAFETY: Each call gets null where it may check for null, and valid pointers elsewhere.
    unsafe {
        assert_eq!(
            rmd_formula_accessibility_create(b"x".as_ptr(), 1, false, true, None),
            RMD_INVALID_ARGUMENT
        );
        for (source, len) in [(ptr::null(), 1), (invalid.as_ptr(), invalid.len())] {
            let mut accessibility = MaybeUninit::new(ptr::dangling_mut());
            assert_eq!(
                rmd_formula_accessibility_create(
                    source,
                    len,
                    false,
                    true,
                    Some(&mut accessibility)
                ),
                RMD_INVALID_ARGUMENT
            );
            assert!(accessibility.assume_init().is_null());
        }
        let mut nodes = MaybeUninit::new(ptr::dangling());
        let mut tokens = MaybeUninit::new(ptr::dangling());
        let mut bytes = MaybeUninit::new(ptr::dangling());
        let mut count = MaybeUninit::new(usize::MAX);
        assert_eq!(
            rmd_formula_accessibility_expression(None, Some(&mut nodes), Some(&mut count)),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!((nodes.assume_init(), count.assume_init()), (ptr::null(), 0));
        count = MaybeUninit::new(usize::MAX);
        assert_eq!(
            rmd_formula_accessibility_spoken_form(None, Some(&mut tokens), Some(&mut count)),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(
            (tokens.assume_init(), count.assume_init()),
            (ptr::null(), 0)
        );
        count = MaybeUninit::new(usize::MAX);
        assert_eq!(
            rmd_formula_accessibility_text(None, Some(&mut bytes), Some(&mut count)),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!((bytes.assume_init(), count.assume_init()), (ptr::null(), 0));
        assert_eq!(rmd_formula_accessibility_free(None), RMD_INVALID_ARGUMENT);
        let mut cleared = ptr::null_mut();
        assert_eq!(rmd_formula_accessibility_free(Some(&mut cleared)), RMD_OK);
    }
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_empties_the_outputs_and_leaves_the_object_readable() {
    let _exclusive = exclusive();
    let mut out = MaybeUninit::new(ptr::dangling_mut());
    let status = inject(Function::FormulaAccessibilityCreate, || {
        // SAFETY: The source points to its bytes, and `out` is aligned storage for a pointer.
        unsafe { rmd_formula_accessibility_create(b"x".as_ptr(), 1, false, true, Some(&mut out)) }
    });
    // SAFETY: `rmd_formula_accessibility_create` writes its output before anything else.
    let out = unsafe { out.assume_init() };
    assert_eq!((status, out), (RMD_PANIC, ptr::null_mut()));

    let accessibility = Accessibility::new(r"\frac{a}{b}", false, true);
    let mut nodes = MaybeUninit::new(ptr::dangling());
    let mut count = MaybeUninit::new(usize::MAX);
    let status = inject(Function::FormulaAccessibilityExpression, || {
        // SAFETY: The object is alive, and both outputs are aligned storage.
        unsafe {
            rmd_formula_accessibility_expression(
                accessibility.object(),
                Some(&mut nodes),
                Some(&mut count),
            )
        }
    });
    // SAFETY: The call wrote both outputs before anything else.
    let outputs = unsafe { (nodes.assume_init(), count.assume_init()) };
    assert_eq!((status, outputs), (RMD_PANIC, (ptr::null(), 0)));
    let mut tokens = MaybeUninit::new(ptr::dangling());
    count = MaybeUninit::new(usize::MAX);
    let status = inject(Function::FormulaAccessibilitySpokenForm, || {
        // SAFETY: As above.
        unsafe {
            rmd_formula_accessibility_spoken_form(
                accessibility.object(),
                Some(&mut tokens),
                Some(&mut count),
            )
        }
    });
    // SAFETY: As above.
    let outputs = unsafe { (tokens.assume_init(), count.assume_init()) };
    assert_eq!((status, outputs), (RMD_PANIC, (ptr::null(), 0)));
    let mut bytes = MaybeUninit::new(ptr::dangling());
    count = MaybeUninit::new(usize::MAX);
    let status = inject(Function::FormulaAccessibilityText, || {
        // SAFETY: As above.
        unsafe {
            rmd_formula_accessibility_text(
                accessibility.object(),
                Some(&mut bytes),
                Some(&mut count),
            )
        }
    });
    // SAFETY: As above.
    let outputs = unsafe { (bytes.assume_init(), count.assume_init()) };
    assert_eq!((status, outputs), (RMD_PANIC, (ptr::null(), 0)));
    assert_eq!(accessibility.nodes().len(), 4);
    assert_eq!(accessibility.tokens().len(), 5);
    assert_eq!(accessibility.text(), "abab");

    let mut freed = Accessibility::new("x", false, true);
    let status = inject(Function::FormulaAccessibilityFree, || {
        // SAFETY: The pointer came from `rmd_formula_accessibility_create`, and nothing reads what
        // it lent.
        unsafe { rmd_formula_accessibility_free(Some(&mut freed.0)) }
    });
    assert_eq!((status, freed.0), (RMD_PANIC, ptr::null_mut()));
}
