use reversi_core::{Board, BoardSquare, Coord, Game, GameMode, Piece};

/// Mask excluding File A (column 0).
pub const NOT_A_FILE: u64 = 0xFEFE_FEFE_FEFE_FEFE;
/// Mask excluding File H (column 7).
pub const NOT_H_FILE: u64 = 0x7F7F_7F7F_7F7F_7F7F;
/// Mask of interior files B..=G (columns 1..=6); prevents horizontal/diagonal wrap-around.
pub const INTERIOR_FILES: u64 = NOT_A_FILE & NOT_H_FILE;

/// Corner squares: A1 (0), H1 (7), A8 (56), H8 (63).
pub const CORNERS: u64 = 0x8100_0000_0000_0081;
/// X-squares diagonally adjacent to corners: B2 (9), G2 (14), B7 (49), G7 (54).
pub const X_SQUARES: u64 = 0x0042_0000_0000_4200;
/// C-squares orthogonally adjacent to corners: B1, G1, A2, H2, A7, H7, B8, G8.
pub const C_SQUARES: u64 = 0x4281_0000_0000_8142;
/// Center 2x2 squares used for classic Reversi opening placement: D4 (27), E4 (28), D5 (35), E5 (36).
pub const CENTER_2X2: u64 = (1u64 << 27) | (1u64 << 28) | (1u64 << 35) | (1u64 << 36);

/// Compact two-`u64` bitboard representation from the side-to-move's perspective.
///
/// Square indexing uses row-major order matching `reversi_core::Coord`:
/// `sq = row * 8 + col` (`0..64`), where `A1 = (0, 0) = bit 0` and `H8 = (7, 7) = bit 63`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BitboardState {
    pub me: u64,
    pub opp: u64,
}

#[inline(always)]
pub fn coord_to_sq(coord: Coord) -> u8 {
    debug_assert!(coord.row < 8 && coord.col < 8);
    (coord.row * 8 + coord.col) as u8
}

#[inline(always)]
pub fn sq_to_coord(sq: u8) -> Coord {
    debug_assert!(sq < 64);
    Coord {
        row: (sq / 8) as usize,
        col: (sq % 8) as usize,
    }
}

#[inline(always)]
fn flood_left(seed: u64, masked_opp: u64, shift: u32) -> u64 {
    let mut flood = (seed << shift) & masked_opp;
    flood |= (flood << shift) & masked_opp;
    flood |= (flood << shift) & masked_opp;
    flood |= (flood << shift) & masked_opp;
    flood |= (flood << shift) & masked_opp;
    flood |= (flood << shift) & masked_opp;
    flood
}

#[inline(always)]
fn flood_right(seed: u64, masked_opp: u64, shift: u32) -> u64 {
    let mut flood = (seed >> shift) & masked_opp;
    flood |= (flood >> shift) & masked_opp;
    flood |= (flood >> shift) & masked_opp;
    flood |= (flood >> shift) & masked_opp;
    flood |= (flood >> shift) & masked_opp;
    flood |= (flood >> shift) & masked_opp;
    flood
}

#[inline(always)]
fn splitmix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

impl BitboardState {
    pub const fn new(me: u64, opp: u64) -> Self {
        Self { me, opp }
    }

    pub const fn empty_board() -> Self {
        Self { me: 0, opp: 0 }
    }

    /// Standard Ollehto starting position (matches `reversi_core::Game::new()` where Black moves first).
    pub const fn standard_start() -> Self {
        // Black (`me`): (3,4)=28, (4,3)=35
        // White (`opp`): (3,3)=27, (4,4)=36
        Self {
            me: (1u64 << 28) | (1u64 << 35),
            opp: (1u64 << 27) | (1u64 << 36),
        }
    }

    /// Canonical parallel 4-disc Reversi starting position after the free 2x2 opening.
    pub const fn parallel_start() -> Self {
        // First player (`me`): D4 (27), D5 (35)
        // Second player (`opp`): E4 (28), E5 (36)
        Self {
            me: (1u64 << 27) | (1u64 << 35),
            opp: (1u64 << 28) | (1u64 << 36),
        }
    }

    /// Build a `BitboardState` from a `reversi_core::Board` and active player.
    pub fn from_board(board: &Board, player: Piece) -> Self {
        let mut me = 0u64;
        let mut opp = 0u64;
        for (row_idx, row) in board.rows().enumerate() {
            for (col_idx, square) in row.enumerate() {
                if let BoardSquare::Played(piece) = square {
                    let bit = 1u64 << (row_idx * 8 + col_idx);
                    if piece == player {
                        me |= bit;
                    } else {
                        opp |= bit;
                    }
                }
            }
        }
        Self { me, opp }
    }

    /// Build a `BitboardState` from a `reversi_core::Game` (side-to-move is `me`).
    pub fn from_game(game: &Game) -> Self {
        Self::from_board(game.board(), game.current_turn().player)
    }

    #[inline(always)]
    pub fn occupied(&self) -> u64 {
        self.me | self.opp
    }

    #[inline(always)]
    pub fn empty(&self) -> u64 {
        !(self.me | self.opp)
    }

    #[inline(always)]
    pub fn disc_count(&self) -> u32 {
        (self.me | self.opp).count_ones()
    }

    #[inline(always)]
    pub fn empty_count(&self) -> u32 {
        64 - self.disc_count()
    }

    #[inline(always)]
    pub fn disc_diff(&self) -> i32 {
        self.me.count_ones() as i32 - self.opp.count_ones() as i32
    }

    /// Non-symmetric 64-bit hash key suitable for transposition table indexing.
    /// Distinct constants ensure `state.hash() != state.pass().hash()`.
    #[inline(always)]
    pub fn hash(&self) -> u64 {
        let h1 = splitmix64(self.me.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0x517C_C1B7_2722_0A95));
        let h2 = splitmix64(self.opp.wrapping_mul(0xC2B2_AE3D_27D4_EB4F).wrapping_add(0x1656_67B1_9E37_79F9));
        h1 ^ h2.rotate_left(17)
    }

    /// Compute the bitmask of all legal moves for `me` across all 8 directions.
    #[inline]
    pub fn legal_moves(&self) -> u64 {
        let empty = self.empty();
        let opp_h = self.opp & INTERIOR_FILES;
        let opp_v = self.opp;

        let mut moves = 0u64;
        // East (+1) & West (-1)
        moves |= flood_left(self.me, opp_h, 1) << 1;
        moves |= flood_right(self.me, opp_h, 1) >> 1;
        // South (+8) & North (-8)
        moves |= flood_left(self.me, opp_v, 8) << 8;
        moves |= flood_right(self.me, opp_v, 8) >> 8;
        // South-East (+9) & North-West (-9)
        moves |= flood_left(self.me, opp_h, 9) << 9;
        moves |= flood_right(self.me, opp_h, 9) >> 9;
        // South-West (+7) & North-East (-7)
        moves |= flood_left(self.me, opp_h, 7) << 7;
        moves |= flood_right(self.me, opp_h, 7) >> 7;

        moves & empty
    }

    /// Compute the bitmask of opponent discs flipped by placing a disc at `sq`.
    #[inline]
    pub fn flips(&self, sq: u8) -> u64 {
        debug_assert!(sq < 64);
        let move_bit = 1u64 << sq;
        let opp_h = self.opp & INTERIOR_FILES;
        let opp_v = self.opp;

        let mut flipped = 0u64;

        let f = flood_left(move_bit, opp_h, 1);
        if ((f << 1) & self.me) != 0 {
            flipped |= f;
        }
        let f = flood_right(move_bit, opp_h, 1);
        if ((f >> 1) & self.me) != 0 {
            flipped |= f;
        }
        let f = flood_left(move_bit, opp_v, 8);
        if ((f << 8) & self.me) != 0 {
            flipped |= f;
        }
        let f = flood_right(move_bit, opp_v, 8);
        if ((f >> 8) & self.me) != 0 {
            flipped |= f;
        }
        let f = flood_left(move_bit, opp_h, 9);
        if ((f << 9) & self.me) != 0 {
            flipped |= f;
        }
        let f = flood_right(move_bit, opp_h, 9);
        if ((f >> 9) & self.me) != 0 {
            flipped |= f;
        }
        let f = flood_left(move_bit, opp_h, 7);
        if ((f << 7) & self.me) != 0 {
            flipped |= f;
        }
        let f = flood_right(move_bit, opp_h, 7);
        if ((f >> 7) & self.me) != 0 {
            flipped |= f;
        }

        flipped
    }

    /// Apply a legal move at `sq`, flipping captured discs and swapping sides (`me` <-> `opp`).
    #[inline]
    pub fn apply_move(&self, sq: u8) -> BitboardState {
        let move_bit = 1u64 << sq;
        let flipped = self.flips(sq);
        debug_assert!(flipped != 0, "apply_move called with illegal square {}", sq);
        BitboardState {
            me: self.opp ^ flipped,
            opp: self.me | move_bit | flipped,
        }
    }

    /// Mode-aware legal moves: during the first 4 plies of classic Reversi, legal moves are
    /// the remaining empty squares in the center 2x2.
    #[inline]
    pub fn legal_moves_for_mode(&self, mode: GameMode) -> u64 {
        if mode == GameMode::Reversi && self.disc_count() < 4 {
            CENTER_2X2 & self.empty()
        } else {
            self.legal_moves()
        }
    }

    /// Mode-aware move application: during the first 4 plies of classic Reversi, places a
    /// disc in the center 2x2 without flipping any opponent discs.
    #[inline]
    pub fn apply_move_for_mode(&self, sq: u8, mode: GameMode) -> BitboardState {
        if mode == GameMode::Reversi && self.disc_count() < 4 {
            let move_bit = 1u64 << sq;
            debug_assert!((CENTER_2X2 & self.empty() & move_bit) != 0);
            BitboardState {
                me: self.opp,
                opp: self.me | move_bit,
            }
        } else {
            self.apply_move(sq)
        }
    }

    /// Swap side-to-move (used when `me` has no legal moves).
    #[inline(always)]
    pub const fn pass(&self) -> BitboardState {
        BitboardState {
            me: self.opp,
            opp: self.me,
        }
    }

    /// Returns `true` if neither player has any legal move.
    #[inline]
    pub fn is_terminal(&self) -> bool {
        self.legal_moves() == 0 && self.pass().legal_moves() == 0
    }

    /// Flip vertically (swap rows 0<->7, 1<->6, 2<->5, 3<->4).
    #[inline(always)]
    pub const fn flip_vertical(bb: u64) -> u64 {
        bb.swap_bytes()
    }

    /// Mirror horizontally (swap files A<->H, B<->G, C<->F, D<->E).
    #[inline(always)]
    pub const fn flip_horizontal(mut bb: u64) -> u64 {
        const K1: u64 = 0x5555_5555_5555_5555;
        const K2: u64 = 0x3333_3333_3333_3333;
        const K4: u64 = 0x0F0F_0F0F_0F0F_0F0F;
        bb = ((bb >> 1) & K1) | ((bb & K1) << 1);
        bb = ((bb >> 2) & K2) | ((bb & K2) << 2);
        ((bb >> 4) & K4) | ((bb & K4) << 4)
    }

    /// Transpose across the A1-H8 main diagonal (swap row <-> col).
    #[inline(always)]
    pub const fn transpose(mut bb: u64) -> u64 {
        let t = (bb ^ (bb >> 7)) & 0x00AA_00AA_00AA_00AA;
        bb ^= t ^ (t << 7);
        let t = (bb ^ (bb >> 14)) & 0x0000_CCCC_0000_CCCC;
        bb ^= t ^ (t << 14);
        let t = (bb ^ (bb >> 28)) & 0x0000_0000_F0F0_F0F0;
        bb ^= t ^ (t << 28);
        bb
    }

    /// Rotate 90 degrees clockwise.
    #[inline(always)]
    pub const fn rotate_90_cw(bb: u64) -> u64 {
        Self::flip_horizontal(Self::transpose(bb))
    }

    /// Count leaf nodes at `depth` plies (canonical Ollehto Perft).
    pub fn perft(&self, depth: u8) -> u64 {
        if depth == 0 {
            return 1;
        }

        let mut moves = self.legal_moves();
        if moves == 0 {
            let passed = self.pass();
            if passed.legal_moves() == 0 {
                return 0;
            }
            return passed.perft(depth - 1);
        }

        if depth == 1 {
            return moves.count_ones() as u64;
        }

        let mut nodes = 0u64;
        while moves != 0 {
            let sq = moves.trailing_zeros() as u8;
            moves &= moves - 1;
            nodes += self.apply_move(sq).perft(depth - 1);
        }
        nodes
    }
}

/// Iterator over set bit indices (`0..64`) in a `u64` bitmask.
pub struct BitIter(pub u64);

impl Iterator for BitIter {
    type Item = u8;

    #[inline(always)]
    fn next(&mut self) -> Option<u8> {
        if self.0 == 0 {
            None
        } else {
            let sq = self.0.trailing_zeros() as u8;
            self.0 &= self.0 - 1;
            Some(sq)
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use reversi_core::{Board, Game, GamePhase, Piece, TurnType};

    use crate::rng::Rng;

    use super::*;

    #[test]
    fn canonical_ollehto_perft_depths_1_through_6() {
        let start = BitboardState::standard_start();
        assert_eq!(start.perft(1), 4);
        assert_eq!(start.perft(2), 12);
        assert_eq!(start.perft(3), 56);
        assert_eq!(start.perft(4), 244);
        assert_eq!(start.perft(5), 1_396);
        assert_eq!(start.perft(6), 8_200);
    }

    #[test]
    fn canonical_ollehto_perft_depth_7() {
        let start = BitboardState::standard_start();
        assert_eq!(start.perft(7), 55_092);
    }

    #[test]
    fn horizontal_and_diagonal_shifts_never_wrap_across_board_edges() {
        // Put `me` on H1 (sq 7), `opp` on A2 (sq 8) — adjacent in bit index (7 -> 8)
        // but on opposite edges of the board! No capture should be generated.
        let state = BitboardState::new(1u64 << 7, 1u64 << 8);
        assert_eq!(state.legal_moves(), 0);

        // Put `me` on A2 (sq 8), `opp` on H1 (sq 7) — should not wrap West or NW.
        let state2 = BitboardState::new(1u64 << 8, 1u64 << 7);
        assert_eq!(state2.legal_moves(), 0);

        // Put `me` on G1 (sq 6), `opp` on H1 (sq 7) — should not wrap East to A2 (sq 8).
        let state3 = BitboardState::new(1u64 << 6, 1u64 << 7);
        assert_eq!(state3.legal_moves(), 0);
    }

    #[test]
    fn forced_pass_and_terminal_detection_work_correctly() {
        // (0,0)=me, (0,1)=opp => me can play (0,2), opp has no legal moves
        let state = BitboardState::new(1u64 << 0, 1u64 << 1);
        assert_eq!(state.legal_moves(), 1u64 << 2);
        assert!(!state.is_terminal());

        let after_pass = state.pass();
        assert_eq!(after_pass.legal_moves(), 0);
        assert!(!after_pass.is_terminal());

        // After `me` plays (0,2), all 3 discs belong to `me` (now `opp` in next state) => terminal.
        let after_move = state.apply_move(2);
        assert_eq!(after_move.me, 0);
        assert_eq!(after_move.opp, 0b111);
        assert!(after_move.is_terminal());
    }

    #[test]
    fn hash_is_not_symmetric_across_pass() {
        let start = BitboardState::standard_start();
        assert_ne!(start.hash(), start.pass().hash());

        let asym = BitboardState::new(1u64 << 0 | 1u64 << 5, 1u64 << 1 | 1u64 << 63);
        assert_ne!(asym.hash(), asym.pass().hash());
    }

    #[test]
    fn symmetry_helpers_preserve_identities() {
        let bb: u64 = (1u64 << coord_to_sq((0, 1).into()))
            | (1u64 << coord_to_sq((2, 5).into()))
            | (1u64 << coord_to_sq((7, 6).into()));

        assert_eq!(BitboardState::flip_vertical(BitboardState::flip_vertical(bb)), bb);
        assert_eq!(BitboardState::flip_horizontal(BitboardState::flip_horizontal(bb)), bb);
        assert_eq!(BitboardState::transpose(BitboardState::transpose(bb)), bb);

        let r4 = BitboardState::rotate_90_cw(BitboardState::rotate_90_cw(
            BitboardState::rotate_90_cw(BitboardState::rotate_90_cw(bb)),
        ));
        assert_eq!(r4, bb);
    }

    #[test]
    fn matches_reversi_core_exactly_across_100_random_games() {
        let mut rng = Rng::with_seed(0xC0DE_2026);

        for _ in 0..100 {
            let mut game = Game::new();
            let mut bb = BitboardState::standard_start();
            assert_eq!(bb, BitboardState::from_game(&game));

            while !game.is_game_over() {
                assert!(!bb.is_terminal());

                // Verify legal moves match 1-to-1
                let core_mask = game
                    .current_turn()
                    .valid_moves
                    .iter()
                    .fold(0u64, |acc, mv| acc | (1u64 << coord_to_sq(*mv.coord())));
                let bb_mask = bb.legal_moves();
                assert_eq!(bb_mask, core_mask);

                // Pick a random legal move
                let moves: Vec<u8> = BitIter(bb_mask).collect();
                let sq = moves[rng.next_usize(moves.len())];

                game.try_play(sq_to_coord(sq)).unwrap();
                bb = bb.apply_move(sq);

                // Match `reversi_core::Game`'s automatic pass handling
                if bb.legal_moves() == 0 && !bb.is_terminal() {
                    bb = bb.pass();
                    assert_eq!(game.phase(), GamePhase::Playing(TurnType::AfterPass));
                }

                if game.is_game_over() {
                    assert!(bb.is_terminal());
                    // Compare final disc counts (note: Game leaves current_turn as the last checked player)
                    let core_total = game.score().for_player(Piece::White)
                        + game.score().for_player(Piece::Black);
                    assert_eq!(bb.disc_count() as usize, core_total);
                } else {
                    assert_eq!(bb, BitboardState::from_game(&game));
                }
            }
        }
    }

    #[test]
    fn matches_reversi_core_across_100_random_reversi_mode_games() {
        let mut rng = Rng::with_seed(0xAE5E_2026);

        for _ in 0..100 {
            let mut game = Game::with_mode(GameMode::Reversi);
            let mut bb = BitboardState::empty_board();
            assert_eq!(bb, BitboardState::from_game(&game));

            while !game.is_game_over() {
                let core_mask = game
                    .current_turn()
                    .valid_moves
                    .iter()
                    .fold(0u64, |acc, mv| acc | (1u64 << coord_to_sq(*mv.coord())));
                let bb_mask = bb.legal_moves_for_mode(GameMode::Reversi);
                assert_eq!(bb_mask, core_mask);

                let moves: Vec<u8> = BitIter(bb_mask).collect();
                let sq = moves[rng.next_usize(moves.len())];

                game.try_play(sq_to_coord(sq)).unwrap();
                bb = bb.apply_move_for_mode(sq, GameMode::Reversi);

                if bb.disc_count() >= 4 && bb.legal_moves() == 0 && !bb.is_terminal() {
                    bb = bb.pass();
                    assert_eq!(game.phase(), GamePhase::Playing(TurnType::AfterPass));
                }

                if game.is_game_over() {
                    assert!(bb.is_terminal());
                } else {
                    assert_eq!(bb, BitboardState::from_game(&game));
                }
            }
        }
    }

    #[test]
    fn from_board_matches_standard_start() {
        let board = Board::new();
        assert_eq!(
            BitboardState::from_board(&board, Piece::Black),
            BitboardState::standard_start()
        );
    }
}
