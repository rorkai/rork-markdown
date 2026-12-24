# Showing Math

Typeset the TeX formulas of a reply, and know which commands the view reads.

## Overview

A ``Markdown`` view typesets formulas without any setup. It draws them with the system's math font
in the size and the color of the text around them.

```swift
Markdown(
    #"""
    The area of a circle is \(\pi r^2\), and its circumference is

    \[
    C = 2 \pi r.
    \]
    """#)
```

A formula in a line of text stands between `$…$` or `\(…\)`. One on lines of its own stands between
`$$…$$` or `\[…\]`, or in a fenced code block whose info string is `math`. A price such as `$5` stays
text. If your text uses one of these marks for something else, leave it out of the
``MarkdownMathDelimiters`` that you pass to ``SwiftUICore/View/markdownMathDelimiters(_:)``, or pass an
empty set to turn math off.

A formula in a line of text can break after a relation or an operator, as TeX breaks it. One on lines
of its own never breaks, and it scrolls sideways when it is wider than the view. If it starts a list
item, it lies beside the item's marker, or below the marker when it is wider than the room there.

### Change the look of formulas

Write a ``MarkdownMathBlockStyle`` for formulas on lines of their own. It sets their font size and
color, the space around them and a background. In a list or a quote, a formula takes only the font
size and the color. For formulas in a line of text, pass text attributes with a color for
``MarkdownInlineElement/math``.

### Copy and read aloud

The reader selects a formula as a whole, and a copy gives its TeX with the delimiters of the reply.
VoiceOver reads formulas in words. The words are Russian where the text around the formula is Russian,
and English everywhere else.

### Commands

The view reads these commands of LaTeX and amsmath. An environment stands between `\begin{…}` and
`\end{…}`, and `align`, `alignat`, `gather` and `equation` can end in a star.

| Kind | Commands |
| --- | --- |
| Fractions and roots | `\frac` `\dfrac` `\tfrac` `\cfrac` `\genfrac` `\binom` `\dbinom` `\tbinom` `\sqrt` `\over` `\atop` `\choose` `\brace` `\brack` |
| Matrices | `matrix` `pmatrix` `bmatrix` `Bmatrix` `vmatrix` `Vmatrix` `smallmatrix` `array` `subarray` |
| Cases | `cases` `dcases` `rcases` `drcases` |
| Aligned lines | `align` `aligned` `alignat` `alignedat` `split` `gather` `gathered` `equation` |
| Lines and columns | `\\` `\cr` `&` `\hline` `\hdashline` `\substack` |
| Numbers of formulas on lines of their own | `\tag` `\notag` `\nonumber` |
| Named operators | `\arccos` `\arcsin` `\arctan` `\arg` `\cos` `\cosh` `\cot` `\coth` `\csc` `\deg` `\det` `\dim` `\exp` `\gcd` `\hom` `\inf` `\ker` `\lg` `\lim` `\liminf` `\limsup` `\ln` `\log` `\max` `\min` `\Pr` `\sec` `\sin` `\sinh` `\sup` `\tan` `\tanh` `\operatorname` |
| Named operators of Russian texts | `\tg` `\ctg` `\cotg` `\cosec` `\arctg` `\arcctg` `\sh` `\ch` `\th` `\cth` |
| Relations with more space, and negation | `\iff` `\implies` `\impliedby` `\not` |
| Limits and remainders | `\limits` `\nolimits` `\displaylimits` `\bmod` `\pmod` `\mod` `\pod` |
| Delimiters | `\left` `\right` `\middle` `\big` `\Big` `\bigg` `\Bigg` and each with `l`, `r` or `m` |
| Accents | `\hat` `\widehat` `\check` `\widecheck` `\tilde` `\widetilde` `\acute` `\grave` `\dot` `\ddot` `\dddot` `\breve` `\bar` `\vec` `\mathring` |
| Lines, braces and arrows over and under | `\overline` `\underline` `\overbrace` `\underbrace` `\overset` `\underset` `\stackrel` `\overrightarrow` `\overleftarrow` `\overleftrightarrow` `\underrightarrow` `\underleftarrow` `\underleftrightarrow` `\Overrightarrow` `\overleftharpoon` `\overrightharpoon` `\utilde` |
| Arrows with text | `\xrightarrow` `\xleftarrow` `\xleftrightarrow` `\xRightarrow` `\xLeftarrow` `\xLeftrightarrow` `\xmapsto` `\xhookrightarrow` `\xhookleftarrow` `\xtwoheadrightarrow` `\xtwoheadleftarrow` `\xrightharpoonup` `\xrightharpoondown` `\xleftharpoonup` `\xleftharpoondown` `\xrightleftharpoons` `\xleftrightharpoons` `\xlongequal` |
| Alphabets | `\mathrm` `\mathup` `\mathit` `\mathbf` `\mathsf` `\mathtt` `\mathcal` `\mathscr` `\mathfrak` `\mathbb` `\Bbb` `\mathnormal` `\boldsymbol` `\bm` `\rm` `\it` `\mit` `\bf` `\sf` `\tt` `\cal` |
| Text | `\text` `\textrm` `\textbf` `\textit` `\textsf` `\texttt` `\textup` `\textnormal` `\emph` `\mbox` `\hbox` |
| Characters in text | `\textellipsis` `\textendash` `\textemdash` `\textdegree` `\textbackslash` `\S` `\P` `\copyright` |
| Styles | `\displaystyle` `\textstyle` `\scriptstyle` `\scriptscriptstyle` |
| Space | `\,` `\:` `\;` `\!` `\ ` `~` `\thinspace` `\medspace` `\thickspace` `\negthinspace` `\negmedspace` `\negthickspace` `\space` `\nobreakspace` `\quad` `\qquad` `\enspace` `\hspace` `\kern` `\mkern` `\hskip` `\mskip` `\phantom` `\hphantom` `\vphantom` |
| Boxes | `\boxed` |
| Classes | `\mathord` `\mathop` `\mathbin` `\mathrel` `\mathopen` `\mathclose` `\mathpunct` `\mathinner` |

Greek letters, operators, relations, arrows and the other symbols are in
[symbols.txt](https://github.com/rorkai/rork-markdown/blob/main/crates/rork-markdown-math/symbols.txt),
with their characters.

### What does not typeset

The view does not read macros such as `\newcommand`, the chemistry of `\ce`, or `\cancel`. A command
that it does not know shows as its name, and the rest of the formula still typesets. The text of
`\color`, `\textcolor`, `\colorbox` and `\fcolorbox` shows in the color of the text around it.

A formula shows its source in these cases.

- It is longer than 8,192 UTF-16 code units.
- Its groups, scripts, fractions and environments nest more than 32 deep.
- One of its environments has more than 1,024 rows or 256 columns.
- Its paragraph, quote or list item also holds HTML, unless a code block or a table lies between the
  two.
- It is in a table cell with an image or with HTML other than a `<br>`.
- It has a `\tag` and starts a list item.
- One of its rows has a `\tag`, and the formula is not a single `align`, `gather` or other alignment of
  lines, or it also has an `\hline` or a `\tag` of its own.
