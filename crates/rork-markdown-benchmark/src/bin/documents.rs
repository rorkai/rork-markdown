//! Writes every shared document to `fixtures/documents`, replacing what the folder held.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use rork_markdown_benchmark::SHAPES;

fn main() -> ExitCode {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/documents");
    match write(&folder) {
        Ok(()) => {
            println!("Wrote {} files to fixtures/documents.", SHAPES.len());
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn write(folder: &Path) -> Result<(), String> {
    if folder.exists() {
        fs::remove_dir_all(folder)
            .map_err(|error| format!("Cannot remove {}: {error}", folder.display()))?;
    }
    fs::create_dir_all(folder)
        .map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    for shape in SHAPES {
        let path = folder.join(format!("{}.md", shape.name));
        fs::write(&path, shape.generate(1))
            .map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
    }
    Ok(())
}
