//! Checks that the committed documents match what the generator writes.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use rork_markdown_benchmark::SHAPES;

#[test]
fn the_committed_documents_match_the_generator() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/documents");
    let committed: BTreeSet<String> = fs::read_dir(&folder)
        .expect("fixtures/documents is readable")
        .map(|file| {
            let file = file.expect("a document is readable");
            file.file_name().to_string_lossy().into_owned()
        })
        .collect();
    let expected: BTreeSet<String> = SHAPES
        .iter()
        .map(|shape| format!("{}.md", shape.name))
        .collect();
    assert_eq!(
        committed, expected,
        "fixtures/documents holds other files than the shapes. Run make documents."
    );
    for shape in SHAPES {
        let name = format!("{}.md", shape.name);
        let text = fs::read_to_string(folder.join(&name)).expect("the document exists");
        assert!(
            text == shape.generate(1),
            "fixtures/documents/{name} differs from its generator. Run make documents."
        );
    }
}
