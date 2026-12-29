//! Values that shaping reads from a font again and again.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// The number of values that a font keeps of each kind, which take 2 KB.
///
/// A text in one alphabet uses fewer characters than this.
const COUNT: usize = 256;

/// The latest values by their keys, which every thread reads and adds without a lock.
///
/// Each key has one place, which it shares with the keys that are a multiple of [`COUNT`] apart. A
/// new value takes the place of the one before, so the memory stays the same for any text.
///
/// An entry holds the key plus 1 in its upper half and the value in its lower half, and 0 is an
/// empty place.
#[derive(Debug, Default)]
pub(crate) struct RecentValues(OnceLock<Box<[AtomicU64; COUNT]>>);

impl RecentValues {
    /// Returns the value of a key, from `find` if it is not among the latest ones.
    ///
    /// A key always has to give the same value.
    pub(crate) fn get(&self, key: u32, find: impl FnOnce() -> u32) -> u32 {
        let places = self
            .0
            .get_or_init(|| Box::new([const { AtomicU64::new(0) }; COUNT]));
        let place = &places[key as usize % COUNT];
        let entry = place.load(Ordering::Relaxed);
        let mark = u64::from(key) + 1;
        if entry >> u32::BITS == mark
            && let Ok(value) = u32::try_from(entry & u64::from(u32::MAX))
        {
            return value;
        }
        let value = find();
        place.store(mark << u32::BITS | u64::from(value), Ordering::Relaxed);
        value
    }
}

#[cfg(test)]
mod tests {
    use super::RecentValues;

    #[test]
    fn keys_that_share_a_place_have_their_own_values() {
        let values = RecentValues::default();
        for key in [0, 256, 0, 512, 1, 257, 0x10_FFFF, 0] {
            assert_eq!(values.get(key, || key + 7), key + 7);
        }
        assert_eq!(values.get(0, || u32::MAX), 7);
        assert_eq!(values.get(256, || u32::MAX), u32::MAX);
        assert_eq!(values.get(256, || 0), u32::MAX);
    }
}
