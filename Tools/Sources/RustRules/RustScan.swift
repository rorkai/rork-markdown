/// A comment in Rust source, with the line it starts on.
struct RustComment {
    /// The form of a comment, which decides the rule that applies to it.
    enum Style {
        /// A `//` comment that is not rustdoc, such as `// text` or `//// text`.
        case line

        /// A `///` rustdoc comment, which documents the item after it.
        case outerDocumentation

        /// A `//!` rustdoc comment, which documents the module or crate that holds it.
        case innerDocumentation

        /// A `/* */` comment that rustdoc ignores.
        case block

        /// A `/** */` or `/*! */` block that rustdoc reads.
        case blockDocumentation
    }

    var style: Style

    /// The line the comment starts on, counted from 1.
    var line: Int

    /// The comment's text, starting at its first slash.
    ///
    /// A line comment ends before its line ending, and a block comment keeps its full text.
    var text: String

    /// Whether code comes before the comment on its first line.
    var followsCode: Bool
}

/// The comments of a Rust file and the lines that hold code.
///
/// The scan reads tokens only as far as it needs to tell comments from code. It skips string,
/// raw string, byte, C string and character literals, so a comment marker inside one is text, and
/// it reads nested block comments as Rust does. Lifetimes and labels are told apart from character
/// literals by the quote that closes a character.
struct RustScan {
    /// The comments in the order they appear.
    private(set) var comments: [RustComment] = []

    /// The lines that hold code outside comments, counted from 1.
    private(set) var linesWithCode: Set<Int> = []

    /// The lines that hold the `unsafe` keyword outside comments and literals.
    private(set) var linesWithUnsafe: Set<Int> = []

    private let bytes: [UInt8]
    private var index = 0
    private var line = 1

    /// Scans one Rust file.
    init(_ source: String) {
        bytes = Array(source.utf8)
        while index < bytes.count {
            scanToken()
        }
    }

    private mutating func scanToken() {
        let current = bytes[index]
        switch current {
        case .newline:
            line += 1
            index += 1
        case .space, .tab, .carriageReturn:
            index += 1
        case .slash where byte(at: index + 1) == .slash:
            scanLineComment()
        case .slash where byte(at: index + 1) == .asterisk:
            scanBlockComment()
        case .quote:
            linesWithCode.insert(line)
            index += 1
            scanQuotedBody()
        case .apostrophe:
            linesWithCode.insert(line)
            scanCharacterOrLifetime()
        default:
            linesWithCode.insert(line)
            if current.isIdentifierByte {
                scanWord()
            } else {
                index += 1
            }
        }
    }

    private func byte(at position: Int) -> UInt8? {
        position < bytes.count ? bytes[position] : nil
    }

    private mutating func scanLineComment() {
        let start = index
        while index < bytes.count, bytes[index] != .newline {
            index += 1
        }
        var text = String(decoding: bytes[start..<index], as: UTF8.self)
        if text.hasSuffix("\r") {
            text.removeLast()
        }
        let style: RustComment.Style
        if text.hasPrefix("//!") {
            style = .innerDocumentation
        } else if text.hasPrefix("///"), !text.hasPrefix("////") {
            style = .outerDocumentation
        } else {
            style = .line
        }
        comments.append(
            RustComment(
                style: style,
                line: line,
                text: text,
                followsCode: linesWithCode.contains(line)
            )
        )
    }

    private mutating func scanBlockComment() {
        let start = index
        let startLine = line
        let followsCode = linesWithCode.contains(line)
        var depth = 0
        repeat {
            if bytes[index] == .slash, byte(at: index + 1) == .asterisk {
                depth += 1
                index += 2
            } else if bytes[index] == .asterisk, byte(at: index + 1) == .slash {
                depth -= 1
                index += 2
            } else {
                if bytes[index] == .newline {
                    line += 1
                }
                index += 1
            }
        } while depth > 0 && index < bytes.count
        let text = String(decoding: bytes[start..<index], as: UTF8.self)
        let readsAsDocumentation =
            (text.hasPrefix("/**") && !text.hasPrefix("/***") && text != "/**/")
            || text.hasPrefix("/*!")
        comments.append(
            RustComment(
                style: readsAsDocumentation ? .blockDocumentation : .block,
                line: startLine,
                text: text,
                followsCode: followsCode
            )
        )
    }

    private mutating func scanQuotedBody() {
        while index < bytes.count {
            switch bytes[index] {
            case .backslash:
                if byte(at: index + 1) == .newline {
                    startLineInsideLiteral()
                }
                index += 2
            case .quote:
                index += 1
                return
            case .newline:
                startLineInsideLiteral()
                index += 1
            default:
                index += 1
            }
        }
    }

    private mutating func scanRawStringBody(hashes: Int) {
        while index < bytes.count {
            if bytes[index] == .newline {
                startLineInsideLiteral()
            } else if bytes[index] == .quote {
                var end = index + 1
                while end - index - 1 < hashes, byte(at: end) == .hash {
                    end += 1
                }
                if end - index - 1 == hashes {
                    index = end
                    return
                }
            }
            index += 1
        }
    }

    private mutating func startLineInsideLiteral() {
        line += 1
        linesWithCode.insert(line)
    }

    private mutating func scanCharacterOrLifetime() {
        let next = index + 1
        guard let first = byte(at: next) else {
            index += 1
            return
        }
        if first == .backslash {
            var end = next + 2
            while end < bytes.count, bytes[end] != .apostrophe, bytes[end] != .newline {
                end += 1
            }
            index = min(end + 1, bytes.count)
            return
        }
        let width = first.scalarWidth
        if byte(at: next + width) == .apostrophe {
            index = next + width + 1
        } else {
            index += 1
        }
    }

    private mutating func scanWord() {
        let start = index
        while index < bytes.count, bytes[index].isIdentifierByte {
            index += 1
        }
        let word = String(decoding: bytes[start..<index], as: UTF8.self)
        switch word {
        case "unsafe":
            linesWithUnsafe.insert(line)
        case "r", "br", "cr":
            var end = index
            while byte(at: end) == .hash {
                end += 1
            }
            if byte(at: end) == .quote {
                let hashes = end - index
                index = end + 1
                scanRawStringBody(hashes: hashes)
            }
        case "b", "c":
            if byte(at: index) == .quote {
                index += 1
                scanQuotedBody()
            } else if word == "b", byte(at: index) == .apostrophe {
                scanCharacterOrLifetime()
            }
        default:
            break
        }
    }
}

extension UInt8 {
    fileprivate static let tab = UInt8(ascii: "\t")
    fileprivate static let newline = UInt8(ascii: "\n")
    fileprivate static let carriageReturn = UInt8(ascii: "\r")
    fileprivate static let space = UInt8(ascii: " ")
    fileprivate static let quote = UInt8(ascii: "\"")
    fileprivate static let hash = UInt8(ascii: "#")
    fileprivate static let apostrophe = UInt8(ascii: "'")
    fileprivate static let asterisk = UInt8(ascii: "*")
    fileprivate static let slash = UInt8(ascii: "/")
    fileprivate static let backslash = UInt8(ascii: "\\")

    fileprivate var isIdentifierByte: Bool {
        switch self {
        case UInt8(ascii: "a")...UInt8(ascii: "z"), UInt8(ascii: "A")...UInt8(ascii: "Z"),
            UInt8(ascii: "0")...UInt8(ascii: "9"), UInt8(ascii: "_"), 0x80...:
            true
        default:
            false
        }
    }

    fileprivate var scalarWidth: Int {
        switch self {
        case 0xF0...:
            4
        case 0xE0...:
            3
        case 0xC0...:
            2
        default:
            1
        }
    }
}
