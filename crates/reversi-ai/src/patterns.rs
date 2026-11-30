use alloc::vec;
use alloc::vec::Vec;
#[cfg(feature = "std")]
use std::sync::OnceLock;

use crate::bitboard::BitboardState;
use crate::eval::{phase_blend, Evaluator, MAX_HEURISTIC_SCORE, NUM_PHASES};

/// Number of pattern instances extracted per board position:
/// - 4 Edge8 + 4 Row2 + 4 Row3 + 4 Row4 = 16 line patterns
/// - 2 Diag8 + 4 Diag7 + 4 Diag6 + 4 Diag5 + 4 Diag4 = 18 diagonal patterns
/// - 4 Corner3x3 = 4 corner block patterns
/// Total = 38 overlapping pattern lookups.
pub const NUM_PATTERN_INSTANCES: usize = 38;

/// Number of global scalar features combined with patterns (mobility, parity).
pub const NUM_SCALARS: usize = 2;

const POW3_4: usize = 81;
const POW3_5: usize = 243;
const POW3_6: usize = 729;
const POW3_7: usize = 2_187;
const POW3_8: usize = 6_561;
const POW3_9: usize = 19_683;

// Offsets of each pattern family inside a single phase's flat weight table.
pub const OFF_EDGE8: usize = 0;
pub const OFF_ROW2: usize = OFF_EDGE8 + POW3_8;
pub const OFF_ROW3: usize = OFF_ROW2 + POW3_8;
pub const OFF_ROW4: usize = OFF_ROW3 + POW3_8;
pub const OFF_DIAG8: usize = OFF_ROW4 + POW3_8;
pub const OFF_DIAG7: usize = OFF_DIAG8 + POW3_8;
pub const OFF_DIAG6: usize = OFF_DIAG7 + POW3_7;
pub const OFF_DIAG5: usize = OFF_DIAG6 + POW3_6;
pub const OFF_DIAG4: usize = OFF_DIAG5 + POW3_5;
pub const OFF_CORNER3X3: usize = OFF_DIAG4 + POW3_4;

/// Total pattern entries per phase (`55,727`).
pub const PHASE_PATTERN_LEN: usize = OFF_CORNER3X3 + POW3_9;

/// Metadata for each of the 10 pattern families (offset, number of trits, is_corner_3x3).
pub const FAMILY_SPECS: [(usize, usize, bool); 10] = [
    (OFF_EDGE8, 8, false),
    (OFF_ROW2, 8, false),
    (OFF_ROW3, 8, false),
    (OFF_ROW4, 8, false),
    (OFF_DIAG8, 8, false),
    (OFF_DIAG7, 7, false),
    (OFF_DIAG6, 6, false),
    (OFF_DIAG5, 5, false),
    (OFF_DIAG4, 4, false),
    (OFF_CORNER3X3, 9, true),
];

/// Binary file magic header (`"RVPT"`, version 1).
const MAGIC: &[u8; 8] = b"RVPT\x01\x00\x00\x00";

/// Precomputed table mapping an 8-bit mask to its base-3 encoding:
/// `BYTE_TO_BASE3[b] = sum_{i=0..8} ((b >> i) & 1) * 3^i`.
/// For disjoint `(me_bits, opp_bits)`, `BYTE_TO_BASE3[me] + 2 * BYTE_TO_BASE3[opp]`
/// encodes `empty=0, me=1, opp=2` in 2 table reads.
const BYTE_TO_BASE3: [u16; 256] = {
    let mut table = [0u16; 256];
    let mut b = 0usize;
    while b < 256 {
        let mut val = 0u16;
        let mut p = 1u16;
        let mut bit = 0usize;
        while bit < 8 {
            if ((b >> bit) & 1) != 0 {
                val += p;
            }
            p *= 3;
            bit += 1;
        }
        table[b] = val;
        b += 1;
    }
    table
};

/// Reverses the low 3 bits (`0..8`) for horizontally mirrored 3×3 corners.
const REV3: [usize; 8] = [0, 4, 2, 6, 1, 5, 3, 7];

/// Magic multiplier collapsing any diagonal (where every bit is in a distinct column)
/// into the top byte (`>> 56`) with zero carry collisions.
const FILE_A_MULT: u64 = 0x0101_0101_0101_0101;

// Diagonal masks (row-major bit indexing: bit = row * 8 + col).
const DIAG8_MAIN: u64 = 0x8040_2010_0804_0201;
const DIAG8_ANTI: u64 = 0x0102_0408_1020_4080;

const DIAG7_MR: u64 = 0x0080_4020_1008_0402; // (0,1)..(6,7), min_col=1
const DIAG7_ML: u64 = 0x4020_1008_0402_0100; // (1,0)..(7,6), min_col=0
const DIAG7_AL: u64 = 0x0001_0204_0810_2040; // (0,6)..(6,0), min_col=0
const DIAG7_AR: u64 = 0x0204_0810_2040_8000; // (1,7)..(7,1), min_col=1

const DIAG6_MR: u64 = 0x0000_8040_2010_0804; // (0,2)..(5,7), min_col=2
const DIAG6_ML: u64 = 0x2010_0804_0201_0000; // (2,0)..(7,5), min_col=0
const DIAG6_AL: u64 = 0x0000_0102_0408_1020; // (0,5)..(5,0), min_col=0
const DIAG6_AR: u64 = 0x0408_1020_4080_0000; // (2,7)..(7,2), min_col=2

const DIAG5_MR: u64 = 0x0000_0080_4020_1008; // (0,3)..(4,7), min_col=3
const DIAG5_ML: u64 = 0x1008_0402_0100_0000; // (3,0)..(7,4), min_col=0
const DIAG5_AL: u64 = 0x0000_0001_0204_0810; // (0,4)..(4,0), min_col=0
const DIAG5_AR: u64 = 0x0810_2040_8000_0000; // (3,7)..(7,3), min_col=3

const DIAG4_MR: u64 = 0x0000_0000_8040_2010; // (0,4)..(3,7), min_col=4
const DIAG4_ML: u64 = 0x0804_0201_0000_0000; // (4,0)..(7,3), min_col=0
const DIAG4_AL: u64 = 0x0000_0000_0102_0408; // (0,3)..(3,0), min_col=0
const DIAG4_AR: u64 = 0x1020_4080_0000_0000; // (4,7)..(7,4), min_col=4

#[inline(always)]
fn line_idx(me_byte: usize, opp_byte: usize) -> usize {
    BYTE_TO_BASE3[me_byte] as usize + 2 * (BYTE_TO_BASE3[opp_byte] as usize)
}

#[inline(always)]
fn diag_idx(me: u64, opp: u64, mask: u64, shift_col: u32) -> usize {
    let me_d = (((me & mask).wrapping_mul(FILE_A_MULT)) >> (56 + shift_col)) as usize;
    let opp_d = (((opp & mask).wrapping_mul(FILE_A_MULT)) >> (56 + shift_col)) as usize;
    line_idx(me_d, opp_d)
}

#[inline(always)]
fn corner3x3_idx(
    me_r0: usize,
    me_r1: usize,
    me_r2: usize,
    opp_r0: usize,
    opp_r1: usize,
    opp_r2: usize,
) -> usize {
    let me_val = BYTE_TO_BASE3[me_r0] as usize
        + 27 * (BYTE_TO_BASE3[me_r1] as usize)
        + 729 * (BYTE_TO_BASE3[me_r2] as usize);
    let opp_val = BYTE_TO_BASE3[opp_r0] as usize
        + 27 * (BYTE_TO_BASE3[opp_r1] as usize)
        + 729 * (BYTE_TO_BASE3[opp_r2] as usize);
    me_val + 2 * opp_val
}

/// Extract all 38 pattern indices (as flat offsets in `0..PHASE_PATTERN_LEN`)
/// for `state` from `state.me`'s perspective.
#[inline]
pub fn extract_patterns(state: &BitboardState) -> [u32; NUM_PATTERN_INSTANCES] {
    let me = state.me;
    let opp = state.opp;
    let me_t = BitboardState::transpose(me);
    let opp_t = BitboardState::transpose(opp);

    // Extract rows and columns as bytes.
    let mr = [
        (me & 0xFF) as usize,
        ((me >> 8) & 0xFF) as usize,
        ((me >> 16) & 0xFF) as usize,
        ((me >> 24) & 0xFF) as usize,
        ((me >> 32) & 0xFF) as usize,
        ((me >> 40) & 0xFF) as usize,
        ((me >> 48) & 0xFF) as usize,
        ((me >> 56) & 0xFF) as usize,
    ];
    let or = [
        (opp & 0xFF) as usize,
        ((opp >> 8) & 0xFF) as usize,
        ((opp >> 16) & 0xFF) as usize,
        ((opp >> 24) & 0xFF) as usize,
        ((opp >> 32) & 0xFF) as usize,
        ((opp >> 40) & 0xFF) as usize,
        ((opp >> 48) & 0xFF) as usize,
        ((opp >> 56) & 0xFF) as usize,
    ];
    let mc = [
        (me_t & 0xFF) as usize,
        ((me_t >> 8) & 0xFF) as usize,
        ((me_t >> 16) & 0xFF) as usize,
        ((me_t >> 24) & 0xFF) as usize,
        ((me_t >> 32) & 0xFF) as usize,
        ((me_t >> 40) & 0xFF) as usize,
        ((me_t >> 48) & 0xFF) as usize,
        ((me_t >> 56) & 0xFF) as usize,
    ];
    let oc = [
        (opp_t & 0xFF) as usize,
        ((opp_t >> 8) & 0xFF) as usize,
        ((opp_t >> 16) & 0xFF) as usize,
        ((opp_t >> 24) & 0xFF) as usize,
        ((opp_t >> 32) & 0xFF) as usize,
        ((opp_t >> 40) & 0xFF) as usize,
        ((opp_t >> 48) & 0xFF) as usize,
        ((opp_t >> 56) & 0xFF) as usize,
    ];

    [
        // Edge8 (4)
        (OFF_EDGE8 + line_idx(mr[0], or[0])) as u32,
        (OFF_EDGE8 + line_idx(mr[7], or[7])) as u32,
        (OFF_EDGE8 + line_idx(mc[0], oc[0])) as u32,
        (OFF_EDGE8 + line_idx(mc[7], oc[7])) as u32,
        // Row2 (4)
        (OFF_ROW2 + line_idx(mr[1], or[1])) as u32,
        (OFF_ROW2 + line_idx(mr[6], or[6])) as u32,
        (OFF_ROW2 + line_idx(mc[1], oc[1])) as u32,
        (OFF_ROW2 + line_idx(mc[6], oc[6])) as u32,
        // Row3 (4)
        (OFF_ROW3 + line_idx(mr[2], or[2])) as u32,
        (OFF_ROW3 + line_idx(mr[5], or[5])) as u32,
        (OFF_ROW3 + line_idx(mc[2], oc[2])) as u32,
        (OFF_ROW3 + line_idx(mc[5], oc[5])) as u32,
        // Row4 (4)
        (OFF_ROW4 + line_idx(mr[3], or[3])) as u32,
        (OFF_ROW4 + line_idx(mr[4], or[4])) as u32,
        (OFF_ROW4 + line_idx(mc[3], oc[3])) as u32,
        (OFF_ROW4 + line_idx(mc[4], oc[4])) as u32,
        // Diag8 (2)
        (OFF_DIAG8 + diag_idx(me, opp, DIAG8_MAIN, 0)) as u32,
        (OFF_DIAG8 + diag_idx(me, opp, DIAG8_ANTI, 0)) as u32,
        // Diag7 (4)
        (OFF_DIAG7 + diag_idx(me, opp, DIAG7_MR, 1)) as u32,
        (OFF_DIAG7 + diag_idx(me, opp, DIAG7_ML, 0)) as u32,
        (OFF_DIAG7 + diag_idx(me, opp, DIAG7_AL, 0)) as u32,
        (OFF_DIAG7 + diag_idx(me, opp, DIAG7_AR, 1)) as u32,
        // Diag6 (4)
        (OFF_DIAG6 + diag_idx(me, opp, DIAG6_MR, 2)) as u32,
        (OFF_DIAG6 + diag_idx(me, opp, DIAG6_ML, 0)) as u32,
        (OFF_DIAG6 + diag_idx(me, opp, DIAG6_AL, 0)) as u32,
        (OFF_DIAG6 + diag_idx(me, opp, DIAG6_AR, 2)) as u32,
        // Diag5 (4)
        (OFF_DIAG5 + diag_idx(me, opp, DIAG5_MR, 3)) as u32,
        (OFF_DIAG5 + diag_idx(me, opp, DIAG5_ML, 0)) as u32,
        (OFF_DIAG5 + diag_idx(me, opp, DIAG5_AL, 0)) as u32,
        (OFF_DIAG5 + diag_idx(me, opp, DIAG5_AR, 3)) as u32,
        // Diag4 (4)
        (OFF_DIAG4 + diag_idx(me, opp, DIAG4_MR, 4)) as u32,
        (OFF_DIAG4 + diag_idx(me, opp, DIAG4_ML, 0)) as u32,
        (OFF_DIAG4 + diag_idx(me, opp, DIAG4_AL, 0)) as u32,
        (OFF_DIAG4 + diag_idx(me, opp, DIAG4_AR, 4)) as u32,
        // Corner3x3 (4): oriented so the corner square is always trit 0
        // Top-left (A1)
        (OFF_CORNER3X3
            + corner3x3_idx(
                mr[0] & 7,
                mr[1] & 7,
                mr[2] & 7,
                or[0] & 7,
                or[1] & 7,
                or[2] & 7,
            )) as u32,
        // Top-right (H1), horizontally mirrored
        (OFF_CORNER3X3
            + corner3x3_idx(
                REV3[mr[0] >> 5],
                REV3[mr[1] >> 5],
                REV3[mr[2] >> 5],
                REV3[or[0] >> 5],
                REV3[or[1] >> 5],
                REV3[or[2] >> 5],
            )) as u32,
        // Bottom-left (A8), vertically flipped
        (OFF_CORNER3X3
            + corner3x3_idx(
                mr[7] & 7,
                mr[6] & 7,
                mr[5] & 7,
                or[7] & 7,
                or[6] & 7,
                or[5] & 7,
            )) as u32,
        // Bottom-right (H8), rotated 180 deg
        (OFF_CORNER3X3
            + corner3x3_idx(
                REV3[mr[7] >> 5],
                REV3[mr[6] >> 5],
                REV3[mr[5] >> 5],
                REV3[or[7] >> 5],
                REV3[or[6] >> 5],
                REV3[or[5] >> 5],
            )) as u32,
    ]
}

/// Extract global scalar features `(mobility_diff, parity)` alongside patterns.
#[inline(always)]
pub fn extract_scalars(state: &BitboardState, me_moves: u64) -> [i32; NUM_SCALARS] {
    let opp_moves = state.pass().legal_moves();
    let mobility = me_moves.count_ones() as i32 - opp_moves.count_ones() as i32;
    let parity = if (state.empty_count() & 1) == 1 { 1 } else { -1 };
    [mobility, parity]
}

/// Build lookup maps `(mirror_map, invert_map)` over `0..PHASE_PATTERN_LEN`
/// for enforcing exact spatial-reflection symmetry and color-inversion antisymmetry during training.
pub fn build_symmetry_maps() -> (Vec<usize>, Vec<usize>) {
    let mut mirror = vec![0usize; PHASE_PATTERN_LEN];
    let mut invert = vec![0usize; PHASE_PATTERN_LEN];

    for &(offset, trits, is_corner3x3) in &FAMILY_SPECS {
        let len = 3usize.pow(trits as u32);
        let mut digits = [0usize; 9];

        for local in 0..len {
            let mut tmp = local;
            for d in digits.iter_mut().take(trits) {
                *d = tmp % 3;
                tmp /= 3;
            }

            // Spatial mirror
            let mut m_local = 0usize;
            let mut pow = 1usize;
            if is_corner3x3 {
                // Transpose 3x3 grid: (r, c) -> (c, r)
                for r in 0..3 {
                    for c in 0..3 {
                        m_local += digits[c * 3 + r] * pow;
                        pow *= 3;
                    }
                }
            } else {
                // Reverse line/diagonal order
                for i in (0..trits).rev() {
                    m_local += digits[i] * pow;
                    pow *= 3;
                }
            }
            mirror[offset + local] = offset + m_local;

            // Color inversion: swap trit 1 <-> 2, keep 0
            let mut inv_local = 0usize;
            let mut pow_inv = 1usize;
            for &d in digits.iter().take(trits) {
                let flipped = match d {
                    1 => 2,
                    2 => 1,
                    _ => 0,
                };
                inv_local += flipped * pow_inv;
                pow_inv *= 3;
            }
            invert[offset + local] = offset + inv_local;
        }
    }

    (mirror, invert)
}

/// Phase-interpolated Logistello/Edax-style pattern-table evaluator.
#[derive(Clone)]
pub struct PatternEvaluator {
    /// Flattened `NUM_PHASES * PHASE_PATTERN_LEN` table of `i16` pattern weights.
    patterns: Vec<i16>,
    /// Global scalar weights `(mobility, parity)` per phase.
    scalars: [[i32; NUM_SCALARS]; NUM_PHASES],
}

static V3_EMBEDDED_BYTES: &[u8] = include_bytes!("../data/v3_patterns.bin");
#[cfg(feature = "std")]
static V3_SINGLETON: OnceLock<PatternEvaluator> = OnceLock::new();

impl PatternEvaluator {
    /// Returns the compiled-in trained `v3` pattern evaluator (decoded once and shared on `std`).
    #[cfg(feature = "std")]
    pub fn v3_static() -> &'static PatternEvaluator {
        V3_SINGLETON.get_or_init(|| Self::v3_owned())
    }

    /// Decodes the compiled-in trained `v3` pattern evaluator into an owned instance (`no_std`-compatible).
    pub fn v3_owned() -> PatternEvaluator {
        PatternEvaluator::from_bytes(V3_EMBEDDED_BYTES)
            .expect("embedded v3_patterns.bin must be valid")
    }

    pub fn from_tables(
        patterns: Vec<i16>,
        scalars: [[i32; NUM_SCALARS]; NUM_PHASES],
    ) -> Self {
        assert_eq!(
            patterns.len(),
            NUM_PHASES * PHASE_PATTERN_LEN,
            "pattern table length mismatch"
        );
        Self { patterns, scalars }
    }

    pub fn zeros() -> Self {
        Self {
            patterns: vec![0i16; NUM_PHASES * PHASE_PATTERN_LEN],
            scalars: [[0i32; NUM_SCALARS]; NUM_PHASES],
        }
    }

    /// Serialize weights to a compact binary buffer (`~669 KB`).
    pub fn to_bytes(&self) -> Vec<u8> {
        let total_bytes =
            MAGIC.len() + NUM_PHASES * NUM_SCALARS * 4 + self.patterns.len() * 2;
        let mut out = Vec::with_capacity(total_bytes);
        out.extend_from_slice(MAGIC);
        for phase in &self.scalars {
            for &s in phase {
                out.extend_from_slice(&s.to_le_bytes());
            }
        }
        for &w in &self.patterns {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out
    }

    /// Deserialize weights from a binary buffer produced by `to_bytes`.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, &'static str> {
        let expected_len =
            MAGIC.len() + NUM_PHASES * NUM_SCALARS * 4 + NUM_PHASES * PHASE_PATTERN_LEN * 2;
        if bytes.len() != expected_len {
            return Err("invalid pattern weight file size");
        }
        if &bytes[..MAGIC.len()] != MAGIC {
            return Err("invalid pattern weight magic header");
        }

        let mut cursor = MAGIC.len();
        let mut scalars = [[0i32; NUM_SCALARS]; NUM_PHASES];
        for phase in &mut scalars {
            for s in phase.iter_mut() {
                let raw = [
                    bytes[cursor],
                    bytes[cursor + 1],
                    bytes[cursor + 2],
                    bytes[cursor + 3],
                ];
                *s = i32::from_le_bytes(raw);
                cursor += 4;
            }
        }

        let count = NUM_PHASES * PHASE_PATTERN_LEN;
        let mut patterns = Vec::with_capacity(count);
        for _ in 0..count {
            let raw = [bytes[cursor], bytes[cursor + 1]];
            patterns.push(i16::from_le_bytes(raw));
            cursor += 2;
        }

        Ok(Self { patterns, scalars })
    }
}

impl Evaluator for PatternEvaluator {
    #[inline]
    fn evaluate(&self, state: &BitboardState, me_moves: u64) -> i32 {
        let indices = extract_patterns(state);
        let scalars = extract_scalars(state, me_moves);
        let (p0, p1, w0, w1) = phase_blend(state.disc_count());

        let base0 = p0 * PHASE_PATTERN_LEN;
        let base1 = p1 * PHASE_PATTERN_LEN;
        let t0 = &self.patterns[base0..base0 + PHASE_PATTERN_LEN];
        let t1 = &self.patterns[base1..base1 + PHASE_PATTERN_LEN];

        let mut s0 = scalars[0] * self.scalars[p0][0] + scalars[1] * self.scalars[p0][1];
        let mut s1 = scalars[0] * self.scalars[p1][0] + scalars[1] * self.scalars[p1][1];

        for &idx in &indices {
            let i = idx as usize;
            s0 += t0[i] as i32;
            s1 += t1[i] as i32;
        }

        let score = (w0 * s0 + w1 * s1) / 12;
        score.clamp(-MAX_HEURISTIC_SCORE, MAX_HEURISTIC_SCORE)
    }
}

impl Evaluator for &'static PatternEvaluator {
    #[inline]
    fn evaluate(&self, state: &BitboardState, me_moves: u64) -> i32 {
        (*self).evaluate(state, me_moves)
    }
}

#[cfg(test)]
mod tests {
    use crate::rng::Rng;

    use super::*;

    fn naive_pattern_idx(state: &BitboardState, coords: &[(usize, usize)]) -> usize {
        let mut idx = 0usize;
        let mut pow = 1usize;
        for &(r, c) in coords {
            let bit = 1u64 << (r * 8 + c);
            let trit = if (state.me & bit) != 0 {
                1
            } else if (state.opp & bit) != 0 {
                2
            } else {
                0
            };
            idx += trit * pow;
            pow *= 3;
        }
        idx
    }

    fn naive_extract_all(state: &BitboardState) -> [u32; NUM_PATTERN_INSTANCES] {
        let row = |r: usize| -> Vec<(usize, usize)> { (0..8).map(|c| (r, c)).collect() };
        let col = |c: usize| -> Vec<(usize, usize)> { (0..8).map(|r| (r, c)).collect() };
        let main_diag = |r0: usize, c0: usize, len: usize| -> Vec<(usize, usize)> {
            (0..len).map(|i| (r0 + i, c0 + i)).collect()
        };
        // Anti-diagonal ordered by ascending column (matching magic-multiply bit order)
        let anti_diag = |r_max: usize, c_min: usize, len: usize| -> Vec<(usize, usize)> {
            (0..len).map(|i| (r_max - i, c_min + i)).collect()
        };
        let corner = |rows: [usize; 3], cols: [usize; 3]| -> Vec<(usize, usize)> {
            let mut v = Vec::with_capacity(9);
            for &r in &rows {
                for &c in &cols {
                    v.push((r, c));
                }
            }
            v
        };

        [
            (OFF_EDGE8 + naive_pattern_idx(state, &row(0))) as u32,
            (OFF_EDGE8 + naive_pattern_idx(state, &row(7))) as u32,
            (OFF_EDGE8 + naive_pattern_idx(state, &col(0))) as u32,
            (OFF_EDGE8 + naive_pattern_idx(state, &col(7))) as u32,
            (OFF_ROW2 + naive_pattern_idx(state, &row(1))) as u32,
            (OFF_ROW2 + naive_pattern_idx(state, &row(6))) as u32,
            (OFF_ROW2 + naive_pattern_idx(state, &col(1))) as u32,
            (OFF_ROW2 + naive_pattern_idx(state, &col(6))) as u32,
            (OFF_ROW3 + naive_pattern_idx(state, &row(2))) as u32,
            (OFF_ROW3 + naive_pattern_idx(state, &row(5))) as u32,
            (OFF_ROW3 + naive_pattern_idx(state, &col(2))) as u32,
            (OFF_ROW3 + naive_pattern_idx(state, &col(5))) as u32,
            (OFF_ROW4 + naive_pattern_idx(state, &row(3))) as u32,
            (OFF_ROW4 + naive_pattern_idx(state, &row(4))) as u32,
            (OFF_ROW4 + naive_pattern_idx(state, &col(3))) as u32,
            (OFF_ROW4 + naive_pattern_idx(state, &col(4))) as u32,
            (OFF_DIAG8 + naive_pattern_idx(state, &main_diag(0, 0, 8))) as u32,
            (OFF_DIAG8 + naive_pattern_idx(state, &anti_diag(7, 0, 8))) as u32,
            (OFF_DIAG7 + naive_pattern_idx(state, &main_diag(0, 1, 7))) as u32,
            (OFF_DIAG7 + naive_pattern_idx(state, &main_diag(1, 0, 7))) as u32,
            (OFF_DIAG7 + naive_pattern_idx(state, &anti_diag(6, 0, 7))) as u32,
            (OFF_DIAG7 + naive_pattern_idx(state, &anti_diag(7, 1, 7))) as u32,
            (OFF_DIAG6 + naive_pattern_idx(state, &main_diag(0, 2, 6))) as u32,
            (OFF_DIAG6 + naive_pattern_idx(state, &main_diag(2, 0, 6))) as u32,
            (OFF_DIAG6 + naive_pattern_idx(state, &anti_diag(5, 0, 6))) as u32,
            (OFF_DIAG6 + naive_pattern_idx(state, &anti_diag(7, 2, 6))) as u32,
            (OFF_DIAG5 + naive_pattern_idx(state, &main_diag(0, 3, 5))) as u32,
            (OFF_DIAG5 + naive_pattern_idx(state, &main_diag(3, 0, 5))) as u32,
            (OFF_DIAG5 + naive_pattern_idx(state, &anti_diag(4, 0, 5))) as u32,
            (OFF_DIAG5 + naive_pattern_idx(state, &anti_diag(7, 3, 5))) as u32,
            (OFF_DIAG4 + naive_pattern_idx(state, &main_diag(0, 4, 4))) as u32,
            (OFF_DIAG4 + naive_pattern_idx(state, &main_diag(4, 0, 4))) as u32,
            (OFF_DIAG4 + naive_pattern_idx(state, &anti_diag(3, 0, 4))) as u32,
            (OFF_DIAG4 + naive_pattern_idx(state, &anti_diag(7, 4, 4))) as u32,
            (OFF_CORNER3X3 + naive_pattern_idx(state, &corner([0, 1, 2], [0, 1, 2]))) as u32,
            (OFF_CORNER3X3 + naive_pattern_idx(state, &corner([0, 1, 2], [7, 6, 5]))) as u32,
            (OFF_CORNER3X3 + naive_pattern_idx(state, &corner([7, 6, 5], [0, 1, 2]))) as u32,
            (OFF_CORNER3X3 + naive_pattern_idx(state, &corner([7, 6, 5], [7, 6, 5]))) as u32,
        ]
    }

    #[test]
    fn fast_pattern_extractor_matches_naive_on_500_random_boards() {
        let mut rng = Rng::with_seed(0x9A77_E241);
        for _ in 0..500 {
            let a = rng.next_u64();
            let b = rng.next_u64();
            let me = a & !b;
            let opp = b & !a;
            let state = BitboardState::new(me, opp);

            assert_eq!(extract_patterns(&state), naive_extract_all(&state));
        }
    }

    #[test]
    fn symmetry_maps_are_involutions_and_commute() {
        let (mirror, invert) = build_symmetry_maps();
        for i in 0..PHASE_PATTERN_LEN {
            assert_eq!(mirror[mirror[i]], i);
            assert_eq!(invert[invert[i]], i);
            assert_eq!(mirror[invert[i]], invert[mirror[i]]);
        }
    }

    #[test]
    fn symmetrized_evaluator_is_rotation_invariant_and_color_antisymmetric() {
        let (mirror, invert) = build_symmetry_maps();
        let mut rng = Rng::with_seed(0x51AA_E721);

        // Build a random symmetrized pattern evaluator
        let mut raw = vec![0i16; NUM_PHASES * PHASE_PATTERN_LEN];
        for p in 0..NUM_PHASES {
            let base = p * PHASE_PATTERN_LEN;
            let mut tmp = vec![0i32; PHASE_PATTERN_LEN];
            for v in tmp.iter_mut() {
                *v = (rng.next_u64() % 201) as i32 - 100;
            }
            for i in 0..PHASE_PATTERN_LEN {
                let sym = (tmp[i] + tmp[mirror[i]] - tmp[invert[i]] - tmp[mirror[invert[i]]]) / 4;
                raw[base + i] = sym as i16;
            }
        }
        let scalars = [[20, 0]; NUM_PHASES]; // parity=0 so pass() is strictly antisymmetric
        let eval = PatternEvaluator::from_tables(raw, scalars);

        // Test serialization round-trip
        let bytes = eval.to_bytes();
        let loaded = PatternEvaluator::from_bytes(&bytes).expect("valid serialization");

        for _ in 0..50 {
            let a = rng.next_u64();
            let b = rng.next_u64();
            let s = BitboardState::new(a & !b, b & !a);
            let s_rot = BitboardState::new(
                BitboardState::rotate_90_cw(s.me),
                BitboardState::rotate_90_cw(s.opp),
            );
            let s_flip = BitboardState::new(
                BitboardState::flip_horizontal(s.me),
                BitboardState::flip_horizontal(s.opp),
            );
            let s_pass = s.pass();

            let score = loaded.evaluate(&s, s.legal_moves());
            assert_eq!(score, loaded.evaluate(&s_rot, s_rot.legal_moves()));
            assert_eq!(score, loaded.evaluate(&s_flip, s_flip.legal_moves()));
            assert_eq!(score, -loaded.evaluate(&s_pass, s_pass.legal_moves()));
        }
    }
}
