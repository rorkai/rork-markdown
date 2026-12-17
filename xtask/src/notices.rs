//! Writes the part of `NOTICE` that holds the license files of the crates that the C library
//! compiles in, as `make notices` does.
//!
//! The crates come from `cargo tree`, which resolves features for the C library's crate alone, as
//! its release build does, and leaves out procedural macros, which run only while the library
//! compiles. It lists the crates of every target, so a crate that only another platform needs
//! still gets a notice. Each crate's license files come from its source in Cargo's registry, where
//! `cargo tree` unpacks every crate it lists.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The crate that builds the C library, whose dependencies ship inside the library.
const LIBRARY_CRATE: &str = "rork-markdown-ffi";

/// The start of the first line of the entry for the Rust standard library, which the release of
/// Rust follows. The entry is written by hand, because the toolchain installs no Cargo package for
/// the standard library that the generator could read.
const STANDARD_LIBRARY: &str = "The Rust standard library ";

/// The line between two entries of `NOTICE`.
const SEPARATOR: &str =
    "------------------------------------------------------------------------------";

/// The first lines of the part that this module writes. Everything in `NOTICE` before them is
/// written by hand and kept as it is.
const HEADING: &str = "\
Rust crates from crates.io

The C library compiles in the crates below, at the versions that Cargo.lock
pins. Each license text follows the crates whose license file holds it. make
notices writes this part of the file, so change xtask/src/notices.rs instead
of editing it.
";

/// A crate from a registry that the C library compiles in.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Package {
    name: String,
    version: String,
}

/// A license file of a crate, with the text it holds.
struct LicenseFile {
    name: String,
    version: String,
    file: String,
    text: String,
}

/// Returns `current`, the text of `NOTICE`, with its generated part replaced by the license files
/// of the crates that the C library compiles in, or a message that says what could not be read.
///
/// It also returns a message when the entry for the Rust standard library names another release
/// than the `rustc` that runs in `workspace`, so a new toolchain cannot land before someone checks
/// that entry.
///
/// `cargo` is the Cargo binary to run in `workspace`, and `registry` is the directory that holds
/// Cargo's unpacked crate sources, `$CARGO_HOME/registry/src`.
pub fn notice(
    current: &str,
    cargo: &str,
    workspace: &Path,
    registry: &Path,
) -> Result<String, String> {
    let release = rust_release(workspace)?;
    if !current.contains(&format!("\n{STANDARD_LIBRARY}{release}\n")) {
        return Err(format!(
            "NOTICE describes the standard library of another release than Rust {release}. Check \
             which crates of the standard library the symbols of each XCFramework slice name, then \
             update the entry and its release."
        ));
    }
    let tree = Command::new(cargo)
        .current_dir(workspace)
        .args([
            "tree",
            "--quiet",
            "--locked",
            "--color",
            "never",
            "--package",
            LIBRARY_CRATE,
            "--target",
            "all",
            "--edges",
            "normal,no-proc-macro",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .output()
        .map_err(|error| format!("{cargo} tree cannot run: {error}"))?;
    if !tree.status.success() {
        return Err(format!(
            "{cargo} tree failed: {}",
            String::from_utf8_lossy(&tree.stderr).trim()
        ));
    }
    let tree = String::from_utf8(tree.stdout)
        .map_err(|error| format!("{cargo} tree printed text that is not UTF-8: {error}"))?;
    let mut files = Vec::new();
    for package in packages(&tree, workspace)? {
        let directory = source(registry, &package)?;
        files.extend(license_files(&package, &directory)?);
    }
    Ok(render(current, &files))
}

/// Returns the release of the `rustc` that runs in `workspace`, such as `1.100.1`.
fn rust_release(workspace: &Path) -> Result<String, String> {
    let output = Command::new("rustc")
        .current_dir(workspace)
        .arg("--version")
        .output()
        .map_err(|error| format!("rustc cannot run: {error}"))?;
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .nth(1)
        .filter(|_| output.status.success())
        .map(str::to_owned)
        .ok_or_else(|| "rustc --version printed no release".to_owned())
}

/// Returns the crates from a registry that `cargo tree` printed, one `{p}` per line, sorted by name
/// and version and without repeats. Crates inside the workspace are skipped, because `LICENSE`
/// covers them.
fn packages(tree: &str, workspace: &Path) -> Result<Vec<Package>, String> {
    let mut packages = Vec::new();
    for line in tree.lines().filter(|line| !line.is_empty()) {
        let line = line.strip_suffix(" (*)").unwrap_or(line);
        let (package, source) = match line.split_once(" (") {
            Some((package, source)) => (package, source.strip_suffix(')')),
            None => (line, None),
        };
        let (name, version) = package
            .split_once(" v")
            .ok_or_else(|| format!("cargo tree printed a line without a version: {line}"))?;
        if let Some(source) = source {
            let source = fs::canonicalize(source).unwrap_or_else(|_| PathBuf::from(source));
            if source.starts_with(workspace) {
                continue;
            }
            return Err(format!(
                "{name} {version} comes from {}, and only crates from a registry can be read \
                 for their license files",
                source.display()
            ));
        }
        packages.push(Package {
            name: name.to_owned(),
            version: version.to_owned(),
        });
    }
    packages.sort();
    packages.dedup();
    Ok(packages)
}

/// Returns the directory that holds the unpacked source of `package`.
fn source(registry: &Path, package: &Package) -> Result<PathBuf, String> {
    let directory_name = format!("{}-{}", package.name, package.version);
    let mut indexes: Vec<PathBuf> = fs::read_dir(registry)
        .map_err(|error| format!("{} cannot be read: {error}", registry.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    indexes.sort();
    indexes
        .into_iter()
        .map(|index| index.join(&directory_name))
        .find(|directory| directory.join("Cargo.toml").is_file())
        .ok_or_else(|| {
            format!(
                "{} {} has no source in {}",
                package.name,
                package.version,
                registry.display()
            )
        })
}

/// Returns the license files at the root of a crate's source, in order of their names, or a
/// message when the crate has none, because then its notice cannot be reproduced.
fn license_files(package: &Package, directory: &Path) -> Result<Vec<LicenseFile>, String> {
    let label = format!("{} {}", package.name, package.version);
    let mut files = Vec::new();
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("{} cannot be read: {error}", directory.display()))?
    {
        let path = entry
            .map_err(|error| format!("{} cannot be read: {error}", directory.display()))?
            .path();
        let Some(file) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !path.is_file() || !is_license_file(file) {
            continue;
        }
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("{} cannot be read as UTF-8 text: {error}", path.display()))?;
        files.push(LicenseFile {
            name: package.name.clone(),
            version: package.version.clone(),
            file: file.to_owned(),
            text: normalized(&text),
        });
    }
    if files.is_empty() {
        return Err(format!(
            "{label} has no license file in {}, so NOTICE cannot hold its notice",
            directory.display()
        ));
    }
    files.sort_by(|left, right| left.file.cmp(&right.file));
    Ok(files)
}

/// Returns whether a file name is one that crates use for a license, a copyright notice or the
/// `NOTICE` file that the Apache License 2.0 asks redistributors to keep.
fn is_license_file(file: &str) -> bool {
    let upper = file.to_ascii_uppercase();
    ["LICENSE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"]
        .iter()
        .any(|prefix| upper.starts_with(prefix))
}

/// Returns a license text with Unix line endings, without trailing spaces and without blank lines
/// at its start and end.
fn normalized(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_matches('\n').to_owned()
}

/// Returns `current` with everything from the generated part on replaced by `files`. Files whose
/// texts differ only in whitespace share one copy of the text, which comes from the first of them.
fn render(current: &str, files: &[LicenseFile]) -> String {
    let start = format!("\n{SEPARATOR}\n\n{HEADING}");
    let head = match current.find(&start) {
        Some(end) => current[..end].to_owned(),
        None => format!("{}\n", current.trim_end()),
    };
    let mut texts: BTreeMap<String, Vec<&LicenseFile>> = BTreeMap::new();
    for file in files {
        let key = file.text.split_whitespace().collect::<Vec<_>>().join(" ");
        texts.entry(key).or_default().push(file);
    }
    let mut groups: Vec<Vec<&LicenseFile>> = texts.into_values().collect();
    groups.sort_by(|left, right| {
        let key = |file: &LicenseFile| (file.name.clone(), file.version.clone(), file.file.clone());
        key(left[0]).cmp(&key(right[0]))
    });
    let mut output = head + &start;
    for group in groups {
        let _ = write!(output, "\n{SEPARATOR}\n\n");
        for file in &group {
            let LicenseFile {
                name,
                version,
                file,
                ..
            } = file;
            let _ = writeln!(
                output,
                "{name} {version} ({file}), https://crates.io/crates/{name}/{version}"
            );
        }
        let _ = writeln!(output, "\n{}", group[0].text);
    }
    output
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{LicenseFile, Package, normalized, packages, render};

    fn file(package: &str, file: &str, text: &str) -> LicenseFile {
        let (name, version) = package.split_once(' ').unwrap();
        LicenseFile {
            name: name.to_owned(),
            version: version.to_owned(),
            file: file.to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn keeps_registry_crates_once_and_skips_the_workspace() {
        let tree = "rork-markdown-ffi v0.1.0 (/work/crates/rork-markdown-ffi)\nsmallvec v1.16.6\nyoke v0.8.4\nsmallvec v1.16.6 (*)\n";
        assert_eq!(
            packages(tree, Path::new("/work")).unwrap(),
            [
                Package {
                    name: "smallvec".to_owned(),
                    version: "1.16.6".to_owned()
                },
                Package {
                    name: "yoke".to_owned(),
                    version: "0.8.4".to_owned()
                },
            ]
        );
        assert!(packages("other v1.0.0 (/elsewhere/other)\n", Path::new("/work")).is_err());
    }

    #[test]
    fn writes_each_text_once_after_the_crates_that_ship_it() {
        let files = [
            file("b 1.0.0", "LICENSE", "Copyright B\n\nSame terms."),
            file("a 2.0.0", "LICENSE-MIT", "Copyright A\n\nSame terms."),
            file("c 0.1.0", "LICENSE", "Copyright B\n  Same   terms."),
        ];
        let notice = "Project\n\nHand-written entry.\n";
        let written = render(notice, &files);
        let expected_end = "\n------------------------------------------------------------------------------\n\na 2.0.0 (LICENSE-MIT), https://crates.io/crates/a/2.0.0\n\nCopyright A\n\nSame terms.\n\n------------------------------------------------------------------------------\n\nb 1.0.0 (LICENSE), https://crates.io/crates/b/1.0.0\nc 0.1.0 (LICENSE), https://crates.io/crates/c/0.1.0\n\nCopyright B\n\nSame terms.\n";
        assert!(written.starts_with("Project\n\nHand-written entry.\n\n----"));
        assert!(written.ends_with(expected_end));
        assert_eq!(render(&written, &files), written);
        assert_eq!(render(&written, &files[..1]).matches("a 2.0.0").count(), 0);
    }

    #[test]
    fn trims_line_ends_and_outer_blank_lines() {
        assert_eq!(
            normalized("\r\n  Title  \r\n\r\nBody\t\n\n"),
            "  Title\n\nBody"
        );
    }
}
