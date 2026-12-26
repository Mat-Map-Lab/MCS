//! The CRC-32 the bootloader reports for its flash (GET_CRC): the reflected polynomial
//! 0xEDB88320 with a starting value of 0 and no final XOR. This is not zlib's CRC-32, which
//! starts at and ends with 0xFFFFFFFF. Sources: PX4-Bootloader `bl.c` (`crc32` with seed 0),
//! ArduPilot `Tools/scripts/uploader.py` (`firmware.crc32`, `state = 0`).

const fn table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    let mut left = t.as_mut_slice();
    while let [slot, after @ ..] = left {
        let mut c = i;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        *slot = c;
        left = after;
        i += 1;
    }
    t
}

static TABLE: [u32; 256] = table();

/// Continues `state` over `bytes`.
pub fn update(state: u32, bytes: &[u8]) -> u32 {
    over(state, bytes.iter().copied())
}

fn over(state: u32, bytes: impl Iterator<Item = u8>) -> u32 {
    bytes.fold(state, |state, b| {
        let [low, ..] = state.to_le_bytes();
        // The table has an entry for every byte.
        TABLE.get(usize::from(low ^ b)).copied().unwrap_or_default() ^ (state >> 8)
    })
}

/// What the bootloader reports after `image` was written: the CRC over the whole flash area of
/// `flash_size` bytes, the image followed by erased flash (0xFF).
pub fn flash_crc(image: &[u8], flash_size: usize) -> u32 {
    let erased = std::iter::repeat_n(0xFF, flash_size.saturating_sub(image.len()));
    over(update(0, image), erased)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bit by bit, from the definition, to check the table.
    fn reference(data: &[u8]) -> u32 {
        let mut c = 0u32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        c
    }

    #[test]
    fn table_matches_the_definition() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 + 3) as u8).collect();
        assert_eq!(update(0, &data), reference(&data));
        assert_eq!(update(0, &[]), 0);
        // Seed 0, no final XOR: differs from zlib's CRC-32 of "123456789" (0xCBF43926).
        assert_ne!(update(0, b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn flash_crc_pads_with_erased_flash() {
        let image = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let mut full = image.to_vec();
        full.resize(1000, 0xFF);
        assert_eq!(flash_crc(&image, 1000), reference(&full));
        assert_eq!(flash_crc(&image, 8), reference(&image));
    }
}
