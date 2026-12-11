//! Checks that the committed fixtures match the cases that the crate builds and replay as written.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/patches")
}

fn committed_files(root: &Path) -> io::Result<BTreeSet<String>> {
    let mut files = BTreeSet::new();
    for case in fs::read_dir(root)? {
        for file in fs::read_dir(case?.path())? {
            let file = file?.path();
            let relative = file.strip_prefix(root).map_err(io::Error::other)?;
            files.insert(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(files)
}

#[test]
fn the_committed_fixtures_match_the_generated_cases() {
    let generated = rork_markdown_oracle::fixture_files().expect("every case gives its outcomes");
    let root = folder();
    let expected: BTreeSet<String> = generated.iter().map(|file| file.path.clone()).collect();
    assert_eq!(
        committed_files(&root).expect("fixtures/patches is readable"),
        expected,
        "fixtures/patches holds other files than the cases. Run make fixtures."
    );
    for file in &generated {
        let committed = fs::read(root.join(&file.path)).expect("the fixture file exists");
        assert!(
            committed == file.bytes,
            "{} differs from its case. Run make fixtures.",
            file.path
        );
    }
}

#[test]
fn every_committed_case_replays_into_its_transcript() {
    let root = folder();
    let mut cases = 0;
    for case in fs::read_dir(&root).expect("fixtures/patches is readable") {
        let case = case.expect("a fixture case is readable").path();
        let input = fs::read_to_string(case.join("input.txt")).expect("the case has input.txt");
        let expected =
            fs::read_to_string(case.join("expected.txt")).expect("the case has expected.txt");
        let transcript =
            rork_markdown_oracle::replay(&input, |name| fs::read(case.join(name)).ok())
                .expect("every step of the case can be read");
        assert_eq!(
            transcript,
            expected,
            "{} replays differently",
            case.display()
        );
        cases += 1;
    }
    assert!(cases > 0, "fixtures/patches holds no cases");
}
