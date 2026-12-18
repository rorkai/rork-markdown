//! Measures where a browser draws the glyphs of formulas that the math crate writes as MathML, as
//! `make math-references` does.
//!
//! The run serves one page, the math font, the faces of the text font and the fallback font from a
//! local HTTP server, starts the browser on the page and waits for the page to send back its
//! measurements.
//! The page renders each formula with the math font at 1,000 points, so a layout unit of the
//! browser is far below the precision that the file keeps. A display formula renders inline in
//! display style, which leaves its baseline on the line of a marker that measures it. The text of
//! each `mtext` outside an `merror` sits in a `span` in the text font at nine tenths of the size
//! of the `mtext`, so it takes the size of the paragraph's text scaled down in a script as the
//! math font is, as the math module sets it. A character that the math font lacks falls back to
//! the text font and then to the fallback font, as the math module's fallback does.
//!
//! The file that the run writes starts with the browser's user agent. Each formula follows as its
//! line of the formula list, then a `box` line with the width, height and depth of the `math`
//! element. Each token element that draws characters, such as an `mi` or an `mo`, follows with a
//! `glyph` line for each of its characters and then an `ink` line. A `glyph` line holds the
//! character's code point, the x of its origin from the left edge of the box and the font size of
//! the element that holds its text.
//! The origin of a token's only character is the left of the token's box after its leading space,
//! which for a combining mark that WebKit fits to its ink is the left of the ink. The leading space
//! is an operator's `lspace` when the browser draws that space inside the box, as WebKit and Gecko
//! do and Chromium does not (2026-12-17). An `ink` line holds the top and the bottom of the token's
//! box, measured downward from the formula's baseline. WebKit fits that box to the token's ink and
//! for some tokens stretches it to the baseline, and Gecko stretches it over the font's ascent and
//! descent around the baseline. Every length is in ems of the formula's font size. The invisible
//! operators U+2061 to U+2064 draw nothing, so they have no line.
//!
//! A `rule` line follows the tokens for each rule that the formula draws, in the order of the
//! elements that draw them. It holds the rule's left, top, right and bottom, measured like the
//! other lengths, or `-` for an edge that the page cannot work out. The page finds a fraction's bar
//! from its axis and thickness, which come from the font's constants, the line of an overline or
//! underline from the border that draws it, and the rule of a square root from the top of its box
//! and the font's extra ascender. Of the rule of a radical with a degree, it finds only the right
//! edge. The rules of a table come from the borders of its cells, row by row, the rules above a row
//! before those beside its cells, which come cell by cell. A rule across a row spans the cells that
//! have its border, and each line of a double border is a rule a third of the border's width. The
//! frame of `\boxed` comes from the border of its row, as its top, left, right and bottom rules,
//! with the side rules between the other two.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{fs, thread};

use read_fonts::tables::math::MathConstant;
use read_fonts::{FontRef, TableProvider as _};
use rork_markdown_math::{Formula, Mode};

use crate::math_font::{FALLBACK_FONT_OPTION, TEXT_FONT_OPTIONS, TEXT_SCALE};

/// How long the browser has to load the page and send its measurements.
const TIMEOUT: Duration = Duration::from_secs(120);

/// The page's script, which waits for the font, measures every formula and sends the lines of the
/// result to `/result`.
const SCRIPT: &str = r"
const lines = [];
const em = parseFloat(getComputedStyle(document.body).fontSize);
const number = (value) => (value / em).toFixed(4);
const spaceInBox = (() => {
  const widths = ['0em', '1em'].map((lspace) => {
    const math = document.createElementNS('http://www.w3.org/1998/Math/MathML', 'math');
    const operator = document.createElementNS('http://www.w3.org/1998/Math/MathML', 'mo');
    operator.setAttribute('lspace', lspace);
    operator.setAttribute('rspace', '0em');
    operator.textContent = '+';
    math.append(operator);
    document.body.append(math);
    const width = operator.getBoundingClientRect().width;
    math.remove();
    return width;
  });
  return widths[1] - widths[0] > em / 2;
})();
const leading = (token, size) => {
  const space = token.localName === 'mo' ? token.getAttribute('lspace') : null;
  if (!spaceInBox || space === null || space === '0') {
    return 0;
  }
  if (!space.endsWith('em')) {
    throw new Error('lspace ' + space + ' is not in ems');
  }
  return parseFloat(space) * size;
};
const length = (value, size) => {
  if (value === '0') {
    return 0;
  }
  const units = { em: size, pt: 4 / 3, px: 1 };
  const unit = Object.keys(units).find((name) => value.endsWith(name));
  if (unit === undefined) {
    throw new Error('the length ' + value + ' has no unit that the page reads');
  }
  return parseFloat(value) * units[unit];
};
const characters = (token) => {
  const found = [];
  const walker = document.createTreeWalker(token, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    let offset = 0;
    for (const character of node.data) {
      const end = offset + character.length;
      const code = character.codePointAt(0);
      if ((code < 0x2061 || code > 0x2064) && character.trim() !== '') {
        found.push({ node, offset, end, code });
      }
      offset = end;
    }
  }
  return found;
};
const baselines = new Map();
for (const fraction of document.querySelectorAll('mfrac')) {
  const row = document.createElementNS('http://www.w3.org/1998/Math/MathML', 'mrow');
  const probe = document.createElementNS('http://www.w3.org/1998/Math/MathML', 'mspace');
  fraction.replaceWith(row);
  row.append(probe, fraction);
  baselines.set(fraction, probe);
}
const rule = (left, top, right, bottom) => {
  const empty = (from, to) => from !== null && to !== null && !(to > from);
  if (empty(left, right) || empty(top, bottom)) {
    return;
  }
  const field = (value) => (value === null ? '-' : number(value));
  lines.push('rule ' + [left, top, right, bottom].map(field).join(' '));
};
const borderLines = (style, side) => {
  const width = parseFloat(style['border' + side + 'Width']);
  const kind = style['border' + side + 'Style'];
  if (!(width > 0) || kind === 'none') {
    return [];
  }
  return kind === 'double' ? [[0, width / 3], [(width * 2) / 3, width]] : [[0, width]];
};
const table = (element, box, baseline) => {
  const rows = [...element.children].filter((row) => row.localName === 'mtr');
  rows.forEach((row, index) => {
    const cells = [...row.children]
      .filter((cell) => cell.localName === 'mtd')
      .map((cell) => ({ rect: cell.getBoundingClientRect(), style: getComputedStyle(cell) }));
    const across = (side, edge) => {
      const ruled = cells.filter(({ style }) => borderLines(style, side).length > 0);
      if (ruled.length === 0) {
        return;
      }
      const left = Math.min(...ruled.map(({ rect }) => rect.left)) - box.left;
      const right = Math.max(...ruled.map(({ rect }) => rect.right)) - box.left;
      const top = edge(ruled[0]) - baseline;
      for (const [from, to] of borderLines(ruled[0].style, side)) {
        rule(left, top + from, right, top + to);
      }
    };
    across('Top', ({ rect }) => rect.top);
    for (const { rect, style } of cells) {
      const top = rect.top + parseFloat(style.borderTopWidth) - baseline;
      const bottom = rect.bottom - parseFloat(style.borderBottomWidth) - baseline;
      for (const [from, to] of borderLines(style, 'Left')) {
        rule(rect.left + from - box.left, top, rect.left + to - box.left, bottom);
      }
      const start = rect.right - parseFloat(style.borderRightWidth) - box.left;
      for (const [from, to] of borderLines(style, 'Right')) {
        rule(start + from, top, start + to, bottom);
      }
    }
    if (index === rows.length - 1) {
      across('Bottom', ({ rect, style }) => rect.bottom - parseFloat(style.borderBottomWidth));
    }
  });
};
const frame = (rect, style, box, baseline) => {
  const left = rect.left - box.left;
  const right = rect.right - box.left;
  const above = parseFloat(style.borderTopWidth);
  const below = parseFloat(style.borderBottomWidth);
  const before = parseFloat(style.borderLeftWidth);
  const after = parseFloat(style.borderRightWidth);
  rule(left, rect.top - baseline, right, rect.top + above - baseline);
  rule(left, rect.top + above - baseline, left + before, rect.bottom - below - baseline);
  rule(right - after, rect.top + above - baseline, right, rect.bottom - below - baseline);
  rule(left, rect.bottom - below - baseline, right, rect.bottom - baseline);
};
const rules = (math, box, baseline) => {
  for (const element of math.querySelectorAll('mfrac, msqrt, mroot, mover, munder, mtable, mrow')) {
    if (element.closest('mphantom') !== null) {
      continue;
    }
    const rect = element.getBoundingClientRect();
    const style = getComputedStyle(element);
    const size = parseFloat(style.fontSize);
    const left = rect.left - box.left;
    const right = rect.right - box.left;
    if (element.localName === 'mfrac') {
      const thickness = element.hasAttribute('linethickness')
        ? length(element.getAttribute('linethickness'), size)
        : constants.fractionRuleThickness * size;
      if (thickness > 0) {
        const center = baselines.get(element).getBoundingClientRect().bottom - constants.axisHeight * size;
        rule(left + parseFloat(style.paddingLeft), center - thickness / 2 - baseline,
          right - parseFloat(style.paddingRight), center + thickness / 2 - baseline);
      }
    } else if (element.localName === 'msqrt') {
      const top = rect.top + constants.radicalExtraAscender * size;
      rule(null, top - baseline, right, top + constants.radicalRuleThickness * size - baseline);
    } else if (element.localName === 'mroot') {
      rule(null, null, right, null);
    } else if (element.localName === 'mover') {
      const border = parseFloat(style.borderTopWidth);
      if (border > 0) {
        rule(left, rect.top - baseline, right, rect.top + border - baseline);
      }
    } else if (element.localName === 'munder') {
      const border = parseFloat(style.borderBottomWidth);
      if (border > 0) {
        rule(left, rect.bottom - border - baseline, right, rect.bottom - baseline);
      }
    } else if (element.localName === 'mtable') {
      table(element, box, baseline);
    } else if (element.localName === 'mrow' && parseFloat(style.borderTopWidth) > 0) {
      frame(rect, style, box, baseline);
    }
  }
};
const measure = () => {
  lines.push('engine ' + navigator.userAgent);
  for (const formula of document.querySelectorAll('p.formula')) {
    const baseline = formula.querySelector('.baseline').getBoundingClientRect().bottom;
    const math = formula.querySelector('math');
    const box = math.getBoundingClientRect();
    lines.push('formula ' + formula.dataset.index);
    lines.push('box ' + number(box.width) + ' ' + number(baseline - box.top) + ' ' + number(box.bottom - baseline));
    for (const token of math.querySelectorAll('mi, mn, mo, mtext, ms')) {
      if (token.closest('mphantom') !== null || getComputedStyle(token).display === 'none') {
        continue;
      }
      const found = characters(token);
      if (found.length === 0) {
        continue;
      }
      const size = parseFloat(getComputedStyle(token).fontSize);
      const ink = token.getBoundingClientRect();
      for (const { node, offset, end, code } of found) {
        const characterSize = parseFloat(getComputedStyle(node.parentElement).fontSize);
        let x = ink.left + leading(token, size);
        if (found.length > 1) {
          const range = document.createRange();
          range.setStart(node, offset);
          range.setEnd(node, end);
          x = range.getBoundingClientRect().left;
        }
        const name = 'U+' + code.toString(16).toUpperCase().padStart(4, '0');
        lines.push('glyph ' + name + ' ' + number(x - box.left) + ' ' + number(characterSize));
      }
      lines.push('ink ' + number(ink.top - baseline) + ' ' + number(ink.bottom - baseline));
    }
    rules(math, box, baseline);
  }
};
for (const token of document.querySelectorAll(':not(merror) > mtext')) {
  const span = document.createElement('span');
  span.className = 'text';
  span.append(...token.childNodes);
  token.append(span);
}
Promise.all(
  ['1em PinnedMath', '1em PinnedText', 'bold 1em PinnedText', 'italic 1em PinnedText',
    'bold italic 1em PinnedText', '1em PinnedFallback'].map((font) => document.fonts.load(font)),
)
  .then(() => document.fonts.ready)
  .then(measure)
  .catch((error) => lines.push('error ' + error))
  .finally(() => fetch('/result', { method: 'POST', body: lines.join('\n') + '\n' }));
";

/// Writes the measurements of the formulas in the file `formulas` to the file that `--output`
/// names, with the browser that `browser` starts when the page's URL is added to it, and returns
/// the exit status.
pub fn run(options: &HashMap<String, String>, arguments: &[String]) -> Result<u8, String> {
    let ([formulas, browser @ ..], Some(font), Some(output)) =
        (arguments, options.get("--font"), options.get("--output"))
    else {
        return Err(crate::USAGE.to_owned());
    };
    let text_fonts = TEXT_FONT_OPTIONS
        .iter()
        .chain([&FALLBACK_FONT_OPTION])
        .map(|option| {
            let path = options.get(*option).unwrap_or(font);
            fs::read(path).map_err(|error| format!("{path} cannot be read: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if browser.is_empty() {
        return Err(crate::USAGE.to_owned());
    }
    let list = fs::read_to_string(formulas)
        .map_err(|error| format!("{formulas} cannot be read as UTF-8 text: {error}"))?;
    let formulas = parse_list(&list)?;
    let font = fs::read(font).map_err(|error| format!("{font} cannot be read: {error}"))?;
    let constants = constants(&font)?;
    let page = page(&formulas, &constants)?;
    let lines = measure(&page, &font, &text_fonts, browser)?;
    let measurements = reference(&formulas, &lines)?;
    fs::write(output, measurements)
        .map_err(|error| format!("{output} cannot be written: {error}"))?;
    println!("Measured {} formulas in the browser.", formulas.len());
    Ok(0)
}

/// Reads a list of formulas, which holds one formula on each line between `$` delimiters, or `$$`
/// delimiters for a display formula, and returns each line with its mode and its TeX.
fn parse_list(list: &str) -> Result<Vec<(&str, Mode, &str)>, String> {
    list.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            if let Some(tex) = line
                .strip_prefix("$$")
                .and_then(|rest| rest.strip_suffix("$$"))
            {
                Ok((line, Mode::Display, tex))
            } else {
                line.strip_prefix('$')
                    .and_then(|rest| rest.strip_suffix('$'))
                    .map(|tex| (line, Mode::Inline, tex))
                    .ok_or_else(|| format!("{line:?} is not between dollar signs"))
            }
        })
        .collect()
}

/// Returns the page that measures the formulas.
fn page(formulas: &[(&str, Mode, &str)], constants: &str) -> Result<String, String> {
    let mut page = String::from(concat!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>",
        "@font-face{font-family:PinnedMath;src:url(/font.otf)}",
        "@font-face{font-family:PinnedText;src:url(/text-0.otf)}",
        "@font-face{font-family:PinnedText;font-weight:bold;src:url(/text-1.otf)}",
        "@font-face{font-family:PinnedText;font-style:italic;src:url(/text-2.otf)}",
        "@font-face{font-family:PinnedText;font-weight:bold;font-style:italic;src:url(/text-3.otf)}",
        "@font-face{font-family:PinnedFallback;src:url(/text-4.otf)}",
        "body{margin:0;font:1000pt/1.5 PinnedMath}p{margin:0;white-space:nowrap}",
        "math{font-family:PinnedMath,PinnedText,PinnedFallback}merror{border:none}",
        ".baseline{display:inline-block;width:0;height:0}",
        ":not(merror)>mtext{font-family:PinnedText,PinnedFallback}",
    ));
    write!(
        page,
        ".text{{font-size:{TEXT_SCALE}em}}</style></head><body>"
    )
    .map_err(|error| error.to_string())?;
    for (index, (line, mode, tex)) in formulas.iter().enumerate() {
        let formula = Formula::parse(tex, *mode)
            .map_err(|error| format!("{line} cannot be read: {error}"))?;
        let mathml = formula
            .to_mathml()
            .map_err(|error| format!("{line} cannot be written as MathML: {error}"))?;
        let mathml = match mode {
            Mode::Display => mathml.replacen(
                "<math display=\"block\">",
                "<math displaystyle=\"true\">",
                1,
            ),
            Mode::Inline => mathml,
        };
        write!(
            page,
            "<p class=\"formula\" data-index=\"{index}\"><span class=\"baseline\"></span>{mathml}</p>"
        )
        .map_err(|error| error.to_string())?;
    }
    write!(page, "<script>{constants}{SCRIPT}</script></body></html>")
        .map_err(|error| error.to_string())?;
    Ok(page)
}

/// Returns the script that defines the font's constants which place the rules that the browser
/// draws itself, in ems.
fn constants(font: &[u8]) -> Result<String, String> {
    let font =
        FontRef::new(font).map_err(|error| format!("The math font cannot be read: {error}"))?;
    let units_per_em = f64::from(
        font.head()
            .map_err(|error| format!("The math font has no head table: {error}"))?
            .units_per_em(),
    );
    let constants = font
        .math()
        .and_then(|math| math.math_constants())
        .map_err(|error| format!("The math font has no MATH constants: {error}"))?;
    let em = |constant| f64::from(constants.constant(constant)) / units_per_em;
    Ok(format!(
        "const constants = {{ axisHeight: {}, fractionRuleThickness: {}, radicalRuleThickness: {}, radicalExtraAscender: {} }};",
        em(MathConstant::AxisHeight),
        em(MathConstant::FractionRuleThickness),
        em(MathConstant::RadicalRuleThickness),
        em(MathConstant::RadicalExtraAscender),
    ))
}

/// Serves the page, the math font and the faces of the text font to the browser and returns the
/// lines that the page sends back.
fn measure(
    page: &str,
    font: &[u8],
    text_fonts: &[Vec<u8>],
    browser: &[String],
) -> Result<String, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|error| format!("The local server cannot start: {error}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| format!("The local server cannot start: {error}"))?;
    let address = listener
        .local_addr()
        .map_err(|error| format!("The local server has no address: {error}"))?;
    let [program, arguments @ ..] = browser else {
        return Err(crate::USAGE.to_owned());
    };
    let mut command = Command::new(program);
    command
        .args(arguments)
        .arg(format!("http://{address}/"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|error| format!("{program} cannot start: {error}"))?;
    let result = serve(&listener, page, font, text_fonts, &mut child);
    stop(&mut child);
    result
}

/// Answers the browser's requests until the page sends its measurements, the browser exits or
/// the time runs out.
///
/// Each connection gets its own thread, because a browser may open one that it never sends a
/// request on.
fn serve(
    listener: &TcpListener,
    page: &str,
    font: &[u8],
    text_fonts: &[Vec<u8>],
    child: &mut Child,
) -> Result<String, String> {
    let started = Instant::now();
    let (sender, receiver) = mpsc::channel();
    thread::scope(|scope| {
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let sender = sender.clone();
                    scope.spawn(move || {
                        if let Ok(Some(body)) = answer(stream, page, font, text_fonts) {
                            let _ = sender.send(body);
                        }
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if let Ok(body) = receiver.try_recv() {
                        return Ok(body);
                    }
                    if let Ok(Some(status)) = child.try_wait() {
                        return Err(format!(
                            "The browser exited with {status} before the page sent its measurements."
                        ));
                    }
                    if started.elapsed() > TIMEOUT {
                        return Err(format!(
                            "The page sent no measurements within {} seconds.",
                            TIMEOUT.as_secs()
                        ));
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(format!("The local server failed: {error}")),
            }
        }
    })
}

/// Answers one request, and returns the body of a request that sends the measurements.
fn answer(
    stream: TcpStream,
    page: &str,
    font: &[u8],
    text_fonts: &[Vec<u8>],
) -> io::Result<Option<String>> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut fields = request.split_whitespace();
    let (method, path) = (fields.next().unwrap_or(""), fields.next().unwrap_or(""));
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let (status, content_type, content, result): (&str, &str, &[u8], _) = match (method, path) {
        ("GET", "/") => ("200 OK", "text/html; charset=utf-8", page.as_bytes(), None),
        ("GET", "/font.otf") => ("200 OK", "font/otf", font, None),
        ("GET", path) if let Some(face) = text_face(path, text_fonts) => {
            ("200 OK", "font/otf", face, None)
        }
        ("POST", "/result") => (
            "204 No Content",
            "text/plain",
            &[],
            Some(String::from_utf8_lossy(&body).into_owned()),
        ),
        _ => ("404 Not Found", "text/plain", &[], None),
    };
    let mut stream = reader.into_inner();
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        content.len()
    )?;
    stream.write_all(content)?;
    stream.flush()?;
    Ok(result)
}

/// Returns the face of the text font that `path` asks for, such as `/text-1.otf` for the second,
/// or the fallback font after the faces.
fn text_face<'f>(path: &str, text_fonts: &'f [Vec<u8>]) -> Option<&'f [u8]> {
    let index: usize = path
        .strip_prefix("/text-")?
        .strip_suffix(".otf")?
        .parse()
        .ok()?;
    text_fonts.get(index).map(Vec::as_slice)
}

/// Stops the browser, and on Unix every process that it started.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let _ = Command::new("kill")
            .args(["-TERM", "--", &group])
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Writes the reference file from the formula list and the lines that the page sent.
fn reference(formulas: &[(&str, Mode, &str)], lines: &str) -> Result<String, String> {
    let mut output = String::new();
    let mut lines = lines.lines();
    let engine = lines
        .next()
        .and_then(|line| line.strip_prefix("engine "))
        .ok_or_else(|| format!("The page sent no measurements: {lines:?}"))?;
    writeln!(output, "engine {engine}").map_err(|error| error.to_string())?;
    for line in lines {
        if let Some(index) = line.strip_prefix("formula ") {
            let index: usize = index
                .parse()
                .map_err(|_| format!("The page sent {line:?}, which names no formula."))?;
            let (source, ..) = formulas
                .get(index)
                .ok_or_else(|| format!("The page sent {line:?}, which names no formula."))?;
            writeln!(output, "{source}").map_err(|error| error.to_string())?;
        } else if ["box ", "glyph ", "ink ", "rule "]
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            writeln!(output, "{line}").map_err(|error| error.to_string())?;
        } else {
            return Err(format!("The page sent {line:?}."));
        }
    }
    Ok(output)
}
