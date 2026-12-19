//! Checks how a source decodes UTF-8 that arrives in arbitrary chunks and converts offsets.

use std::ops::Range;

use rork_markdown_core::Source;

/// Text whose characters take one to four UTF-8 bytes and one or two UTF-16 units, with emoji
/// that join several scalars, combining marks, CJK text and both kinds of line ending.
const MIXED: &str = "Plain ASCII, then caf\u{E9} and cafe\u{301}.\r\n\
    Ti\u{1EBF}ng Vi\u{1EC7}t uses stacked marks: a\u{302}\u{301}.\n\
    \u{6F22}\u{5B57}\u{304B}\u{306A} and \u{D55C}\u{AE00} sit next to \u{1F600} and \u{1F469}\u{200D}\u{1F469}\u{200D}\u{1F467}.\r\n\
    Flags \u{1F1FA}\u{1F1F8} and keycaps 1\u{FE0F}\u{20E3} end the line\r\n";

/// Splits bytes into chunks whose sizes cycle through `sizes`, so that chunks end inside UTF-8
/// sequences and between a CR and an LF.
fn chunks<'a>(bytes: &'a [u8], sizes: &[usize]) -> Vec<&'a [u8]> {
    let mut chunks = Vec::new();
    let mut start = 0;
    for &size in sizes.iter().cycle() {
        if start >= bytes.len() {
            break;
        }
        let end = (start + size).min(bytes.len());
        chunks.push(&bytes[start..end]);
        start = end;
    }
    chunks
}

fn utf16_ranges_of_replacements(text: &str) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut offset = 0;
    for character in text.chars() {
        let next = offset + character.len_utf16();
        if character == '\u{FFFD}' {
            match ranges.last_mut() {
                Some(last) if last.end == offset => last.end = next,
                _ => ranges.push(offset..next),
            }
        }
        offset = next;
    }
    ranges
}

#[test]
fn offsets_count_utf16_units_wherever_the_chunks_split_the_text() {
    let text = MIXED.repeat(5);
    for sizes in [&[1][..], &[2, 3], &[5, 1, 7], &[64], &[63, 2], &[1000]] {
        let mut source = Source::new();
        for chunk in chunks(text.as_bytes(), sizes) {
            assert_eq!(source.push(chunk), []);
            let decoded = source.text();
            assert!(text.starts_with(decoded));
            assert_eq!(source.len_utf16(), decoded.encode_utf16().count());
            for (byte, _) in decoded.char_indices().rev().take(3) {
                assert_eq!(
                    source.utf16_offset(byte),
                    decoded[..byte].encode_utf16().count()
                );
            }
        }
        assert_eq!(source.finish(), []);
        assert_eq!(source.text(), text);
        for byte in (0..=text.len()).filter(|&byte| text.is_char_boundary(byte)) {
            let units = text[..byte].encode_utf16().count();
            assert_eq!(
                source.utf16_offset(byte),
                units,
                "byte {byte} with chunk sizes {sizes:?}"
            );
            assert_eq!(
                source.byte_offset(units),
                byte,
                "unit {units} with chunk sizes {sizes:?}"
            );
        }
        assert_eq!(source.byte_offset(source.len_utf16() + 10), text.len());
        assert_eq!(source.utf16_offset(text.len() + 10), source.len_utf16());
    }
}

#[test]
fn offsets_inside_a_scalar_count_all_its_utf16_units_after_an_ascii_prefix() {
    let mut source = Source::new();
    source.push(&[b'x'; 131]);
    for chunk in MIXED.as_bytes().chunks(23) {
        source.push(chunk);
    }
    source.finish();
    let mut units = 0;
    for (byte, scalar) in source.text().char_indices() {
        units += scalar.len_utf16();
        if scalar.len_utf16() == 2 {
            assert_eq!(source.byte_offset(units - 1), byte + scalar.len_utf8());
        }
        for end in byte + 1..=byte + scalar.len_utf8() {
            assert_eq!(source.utf16_offset(end), units);
        }
    }
}

#[test]
fn a_crlf_split_across_chunks_stays_one_line_ending() {
    let mut source = Source::new();
    source.push(b"one\r");
    assert_eq!(source.text(), "one");
    source.push(b"\ntwo\r");
    assert_eq!(source.text(), "one\r\ntwo");
    source.push(b"\r");
    assert_eq!(source.text(), "one\r\ntwo\r");
    source.push(b"");
    assert_eq!(source.text(), "one\r\ntwo\r");
    source.finish();
    assert_eq!(source.text(), "one\r\ntwo\r\r");
    assert_eq!(source.utf16_offset(source.text().len()), 10);
}

#[test]
fn malformed_input_reads_as_lossy_decoding_wherever_the_chunks_split_it() {
    let pieces: [&[u8]; 12] = [
        b"ok ",
        "\u{E9}".as_bytes(),
        "\u{1F600}".as_bytes(),
        b"\xF0\x9F\x98",
        b"\xE2\x82",
        b"\xC3",
        b"\x80",
        b"\xFF",
        b"\xED\xA0\x80",
        b"\xF4\x90\x80\x80",
        b"\r",
        b"\n",
    ];
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % u64::try_from(bound).unwrap()).unwrap()
    };
    for _ in 0..500 {
        let input: Vec<u8> = (0..next(30))
            .flat_map(|_| pieces[next(pieces.len())].iter().copied())
            .collect();
        let sizes: Vec<usize> = (0..4).map(|_| 1 + next(6)).collect();
        let mut source = Source::new();
        let mut replaced: Vec<Range<usize>> = Vec::new();
        let mut note = |ranges: Vec<Range<usize>>| {
            assert!(ranges.windows(2).all(|pair| pair[0].end < pair[1].start));
            for range in ranges {
                match replaced.last_mut() {
                    Some(last) if last.end == range.start => last.end = range.end,
                    _ => replaced.push(range),
                }
            }
        };
        for chunk in chunks(&input, &sizes) {
            note(source.push(chunk));
        }
        note(source.finish());
        let expected = String::from_utf8_lossy(&input);
        assert_eq!(
            source.text(),
            expected,
            "input {input:x?} in chunks of {sizes:?}"
        );
        assert_eq!(replaced, utf16_ranges_of_replacements(&expected));
        assert_eq!(source.len_utf16(), expected.encode_utf16().count());
    }
}

#[test]
fn an_unfinished_sequence_waits_for_its_last_bytes() {
    let mut source = Source::new();
    assert_eq!(source.push(b"a\xF0\x9F"), []);
    assert_eq!(source.text(), "a");
    assert_eq!(source.push(b"\x98"), []);
    assert_eq!(source.push(b"\x80b\xE2\x82"), []);
    assert_eq!(source.text(), "a\u{1F600}b");
    assert_eq!(source.finish(), vec![4..5]);
    assert_eq!(source.text(), "a\u{1F600}b\u{FFFD}");
}
