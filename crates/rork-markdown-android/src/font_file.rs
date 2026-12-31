//! The font files of the system and the fonts in memory, which the layout reads in place.

use std::ffi::c_int;
use std::fs::File;
use std::ops::Range;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::Arc;
use std::{ptr, slice};

use read_fonts::tables::os2::{Os2, SelectionFlags};
use read_fonts::{FontRef, TableProvider, types::Tag};
use rork_markdown_layout::font::{Font, TableData};

use crate::jni::KeptBuffer;
use crate::ndk;

/// Returns the font at `index` in a file, or `None` when the file holds no such font.
///
/// The font keeps the file in memory for as long as it lives.
pub fn font(file: &Arc<FontFile>, index: u32) -> Option<Font> {
    let file = Arc::clone(file);
    let tables = tables((*file).as_ref(), index)?;
    let line = line_table((*file).as_ref(), index);
    let table = move |tag: [u8; 4]| {
        if let (b"hhea", Some(line)) = (&tag, &line) {
            return Some(TableData::from_owner(line.clone()));
        }
        let (_, range) = tables.iter().find(|(table, _)| *table == tag)?;
        Some(TableData::from_owner(Table {
            file: Arc::clone(&file),
            range: range.clone(),
        }))
    };
    Font::from_tables(table).ok()
}

/// Returns the `hhea` table of a font with the heights that Android gives to its lines, or `None`
/// for a font without one.
///
/// Android leaves out the gap that a font asks for between its lines. It takes the heights from the
/// `OS/2` table when the font says so there (Android 14 and 16, 2026-12-30).
fn line_table(file: &[u8], index: u32) -> Option<Vec<u8>> {
    let font = FontRef::from_index(file, index).ok()?;
    let mut table = font.table_data(Tag::new(b"hhea"))?.as_bytes().to_vec();
    let os2 = font.os2().ok();
    let asks = |os2: &Os2<'_>| {
        os2.fs_selection()
            .contains(SelectionFlags::USE_TYPO_METRICS)
    };
    if let Some(os2) = os2.filter(asks) {
        table
            .get_mut(4..6)?
            .copy_from_slice(&os2.s_typo_ascender().to_be_bytes());
        table
            .get_mut(6..8)?
            .copy_from_slice(&os2.s_typo_descender().to_be_bytes());
    }
    table.get_mut(8..10)?.fill(0);
    Some(table)
}

/// Returns the tag and the bytes of each table that lies inside the file.
fn tables(file: &[u8], index: u32) -> Option<Vec<([u8; 4], Range<usize>)>> {
    let font = FontRef::from_index(file, index).ok()?;
    let tables = font.table_directory().table_records().iter();
    let ranges = tables.filter_map(|table| {
        let start = usize::try_from(table.offset()).ok()?;
        let end = start.checked_add(usize::try_from(table.length()).ok()?)?;
        let tag: Tag = table.tag();
        (end <= file.len()).then_some((tag.to_be_bytes(), start..end))
    });
    Some(ranges.collect())
}

/// One table of a file.
struct Table {
    file: Arc<FontFile>,
    range: Range<usize>,
}

impl AsRef<[u8]> for Table {
    fn as_ref(&self) -> &[u8] {
        (*self.file)
            .as_ref()
            .get(self.range.clone())
            .unwrap_or_default()
    }
}

/// The bytes of a font file.
pub enum FontFile {
    /// A file of the system.
    Mapped(MappedFile),
    /// The bytes of a font that Kotlin has in memory.
    Kept(KeptBuffer),
}

impl AsRef<[u8]> for FontFile {
    fn as_ref(&self) -> &[u8] {
        match self {
            Self::Mapped(file) => file.as_ref(),
            Self::Kept(buffer) => buffer.as_ref(),
        }
    }
}

/// A font file in memory, which the system reads and drops page by page.
///
/// The files of the system never change while an app runs. They lie on a partition that is mounted
/// for reading only, and an updated font is a new file.
pub struct MappedFile {
    start: *mut u8,
    length: usize,
}

// SAFETY: Nothing changes the bytes, so every thread may read them.
unsafe impl Send for MappedFile {}
// SAFETY: As above.
unsafe impl Sync for MappedFile {}

impl MappedFile {
    /// Maps a file, or returns `None` when the system cannot open or map it.
    pub fn open(path: &Path) -> Option<Self> {
        let (start, length) = map(path, ndk::PROT_READ)?;
        Some(Self { start, length })
    }
}

/// Maps a file of the system for changes that only this process sees, or returns `None` when the
/// system cannot open or map it.
///
/// The bytes stay until the process ends. The system copies a page at the first change in it, so
/// the rest of a large font takes no memory of its own.
pub fn changeable(path: &Path) -> Option<&'static mut [u8]> {
    let (start, length) = map(path, ndk::PROT_READ | ndk::PROT_WRITE)?;
    // SAFETY: The new mapping holds `length` bytes, which nothing else uses and nothing unmaps.
    Some(unsafe { slice::from_raw_parts_mut(start, length) })
}

/// Returns the address and the length of a new mapping of a whole file.
fn map(path: &Path, protection: c_int) -> Option<(*mut u8, usize)> {
    let file = File::open(path).ok()?;
    let length = usize::try_from(file.metadata().ok()?.len()).ok()?;
    // SAFETY: The file is open, and the system picks an address that nothing else uses. The mapping
    // stays valid after the file is closed.
    let start = unsafe {
        let descriptor = file.as_raw_fd();
        ndk::mmap(
            ptr::null_mut(),
            length,
            protection,
            ndk::MAP_PRIVATE,
            descriptor,
            0,
        )
    };
    (start != ndk::MAP_FAILED).then_some((start.cast(), length))
}

impl AsRef<[u8]> for MappedFile {
    fn as_ref(&self) -> &[u8] {
        // SAFETY: The mapping holds `length` bytes, which stay the same until it is dropped.
        unsafe { slice::from_raw_parts(self.start, self.length) }
    }
}

impl Drop for MappedFile {
    fn drop(&mut self) {
        // SAFETY: `open` mapped the bytes, and nothing borrows them any more.
        unsafe {
            ndk::munmap(self.start.cast(), self.length);
        }
    }
}
