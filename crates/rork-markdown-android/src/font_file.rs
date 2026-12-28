//! The font files of the system and the math font, which the layout reads in place.

use std::fs::File;
use std::ops::Range;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::Arc;
use std::{ptr, slice};

use read_fonts::{FontRef, types::Tag};
use rork_markdown_layout::font::{Font, TableData};

use crate::ndk;

/// Returns the font at `index` in a file, or `None` when the file holds no such font.
///
/// The font keeps the file in memory for as long as it lives.
pub fn font<File>(file: &Arc<File>, index: u32) -> Option<Font>
where
    File: AsRef<[u8]> + Send + Sync + 'static,
{
    let file = Arc::clone(file);
    let tables = tables((*file).as_ref(), index)?;
    let table = move |tag: [u8; 4]| {
        let (_, range) = tables.iter().find(|(table, _)| *table == tag)?;
        Some(TableData::from_owner(Table {
            file: Arc::clone(&file),
            range: range.clone(),
        }))
    };
    Font::from_tables(table).ok()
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
struct Table<File> {
    file: Arc<File>,
    range: Range<usize>,
}

impl<File: AsRef<[u8]>> AsRef<[u8]> for Table<File> {
    fn as_ref(&self) -> &[u8] {
        (*self.file)
            .as_ref()
            .get(self.range.clone())
            .unwrap_or_default()
    }
}

/// A font file in memory, which the system reads and drops page by page.
///
/// The files of the system never change while an app runs. They lie on a partition that is mounted
/// for reading only, and an updated font is a new file.
pub struct MappedFile {
    start: *const u8,
    length: usize,
}

// SAFETY: Nothing changes the bytes, so every thread may read them.
unsafe impl Send for MappedFile {}
// SAFETY: As above.
unsafe impl Sync for MappedFile {}

impl MappedFile {
    /// Maps a file, or returns `None` when the system cannot open or map it.
    pub fn open(path: &Path) -> Option<Self> {
        let file = File::open(path).ok()?;
        let length = usize::try_from(file.metadata().ok()?.len()).ok()?;
        // SAFETY: The file is open, and the system picks an address that nothing else uses. The
        // mapping stays valid after the file is closed.
        let start = unsafe {
            let descriptor = file.as_raw_fd();
            ndk::mmap(
                ptr::null_mut(),
                length,
                ndk::PROT_READ,
                ndk::MAP_PRIVATE,
                descriptor,
                0,
            )
        };
        if start == ndk::MAP_FAILED {
            return None;
        }
        Some(Self {
            start: start.cast(),
            length,
        })
    }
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
            ndk::munmap(self.start.cast_mut().cast(), self.length);
        }
    }
}
