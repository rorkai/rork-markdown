//! Counts the bytes that the parser's buffers reserve on the heap.

use crate::document::Block;

/// Returns the bytes that the buffer of a vector reserves, without what its items own.
pub fn reserved<T>(items: &Vec<T>) -> usize {
    items.capacity() * size_of::<T>()
}

/// Returns the bytes that a list of blocks reserves, with the records of each block.
pub fn blocks(blocks: &Vec<Block>) -> usize {
    reserved(blocks)
        + blocks
            .iter()
            .map(|block| reserved(&block.records))
            .sum::<usize>()
}
