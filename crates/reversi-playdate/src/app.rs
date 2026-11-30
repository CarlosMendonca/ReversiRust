//! Top-level application state, difficulty tiers, cursor navigation, and turn flow.

use alloc::boxed::Box;

use pd::ffi::LCDFont;
use reversi_ai::{AiKind, AiPlayer, SearchConfig};
use reversi_core::{Coord, Game, GameMode, GameOutcome, Piece};

use crate::scores::{self, HighScoreTable, NUM_SCORE_SLOTS};

/// Number of high-score rows visible at once on the High Scores screen.
pub(crate) const SCORES_VISIBLE_ROWS: usize = 6;
pub(crate) const SCORES_MAX_SCROLL: usize = NUM_SCORE_SLOTS - SCORES_VISIBLE_ROWS;

/// Focusable actions in the High Scores screen footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HighScoresAction {
    Back,
    Reset,
}

/// Active UI screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    Title,
    Playing,
    HighScores,
}

/// Items on the Main Menu (Title screen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuItem {
    NewGame,
    GameMode,
    Difficulty,
    HighScores,
}

impl MenuItem {
    pub(crate) const ALL: &'static [MenuItem] = &[
        MenuItem::NewGame,
        MenuItem::GameMode,
        MenuItem::Difficulty,
        MenuItem::HighScores,
    ];

    fn index(self) -> usize {
        match self {
            MenuItem::NewGame => 0,
            MenuItem::GameMode => 1,
            MenuItem::Difficulty => 2,
            MenuItem::HighScores => 3,
        }
    }

    pub(crate) fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    pub(crate) fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Opponent tier selectable for a match (5 AI tiers + 2-player hot-seat).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Difficulty {
    HotSeat,
    Random,
    Easy,
    Medium,
    Hard,
    Master,
}

impl Difficulty {
    pub(crate) const ALL: &'static [Difficulty] = &[
        Difficulty::HotSeat,
        Difficulty::Random,
        Difficulty::Easy,
        Difficulty::Medium,
        Difficulty::Hard,
        Difficulty::Master,
    ];

    fn index(self) -> usize {
        match self {
            Difficulty::HotSeat => 0,
            Difficulty::Random => 1,
            Difficulty::Easy => 2,
            Difficulty::Medium => 3,
            Difficulty::Hard => 4,
            Difficulty::Master => 5,
        }
    }

    pub(crate) fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    pub(crate) fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub(crate) fn hud_label(self) -> &'static str {
        match self {
            Difficulty::HotSeat => "2P HOT-SEAT",
            Difficulty::Random => "RANDOM AI",
            Difficulty::Easy => "EASY (V0)",
            Difficulty::Medium => "MEDIUM (V1)",
            Difficulty::Hard => "HARD (V2)",
            Difficulty::Master => "MASTER (V3)",
        }
    }

    pub(crate) fn ai_kind(self) -> Option<AiKind> {
        match self {
            Difficulty::HotSeat => None,
            Difficulty::Random => Some(AiKind::Random),
            Difficulty::Easy => Some(AiKind::V0Heuristic),
            Difficulty::Medium => Some(AiKind::V1Negamax),
            Difficulty::Hard => Some(AiKind::V2Texel),
            Difficulty::Master => Some(AiKind::V3Patterns),
        }
    }

    pub(crate) fn search_config(self) -> SearchConfig {
        match self {
            Difficulty::Medium => SearchConfig {
                max_depth: 3,
                max_nodes: Some(15_000),
                endgame_threshold: 8,
                tt_bits: 12,
            },
            Difficulty::Hard => SearchConfig {
                max_depth: 4,
                max_nodes: Some(35_000),
                endgame_threshold: 9,
                tt_bits: 13,
            },
            _ => SearchConfig::playdate_default(),
        }
    }
}

/// Complete runtime state owned by the Playdate update callback.
pub(crate) struct PlaydateApp {
    pub(crate) screen: Screen,
    pub(crate) menu_selected: MenuItem,
    pub(crate) mode: GameMode,
    pub(crate) difficulty: Difficulty,
    pub(crate) game: Game,
    pub(crate) ai: Option<Box<dyn AiPlayer>>,
    /// Deferred 2-frame AI trigger so the human's move and "THINKING..." banner render first.
    pub(crate) ai_pending: bool,
    pub(crate) cursor_row: usize,
    pub(crate) cursor_col: usize,
    pub(crate) last_move: Option<(Piece, Coord)>,
    pub(crate) invalid_move_frames: u8,
    pub(crate) new_high_score: bool,
    pub(crate) high_scores: HighScoreTable,
    pub(crate) scores_scroll: usize,
    pub(crate) scores_action: HighScoresAction,
    pub(crate) scores_confirm_reset: bool,
    pub(crate) font_logo: *mut LCDFont,
    pub(crate) font_title: *mut LCDFont,
    pub(crate) font_body: *mut LCDFont,
    seed_counter: u64,
}

impl PlaydateApp {
    pub(crate) fn new(
        initial_seed: u64,
        high_scores: HighScoreTable,
        font_logo: *mut LCDFont,
        font_title: *mut LCDFont,
        font_body: *mut LCDFont,
    ) -> Self {
        Self {
            screen: Screen::Title,
            menu_selected: MenuItem::NewGame,
            mode: GameMode::Ollehto,
            difficulty: Difficulty::Medium,
            game: Game::with_mode(GameMode::Ollehto),
            ai: None,
            ai_pending: false,
            cursor_row: 3,
            cursor_col: 2,
            last_move: None,
            invalid_move_frames: 0,
            new_high_score: false,
            high_scores,
            scores_scroll: 0,
            scores_action: HighScoresAction::Back,
            scores_confirm_reset: false,
            font_logo,
            font_title,
            font_body,
            seed_counter: initial_seed.max(1),
        }
    }

    pub(crate) fn menu_up(&mut self) {
        self.menu_selected = self.menu_selected.prev();
    }

    pub(crate) fn menu_down(&mut self) {
        self.menu_selected = self.menu_selected.next();
    }

    pub(crate) fn menu_left(&mut self) {
        match self.menu_selected {
            MenuItem::GameMode => self.toggle_mode(),
            MenuItem::Difficulty => self.difficulty = self.difficulty.prev(),
            MenuItem::NewGame | MenuItem::HighScores => {}
        }
    }

    pub(crate) fn menu_right(&mut self) {
        match self.menu_selected {
            MenuItem::GameMode => self.toggle_mode(),
            MenuItem::Difficulty => self.difficulty = self.difficulty.next(),
            MenuItem::NewGame | MenuItem::HighScores => {}
        }
    }

    pub(crate) fn menu_confirm(&mut self) {
        match self.menu_selected {
            MenuItem::NewGame => self.start_new_game(),
            MenuItem::GameMode => self.toggle_mode(),
            MenuItem::Difficulty => self.difficulty = self.difficulty.next(),
            MenuItem::HighScores => self.open_high_scores(),
        }
    }

    pub(crate) fn open_high_scores(&mut self) {
        self.scores_scroll = 0;
        self.scores_action = HighScoresAction::Back;
        self.scores_confirm_reset = false;
        self.screen = Screen::HighScores;
    }

    pub(crate) fn scores_scroll_up(&mut self) {
        self.scores_confirm_reset = false;
        self.scores_scroll = self.scores_scroll.saturating_sub(1);
    }

    pub(crate) fn scores_scroll_down(&mut self) {
        self.scores_confirm_reset = false;
        self.scores_scroll = (self.scores_scroll + 1).min(SCORES_MAX_SCROLL);
    }

    pub(crate) fn scores_toggle_action(&mut self) {
        self.scores_confirm_reset = false;
        self.scores_action = match self.scores_action {
            HighScoresAction::Back => HighScoresAction::Reset,
            HighScoresAction::Reset => HighScoresAction::Back,
        };
    }

    pub(crate) fn scores_confirm(&mut self) {
        if self.scores_confirm_reset {
            self.high_scores.reset();
            self.high_scores.save_to_playdate();
            self.scores_confirm_reset = false;
            self.scores_action = HighScoresAction::Back;
            return;
        }
        match self.scores_action {
            HighScoresAction::Back => self.go_to_main_menu(),
            HighScoresAction::Reset => self.scores_confirm_reset = true,
        }
    }

    pub(crate) fn scores_cancel(&mut self) {
        if self.scores_confirm_reset {
            self.scores_confirm_reset = false;
        } else {
            self.go_to_main_menu();
        }
    }

    fn toggle_mode(&mut self) {
        self.mode = match self.mode {
            GameMode::Ollehto => GameMode::Reversi,
            GameMode::Reversi => GameMode::Ollehto,
        };
    }

    /// Start a fresh game with the currently selected `mode` and `difficulty`.
    pub(crate) fn start_new_game(&mut self) {
        self.game = Game::with_mode(self.mode);
        self.seed_counter = self.seed_counter.wrapping_add(0x9E37_79B9_7F4A_7C15);

        self.ai = self.difficulty.ai_kind().map(|kind| {
            kind.build_with_search_config(self.seed_counter, self.difficulty.search_config())
        });

        let (r, c) = if let Some(first) = self.game.current_turn().valid_moves.first() {
            let coord = first.coord();
            (coord.row, coord.col)
        } else {
            (3, 3)
        };
        self.cursor_row = r;
        self.cursor_col = c;
        self.last_move = None;
        self.invalid_move_frames = 0;
        self.new_high_score = false;
        self.ai_pending = self.is_ai_turn();
        self.screen = Screen::Playing;
    }

    /// Restart the current match using the same mode and difficulty.
    pub(crate) fn restart_game(&mut self) {
        self.start_new_game();
    }

    /// Leave the active board and return to the Main Menu screen.
    pub(crate) fn go_to_main_menu(&mut self) {
        self.ai_pending = false;
        self.invalid_move_frames = 0;
        self.scores_confirm_reset = false;
        self.screen = Screen::Title;
    }

    /// Move the 8x8 board cursor by `(dr, dc)` with wrap-around at edges (`0 <-> 7`).
    pub(crate) fn move_cursor(&mut self, dr: isize, dc: isize) {
        self.cursor_row = ((self.cursor_row as isize) + dr).rem_euclid(8) as usize;
        self.cursor_col = ((self.cursor_col as isize) + dc).rem_euclid(8) as usize;
        self.invalid_move_frames = 0;
    }

    /// Returns true if an AI opponent controls the active side to move.
    pub(crate) fn is_ai_turn(&self) -> bool {
        !self.game.is_game_over()
            && self.ai.is_some()
            && self.game.current_turn().player == Piece::White
    }

    /// Confirm the square under the cursor (or start a new game when on GameOver).
    pub(crate) fn confirm_cursor(&mut self) {
        if self.game.is_game_over() {
            self.restart_game();
            return;
        }
        if self.is_ai_turn() {
            return;
        }

        let player = self.game.current_turn().player;
        let coord = Coord {
            row: self.cursor_row,
            col: self.cursor_col,
        };
        match self.game.try_play(coord) {
            Ok(_) => {
                self.last_move = Some((player, coord));
                self.invalid_move_frames = 0;
                self.check_and_record_high_score();
                self.ai_pending = self.is_ai_turn();
            }
            Err(_) => {
                self.invalid_move_frames = 20;
            }
        }
    }

    /// Execute one AI move using a platform-provided time/stop predicate.
    pub(crate) fn run_ai_turn(&mut self, should_stop: &mut dyn FnMut() -> bool) {
        self.ai_pending = false;
        if !self.is_ai_turn() {
            return;
        }

        let player = self.game.current_turn().player;
        let chosen = if let Some(ai) = self.ai.as_mut() {
            ai.choose_move_with_stop(&self.game, should_stop)
        } else {
            None
        };

        if let Some(mv) = chosen {
            if self.game.try_play(mv).is_ok() {
                self.last_move = Some((player, mv));
                self.check_and_record_high_score();
            }
        }

        // If the human had no legal replies and was forced to pass, schedule the AI's next move
        // on the following frame so the player sees each AI placement clearly.
        self.ai_pending = self.is_ai_turn();
    }

    fn check_and_record_high_score(&mut self) {
        if self.ai.is_none() {
            return;
        }
        if self.game.outcome() != Some(GameOutcome::Winner(Piece::Black)) {
            return;
        }
        let player_discs = self.game.score().for_player(Piece::Black) as u8;
        let date = scores::current_date();
        if self
            .high_scores
            .record_win(self.mode, self.difficulty, player_discs, date)
        {
            self.new_high_score = true;
            self.high_scores.save_to_playdate();
        }
    }
}
