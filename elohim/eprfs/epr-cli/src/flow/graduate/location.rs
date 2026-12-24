//! The last four bytes of a printed Holochain hash: where on the DHT it lies, computed from the 32
//! bytes before them.
//!
//! They are checked wherever a hash is parsed, so that one hash has one spelling here. BLAKE2b is
//! written out for the one block this needs; no crate of this workspace offers it at 16 bytes.

/// RFC 7693's initial values.
const IV: [u64; 8] = [
    0x6a09_e667_f3bc_c908,
    0xbb67_ae85_84ca_a73b,
    0x3c6e_f372_fe94_f82b,
    0xa54f_f53a_5f1d_36f1,
    0x510e_527f_ade6_82d1,
    0x9b05_688c_2b3e_6c1f,
    0x1f83_d9ab_fb41_bd6b,
    0x5be0_cd19_137e_2179,
];

/// RFC 7693's message schedule. The last two of the twelve rounds repeat the first two.
const SIGMA: [[usize; 16]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
];

/// The four index quadruples of a round's columns, then of its diagonals.
const MIXES: [[usize; 4]; 8] = [
    [0, 4, 8, 12],
    [1, 5, 9, 13],
    [2, 6, 10, 14],
    [3, 7, 11, 15],
    [0, 5, 10, 15],
    [1, 6, 11, 12],
    [2, 7, 8, 13],
    [3, 4, 9, 14],
];

/// The location of the hash whose 32 bytes are `core`: its BLAKE2b-128 digest, folded to four bytes.
pub(super) fn of(core: &[u8; 32]) -> [u8; 4] {
    let digest = blake2b_128(core);
    let mut location = [0; 4];
    for (index, byte) in digest.into_iter().enumerate() {
        location[index % 4] ^= byte;
    }
    location
}

/// BLAKE2b with a 16-byte digest, no key and a message of 32 bytes, which is one block.
fn blake2b_128(message: &[u8; 32]) -> [u8; 16] {
    let mut block = [0u64; 16];
    for (word, bytes) in block.iter_mut().zip(message.as_chunks::<8>().0) {
        *word = u64::from_le_bytes(*bytes);
    }
    let mut state = IV;
    // The parameters: a digest of 16 bytes, no key, one lane, one level.
    state[0] ^= 0x0101_0010;

    let mut work = [0u64; 16];
    work[..8].copy_from_slice(&state);
    work[8..].copy_from_slice(&IV);
    // The bytes compressed so far, and that this is the last block.
    work[12] ^= 32;
    work[14] = !work[14];
    for round in 0..12 {
        let order = SIGMA[round % 10];
        for (index, [a, b, c, d]) in MIXES.into_iter().enumerate() {
            let (first, second) = (block[order[2 * index]], block[order[2 * index + 1]]);
            work[a] = work[a].wrapping_add(work[b]).wrapping_add(first);
            work[d] = (work[d] ^ work[a]).rotate_right(32);
            work[c] = work[c].wrapping_add(work[d]);
            work[b] = (work[b] ^ work[c]).rotate_right(24);
            work[a] = work[a].wrapping_add(work[b]).wrapping_add(second);
            work[d] = (work[d] ^ work[a]).rotate_right(16);
            work[c] = work[c].wrapping_add(work[d]);
            work[b] = (work[b] ^ work[c]).rotate_right(63);
        }
    }

    let mut digest = [0; 16];
    for (index, bytes) in digest.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let word = state[index] ^ work[index] ^ work[index + 8];
        *bytes = word.to_le_bytes();
    }
    digest
}
