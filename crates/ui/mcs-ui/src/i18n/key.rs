//! What a translation belongs to: a hash of its English text. The build script (build.rs) includes
//! this file too, so both always make the same one. Nothing hashes while MCS runs.

/// FNV-1a, 64 bits, of the context, a separator no text has, and the English text.
pub const fn key(context: &str, text: &str) -> u64 {
    more(more(more(0xcbf2_9ce4_8422_2325, context.as_bytes()), &[4]), text.as_bytes())
}

#[allow(clippy::indexing_slicing)] // `const`: no iterators, and `i` is below the length
const fn more(mut hash: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        hash = (hash ^ bytes[i] as u64).wrapping_mul(0x100_0000_01b3);
        i += 1;
    }
    hash
}
