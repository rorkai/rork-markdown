//! Writes every fixture case to `fixtures/patches`, replacing what the folder held.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/patches");
    match write(&folder) {
        Ok(count) => {
            println!("Wrote {count} files to fixtures/patches.");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn write(folder: &Path) -> Result<usize, String> {
    let files = rork_markdown_oracle::fixture_files()?;
    if folder.exists() {
        fs::remove_dir_all(folder)
            .map_err(|error| format!("Cannot remove {}: {error}", folder.display()))?;
    }
    for file in &files {
        let path = folder.join(&file.path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Cannot create {}: {error}", parent.display()))?;
        }
        fs::write(&path, &file.bytes)
            .map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
    }
    Ok(files.len())
}
