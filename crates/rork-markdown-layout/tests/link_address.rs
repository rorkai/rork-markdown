//! Checks what the reader sees of the address of a link.

use std::fs;
use std::path::Path;

use rork_markdown_layout::link_address::shown_address;

const LONG_HOST: &str = "login.example.com.accounts.example.net";

/// Returns what shows of an address, without the isolate that every text has around it.
fn shown(address: &str) -> String {
    let shown = shown_address(address);
    assert!(shown.starts_with('\u{2066}') && shown.ends_with('\u{2069}'));
    let mut characters = shown.chars();
    characters.next();
    characters.next_back();
    characters.collect()
}

fn check(cases: &[(&str, &str)]) {
    for &(address, text) in cases {
        assert_eq!(shown(address), text, "{address:?}");
    }
}

/// The tests of Android and iOS read the same addresses. Those of iOS go through the `URL` of the
/// system first, which has a column of its own.
#[test]
fn shows_the_addresses_that_every_platform_checks() {
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/link-addresses/shown.tsv");
    let rows = fs::read_to_string(file).expect("fixtures/link-addresses/shown.tsv is readable");
    for row in rows.lines().skip(1) {
        let columns: Vec<&str> = row.split('\t').collect();
        let [address, text, _] = columns[..] else {
            panic!("{row:?} does not have three columns.");
        };
        let shown = shown(address).replace(['\u{2066}', '\u{2069}'], "");
        assert_eq!(shown, text, "{address:?}");
    }
}

#[test]
fn shows_a_short_address_as_it_is() {
    for address in [
        "https://example.com/a?b=c#d",
        "https://example.com:8080/a",
        "https://[::1]:8080/a",
        "https://example.net/@example.com",
        "https://example.net?@example.com",
    ] {
        assert_eq!(shown(address), address);
    }
}

#[test]
fn leaves_out_the_user_before_the_host() {
    check(&[
        ("https://example.com@example.net/a", "https://example.net/a"),
        ("https://me:example.com@example.net", "https://example.net"),
        ("https://a@example.com@example.net", "https://example.net"),
        ("app://example.com@example.net/a", "app://example.net/a"),
        ("//example.com@example.net/a", "//example.net/a"),
    ]);
}

#[test]
fn reads_backslashes_and_spaces_as_a_browser_does() {
    check(&[
        (
            "https://example.net\\@example.com",
            "https://example.net/@example.com",
        ),
        ("https://example.net\\a?b\\c", "https://example.net/a?b\\c"),
        ("https:\\\\example.net/a", "https://example.net/a"),
        ("https:example.net", "https://example.net"),
        ("https:///example.net", "https://example.net"),
        (
            "app://example.net\\@example.com",
            "app://example.net\\@example.com",
        ),
        ("/\\example.net\\a", "//example.net/a"),
        (" https://exam\tple.\nnet/a ", "https://example.net/a"),
    ]);
}

#[test]
fn shows_an_address_without_a_host_as_it_is() {
    let cases = [
        "mailto:me@example.com",
        "tel:+15550100",
        "notes/today.md",
        "#top",
        "https://",
        "file:///a/b",
        "",
        "1:2",
    ];
    for address in cases {
        assert_eq!(shown(address), address);
    }
}

#[test]
fn a_long_address_keeps_its_host() {
    let path = "a".repeat(200);
    let host = format!("{}example.net", "sub.".repeat(20));
    let longest = format!("{}example.net", "sub.".repeat(60));
    let end = &longest[longest.len() - 120..];
    let cases = [
        (
            format!("https://example.com/{path}"),
            format!("https://example.com/{}…", &path[..40]),
        ),
        (
            format!("https://{path}@{LONG_HOST}/a"),
            format!("https://{LONG_HOST}/a"),
        ),
        (format!("https://{host}/a"), format!("https://{host}…")),
        (format!("https://{host}"), format!("https://{host}")),
        (format!("https://{longest}"), format!("…{end}")),
        (format!("https://{longest}/a"), format!("…{end}…")),
        (
            format!("https://example.net:{}443", "0".repeat(99)),
            format!("https://example.net:{}…", "0".repeat(40)),
        ),
        (
            format!("{path}://{LONG_HOST}/a"),
            format!("{}…://{LONG_HOST}…", &path[..20]),
        ),
        (
            format!("//{path}@{LONG_HOST}/a"),
            format!("//{LONG_HOST}/a"),
        ),
        (format!("mailto:{path}"), format!("mailto:{}…", &path[..53])),
    ];
    for (address, text) in cases {
        assert_eq!(shown(&address), text, "{address}");
    }
}

#[test]
fn an_address_is_never_cut_inside_a_cluster() {
    let accent = "e\u{301}";
    let address = format!("https://example.com/{}", accent.repeat(30));
    assert_eq!(
        shown(&address),
        format!("https://example.com/{}…", accent.repeat(20))
    );
    let host = format!("a{}", accent.repeat(60));
    let text = format!("…\u{2066}{}\u{2069}", accent.repeat(60));
    assert_eq!(shown(&format!("https://{host}")), text);
}

#[test]
fn a_host_in_arabic_stays_before_the_path() {
    check(&[
        (
            "https://مثال.إختبار/123",
            "https://\u{2066}مثال.إختبار\u{2069}/123",
        ),
        (
            "https://example.com@مثال.إختبار:80",
            "https://\u{2066}مثال.إختبار\u{2069}:80",
        ),
        ("https://example.com/مثال", "https://example.com/مثال"),
    ]);
}

#[test]
fn characters_that_turn_the_text_around_show_as_bytes() {
    check(&[
        (
            "https://example.com/\u{202E}gpj.a",
            "https://example.com/%E2%80%AEgpj.a",
        ),
        (
            "https://example.com/\u{2069}\u{61C}a",
            "https://example.com/%E2%81%A9%D8%9Ca",
        ),
        (
            "https://example.com/\u{2028}a\u{7F}",
            "https://example.com/%E2%80%A8a%7F",
        ),
    ]);
}
