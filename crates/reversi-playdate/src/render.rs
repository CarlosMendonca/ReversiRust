//! 1-bit Playdate LCD renderer (400x240): 8x8 game board, HUD panel, and placeholder title screen.

use core::ffi::*;
use core::fmt::{self, Write};

use pd::ffi::*;
use reversi_core::{BoardSquare, Coord, GameMode, GameOutcome, GamePhase, Piece, TurnType};

use crate::app::{
    HighScoresAction, MenuItem, PlaydateApp, Screen, SCORES_MAX_SCROLL, SCORES_VISIBLE_ROWS,
};
use crate::scores::{HighScoreTable, NUM_SCORE_SLOTS};

const SCREEN_W: c_int = 400;
const SCREEN_H: c_int = 240;

// 8x8 board geometry on the left side: 8 * 28 = 224 px (outer grid spans 225 px inclusive).
const BOARD_X: c_int = 8;
const BOARD_Y: c_int = 7;
const CELL_SIZE: c_int = 28;
const BOARD_SIZE: c_int = CELL_SIZE * 8; // 224

// Right HUD column geometry (`x = 240..396`).
const HUD_X: c_int = 242;
const HUD_W: c_int = 152;
const HUD_RIGHT: c_int = HUD_X + HUD_W;

/// Fixed-capacity stack buffer for zero-allocation text formatting each frame.
struct StackStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackStr<N> {
    fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl<const N: usize> Write for StackStr<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        let take = bytes.len().min(avail);
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        Ok(())
    }
}

pub(crate) fn render(app: &PlaydateApp) {
    unsafe {
        api!(graphics.clear)(LCDSolidColor::kColorWhite as LCDColor);
        let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeCopy);
    }

    match app.screen {
        Screen::Title => {
            draw_title_screen(app);
        }
        Screen::Playing => {
            draw_board(app);
            draw_hud(app);
        }
        Screen::HighScores => {
            draw_high_scores_screen(app);
        }
    }
}

fn draw_board(app: &PlaydateApp) {
    let black = LCDSolidColor::kColorBlack as LCDColor;
    let white = LCDSolidColor::kColorWhite as LCDColor;

    // 2px outer border framing the 8x8 grid (grid lines sit at BOARD_X + 0..=8 * CELL_SIZE).
    unsafe {
        api!(graphics.drawRect)(BOARD_X - 1, BOARD_Y - 1, BOARD_SIZE + 3, BOARD_SIZE + 3, black);
        api!(graphics.drawRect)(BOARD_X, BOARD_Y, BOARD_SIZE + 1, BOARD_SIZE + 1, black);
    }

    // Interior grid lines.
    for i in 1..8 {
        let offset = i * CELL_SIZE;
        unsafe {
            api!(graphics.drawLine)(
                BOARD_X + offset,
                BOARD_Y,
                BOARD_X + offset,
                BOARD_Y + BOARD_SIZE,
                1,
                black,
            );
            api!(graphics.drawLine)(
                BOARD_X,
                BOARD_Y + offset,
                BOARD_X + BOARD_SIZE,
                BOARD_Y + offset,
                1,
                black,
            );
        }
    }

    // Legal move markers (shown only on human turns while game is active).
    let show_legal = !app.game.is_game_over() && !app.ai_pending && !app.is_ai_turn();
    if show_legal {
        for mv in &app.game.current_turn().valid_moves {
            let coord = mv.coord();
            let cx = BOARD_X + (coord.col as c_int) * CELL_SIZE;
            let cy = BOARD_Y + (coord.row as c_int) * CELL_SIZE;
            unsafe {
                api!(graphics.fillEllipse)(cx + 12, cy + 12, 5, 5, 0.0, 0.0, black);
            }
        }
    }

    // Pieces on the 8x8 board (27x27 interior per cell, 21x21 centered disc).
    let last_coord = app.last_move.map(|(_, c)| c);
    for row in 0..8 {
        for col in 0..8 {
            let coord = Coord { row, col };
            let cx = BOARD_X + (col as c_int) * CELL_SIZE;
            let cy = BOARD_Y + (row as c_int) * CELL_SIZE;
            let (_, sq) = app.game.board().get_coord_square_at(coord);
            match sq {
                BoardSquare::Played(Piece::Black) => unsafe {
                    api!(graphics.fillEllipse)(cx + 4, cy + 4, 21, 21, 0.0, 0.0, black);
                },
                BoardSquare::Played(Piece::White) => unsafe {
                    api!(graphics.fillEllipse)(cx + 4, cy + 4, 21, 21, 0.0, 0.0, white);
                    api!(graphics.drawEllipse)(cx + 4, cy + 4, 21, 21, 2, 0.0, 0.0, black);
                },
                BoardSquare::Unplayed | BoardSquare::OutOfBounds => {}
            }

            // Highlight the most recently placed move with 4 corner triangles.
            if last_coord == Some(coord) {
                unsafe {
                    api!(graphics.fillTriangle)(cx + 2, cy + 2, cx + 7, cy + 2, cx + 2, cy + 7, black);
                    api!(graphics.fillTriangle)(cx + 26, cy + 2, cx + 21, cy + 2, cx + 26, cy + 7, black);
                    api!(graphics.fillTriangle)(cx + 2, cy + 26, cx + 7, cy + 26, cx + 2, cy + 21, black);
                    api!(graphics.fillTriangle)(cx + 26, cy + 26, cx + 21, cy + 26, cx + 26, cy + 21, black);
                }
            }
        }
    }

    // Bold 2px selection cursor frame flush against all 4 interior edges (`cx+1..=cx+27`).
    if !app.game.is_game_over() {
        let cur_x = BOARD_X + (app.cursor_col as c_int) * CELL_SIZE;
        let cur_y = BOARD_Y + (app.cursor_row as c_int) * CELL_SIZE;
        unsafe {
            api!(graphics.drawRect)(cur_x + 1, cur_y + 1, CELL_SIZE - 1, CELL_SIZE - 1, black);
            api!(graphics.drawRect)(cur_x + 2, cur_y + 2, CELL_SIZE - 3, CELL_SIZE - 3, black);
        }
    }
}

fn draw_hud(app: &PlaydateApp) {
    let black = LCDSolidColor::kColorBlack as LCDColor;
    let white = LCDSolidColor::kColorWhite as LCDColor;

    // 1. Header: Game Mode & Difficulty.
    let mode_text: &[u8] = match app.mode {
        GameMode::Ollehto => b"OLLEHTO",
        GameMode::Reversi => b"REVERSI",
    };
    draw_text(app.font_title, mode_text, HUD_X, 6);
    draw_text(app.font_body, app.difficulty.hud_label().as_bytes(), HUD_X, 24);
    draw_divider(40);

    // 2. Current Turn (or Final Result Header).
    let turn_label: &[u8] = if app.game.is_game_over() {
        b"GAME OVER"
    } else {
        b"CURRENT TURN"
    };
    draw_text(app.font_body, turn_label, HUD_X, 45);

    if let Some(outcome) = app.game.outcome() {
        let winner_text: &[u8] = match outcome {
            GameOutcome::Winner(Piece::Black) => b"BLACK WINS!",
            GameOutcome::Winner(Piece::White) => b"WHITE WINS!",
            GameOutcome::Tie => b"TIE GAME!",
        };
        draw_text(app.font_title, winner_text, HUD_X, 61);
    } else {
        let player = app.game.current_turn().player;
        match player {
            Piece::Black => unsafe {
                api!(graphics.fillEllipse)(HUD_X, 62, 14, 14, 0.0, 0.0, black);
            },
            Piece::White => unsafe {
                api!(graphics.fillEllipse)(HUD_X, 62, 14, 14, 0.0, 0.0, white);
                api!(graphics.drawEllipse)(HUD_X, 62, 14, 14, 2, 0.0, 0.0, black);
            },
        }
        let side_text: &[u8] = match (player, app.ai.is_some()) {
            (Piece::Black, true) => b"BLACK (YOU)",
            (Piece::White, true) => b"WHITE (AI)",
            (Piece::Black, false) => b"BLACK",
            (Piece::White, false) => b"WHITE",
        };
        draw_text(app.font_body, side_text, HUD_X + 20, 63);
    }
    draw_divider(81);

    // 3. Live Score.
    draw_text(app.font_body, b"SCORE", HUD_X, 86);

    let black_score = app.game.score().for_player(Piece::Black);
    let white_score = app.game.score().for_player(Piece::White);

    unsafe {
        api!(graphics.fillEllipse)(HUD_X, 103, 10, 10, 0.0, 0.0, black);
    }
    draw_text(app.font_body, b"BLACK", HUD_X + 16, 102);
    let mut b_buf = StackStr::<8>::new();
    let _ = write!(b_buf, "{:2}", black_score);
    draw_text_right(app.font_body, b_buf.as_bytes(), HUD_RIGHT, 102);

    unsafe {
        api!(graphics.fillEllipse)(HUD_X, 119, 10, 10, 0.0, 0.0, white);
        api!(graphics.drawEllipse)(HUD_X, 119, 10, 10, 2, 0.0, 0.0, black);
    }
    draw_text(app.font_body, b"WHITE", HUD_X + 16, 118);
    let mut w_buf = StackStr::<8>::new();
    let _ = write!(w_buf, "{:2}", white_score);
    draw_text_right(app.font_body, w_buf.as_bytes(), HUD_RIGHT, 118);

    draw_divider(134);

    // 4. Last Played Move.
    draw_text(app.font_body, b"LAST MOVE", HUD_X, 139);
    let mut last_buf = StackStr::<12>::new();
    if let Some((who, coord)) = app.last_move {
        let side = match who {
            Piece::Black => 'B',
            Piece::White => 'W',
        };
        let col_ch = (b'A' + (coord.col as u8)) as char;
        let row_num = coord.row + 1;
        let _ = write!(last_buf, "{}: {}{}", side, col_ch, row_num);
    } else {
        let _ = write!(last_buf, "--");
    }
    draw_text_right(app.font_body, last_buf.as_bytes(), HUD_RIGHT, 139);

    // 5. Overall Game State Banner.
    let mut status_buf = StackStr::<32>::new();
    let (inverted, status_bytes): (bool, &[u8]) = if app.ai_pending {
        (true, b"AI THINKING...")
    } else if app.invalid_move_frames > 0 {
        (true, b"INVALID MOVE")
    } else if app.new_high_score {
        (true, b"NEW HIGH SCORE!")
    } else {
        match app.game.phase() {
            GamePhase::OpeningSetup { placed } => {
                let _ = write!(status_buf, "SETUP {}/4", placed + 1);
                (false, status_buf.as_bytes())
            }
            GamePhase::Playing(TurnType::AfterPass) => (true, b"TURN PASSED!"),
            GamePhase::Playing(TurnType::Initial | TurnType::Regular) => {
                if app.ai.is_some() {
                    (false, b"YOUR MOVE")
                } else {
                    (false, b"PLAYING")
                }
            }
            GamePhase::GameOver(GameOutcome::Winner(Piece::Black)) => (true, b"BLACK WINS!"),
            GamePhase::GameOver(GameOutcome::Winner(Piece::White)) => (true, b"WHITE WINS!"),
            GamePhase::GameOver(GameOutcome::Tie) => (true, b"TIE GAME!"),
        }
    };

    let box_y = 157;
    let box_h = 26;
    if inverted {
        unsafe {
            api!(graphics.fillRect)(HUD_X, box_y, HUD_W, box_h, black);
            let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeFillWhite);
        }
        draw_text_centered(app.font_body, status_bytes, HUD_X, HUD_W, box_y + 7);
        unsafe {
            let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeCopy);
        }
    } else {
        unsafe {
            api!(graphics.drawRect)(HUD_X, box_y, HUD_W, box_h, black);
        }
        draw_text_centered(app.font_body, status_bytes, HUD_X, HUD_W, box_y + 7);
    }

    draw_divider(190);

    // 6. Controls Legend.
    let action_hint: &[u8] = if app.game.is_game_over() {
        b"A: NEW GAME"
    } else {
        b"A: PLACE DISC"
    };
    draw_text(app.font_body, action_hint, HUD_X, 198);
    draw_text(app.font_body, b"B: MAIN MENU", HUD_X, 215);
}

fn draw_mini_disc_emblem(x: c_int, y: c_int) {
    let black = LCDSolidColor::kColorBlack as LCDColor;
    let white = LCDSolidColor::kColorWhite as LCDColor;
    // 2x2 iconic center cross: White on TL/BR, Black on TR/BL.
    unsafe {
        api!(graphics.fillEllipse)(x, y, 13, 13, 0.0, 0.0, white);
        api!(graphics.drawEllipse)(x, y, 13, 13, 2, 0.0, 0.0, black);
        api!(graphics.fillEllipse)(x + 15, y, 13, 13, 0.0, 0.0, black);
        api!(graphics.fillEllipse)(x, y + 15, 13, 13, 0.0, 0.0, black);
        api!(graphics.fillEllipse)(x + 15, y + 15, 13, 13, 0.0, 0.0, white);
        api!(graphics.drawEllipse)(x + 15, y + 15, 13, 13, 2, 0.0, 0.0, black);
    }
}

fn draw_title_screen(app: &PlaydateApp) {
    let black = LCDSolidColor::kColorBlack as LCDColor;
    let white = LCDSolidColor::kColorWhite as LCDColor;

    // Outer frame.
    unsafe {
        api!(graphics.drawRect)(6, 6, SCREEN_W - 12, SCREEN_H - 12, black);
        api!(graphics.drawRect)(8, 8, SCREEN_W - 16, SCREEN_H - 16, black);
    }

    // Top title banner with flanking 2x2 disc emblems.
    draw_mini_disc_emblem(24, 21);
    draw_mini_disc_emblem(SCREEN_W - 24 - 28, 21);

    let logo_font = if !app.font_logo.is_null() {
        app.font_logo
    } else {
        app.font_title
    };
    draw_text_centered(logo_font, b"REVERSI", 0, SCREEN_W, 16);
    draw_text_centered(app.font_body, b"OLLEHTO & CLASSIC REVERSI", 0, SCREEN_W, 44);

    unsafe {
        api!(graphics.drawLine)(20, 64, SCREEN_W - 20, 64, 1, black);
    }

    // 4-item vertical main menu.
    const MENU_X: c_int = 28;
    const MENU_W: c_int = SCREEN_W - 56;
    const MENU_RIGHT: c_int = MENU_X + MENU_W - 12;
    const ROW_H: c_int = 26;
    const ROW_STRIDE: c_int = 30;
    const MENU_Y: c_int = 74;

    for (idx, &item) in MenuItem::ALL.iter().enumerate() {
        let y = MENU_Y + (idx as c_int) * ROW_STRIDE;
        let selected = app.menu_selected == item;

        if selected {
            unsafe {
                api!(graphics.fillRect)(MENU_X, y, MENU_W, ROW_H, black);
                api!(graphics.fillTriangle)(
                    MENU_X + 10,
                    y + 7,
                    MENU_X + 10,
                    y + 19,
                    MENU_X + 18,
                    y + 13,
                    white,
                );
                let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeFillWhite);
            }
        } else {
            unsafe {
                let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeCopy);
            }
        }

        let label: &[u8] = match item {
            MenuItem::NewGame => b"NEW GAME",
            MenuItem::GameMode => b"GAME MODE",
            MenuItem::Difficulty => b"DIFFICULTY",
            MenuItem::HighScores => b"HIGH SCORES",
        };
        draw_text(app.font_body, label, MENU_X + 26, y + 7);

        let mut val_buf = StackStr::<32>::new();
        match item {
            MenuItem::NewGame => {
                let _ = write!(val_buf, "PLAY >");
            }
            MenuItem::GameMode => {
                let mode_name = match app.mode {
                    GameMode::Ollehto => "OLLEHTO",
                    GameMode::Reversi => "REVERSI",
                };
                let _ = write!(val_buf, "< {} >", mode_name);
            }
            MenuItem::Difficulty => {
                let _ = write!(val_buf, "< {} >", app.difficulty.hud_label());
            }
            MenuItem::HighScores => {
                let _ = write!(val_buf, "VIEW >");
            }
        }
        draw_text_right(app.font_body, val_buf.as_bytes(), MENU_RIGHT, y + 7);

        if selected {
            unsafe {
                let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeCopy);
            }
        }
    }

    // Bottom context-sensitive footer hint.
    unsafe {
        api!(graphics.drawLine)(20, 202, SCREEN_W - 20, 202, 1, black);
    }
    let hint: &[u8] = match app.menu_selected {
        MenuItem::NewGame => b"A: START   |   UP/DOWN: MOVE",
        MenuItem::GameMode => match app.mode {
            GameMode::Ollehto => b"L/R: CHANGE  |  4 DISCS PRE-PLACED",
            GameMode::Reversi => b"L/R: CHANGE  |  FREE 4-DISC SETUP",
        },
        MenuItem::Difficulty => b"L/R: CHANGE  |  5 AI TIERS + 2P",
        MenuItem::HighScores => b"A: VIEW BEST SCORES",
    };
    draw_text_centered(app.font_body, hint, 0, SCREEN_W, 211);
}

fn draw_high_scores_screen(app: &PlaydateApp) {
    let black = LCDSolidColor::kColorBlack as LCDColor;

    // Outer double border.
    unsafe {
        api!(graphics.drawRect)(6, 6, SCREEN_W - 12, SCREEN_H - 12, black);
        api!(graphics.drawRect)(8, 8, SCREEN_W - 16, SCREEN_H - 16, black);
    }

    // Header + scroll position readout.
    draw_text(app.font_title, b"HIGH SCORES", 18, 12);
    let first_row = app.scores_scroll + 1;
    let last_row = (app.scores_scroll + SCORES_VISIBLE_ROWS).min(NUM_SCORE_SLOTS);
    let mut range_buf = StackStr::<16>::new();
    let _ = write!(range_buf, "{}-{} / {}", first_row, last_row, NUM_SCORE_SLOTS);
    draw_text_right(app.font_body, range_buf.as_bytes(), 382, 16);

    unsafe {
        api!(graphics.drawLine)(16, 35, SCREEN_W - 16, 35, 1, black);
    }

    // Table column headers.
    const COL_MODE: c_int = 18;
    const COL_DIFF: c_int = 92;
    const COL_SCORE_RIGHT: c_int = 266;
    const COL_DATE_RIGHT: c_int = 372;

    draw_text(app.font_body, b"MODE", COL_MODE, 40);
    draw_text(app.font_body, b"DIFFICULTY", COL_DIFF, 40);
    draw_text_right(app.font_body, b"BEST", COL_SCORE_RIGHT, 40);
    draw_text_right(app.font_body, b"DATE", COL_DATE_RIGHT, 40);

    unsafe {
        api!(graphics.drawLine)(16, 55, SCREEN_W - 16, 55, 1, black);
    }

    // Scrollable rows (6 visible at a time out of 10).
    const ROWS_TOP: c_int = 59;
    const ROW_H: c_int = 20;

    for vis_idx in 0..SCORES_VISIBLE_ROWS {
        let idx = app.scores_scroll + vis_idx;
        if idx >= NUM_SCORE_SLOTS {
            break;
        }
        let y = ROWS_TOP + (vis_idx as c_int) * ROW_H;
        let (mode, diff) = HighScoreTable::row_meta(idx);
        let entry = app.high_scores.entry(idx);

        let mode_str: &[u8] = match mode {
            GameMode::Ollehto => b"OLLEHTO",
            GameMode::Reversi => b"REVERSI",
        };
        draw_text(app.font_body, mode_str, COL_MODE, y + 3);
        draw_text(app.font_body, diff.hud_label().as_bytes(), COL_DIFF, y + 3);

        let mut score_buf = StackStr::<12>::new();
        let mut date_buf = StackStr::<16>::new();
        if entry.is_set() {
            let _ = write!(score_buf, "{}/64", entry.score);
            let _ = write!(
                date_buf,
                "{:04}-{:02}-{:02}",
                entry.date.year, entry.date.month, entry.date.day
            );
        } else {
            let _ = write!(score_buf, "--");
            let _ = write!(date_buf, "----");
        }
        draw_text_right(app.font_body, score_buf.as_bytes(), COL_SCORE_RIGHT, y + 3);
        draw_text_right(app.font_body, date_buf.as_bytes(), COL_DATE_RIGHT, y + 3);
    }

    // Vertical scrollbar on the right edge of the table.
    const SB_X: c_int = 379;
    const SB_Y: c_int = ROWS_TOP;
    const SB_W: c_int = 5;
    const SB_H: c_int = (SCORES_VISIBLE_ROWS as c_int) * ROW_H - 2;
    let thumb_h = (SB_H * (SCORES_VISIBLE_ROWS as c_int)) / (NUM_SCORE_SLOTS as c_int);
    let thumb_y = if SCORES_MAX_SCROLL > 0 {
        SB_Y + ((SB_H - thumb_h) * (app.scores_scroll as c_int)) / (SCORES_MAX_SCROLL as c_int)
    } else {
        SB_Y
    };
    unsafe {
        api!(graphics.drawRect)(SB_X, SB_Y, SB_W, SB_H, black);
        api!(graphics.fillRect)(SB_X, thumb_y, SB_W, thumb_h, black);
        api!(graphics.drawLine)(16, 183, SCREEN_W - 16, 183, 1, black);
    }

    // Bottom action bar (or reset confirmation banner).
    const BTN_Y: c_int = 192;
    const BTN_H: c_int = 28;
    if app.scores_confirm_reset {
        unsafe {
            api!(graphics.fillRect)(18, BTN_Y, SCREEN_W - 36, BTN_H, black);
            let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeFillWhite);
        }
        draw_text_centered(
            app.font_body,
            b"RESET ALL SCORES?   A: YES   B: NO",
            18,
            SCREEN_W - 36,
            BTN_Y + 8,
        );
        unsafe {
            let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeCopy);
        }
    } else {
        draw_action_button(
            app.font_body,
            18,
            BTN_Y,
            176,
            BTN_H,
            b"BACK TO MENU",
            app.scores_action == HighScoresAction::Back,
        );
        draw_action_button(
            app.font_body,
            206,
            BTN_Y,
            176,
            BTN_H,
            b"RESET SCORES",
            app.scores_action == HighScoresAction::Reset,
        );
    }
}

fn draw_action_button(
    font: *mut LCDFont,
    x: c_int,
    y: c_int,
    w: c_int,
    h: c_int,
    label: &[u8],
    selected: bool,
) {
    let black = LCDSolidColor::kColorBlack as LCDColor;
    if selected {
        unsafe {
            api!(graphics.fillRect)(x, y, w, h, black);
            let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeFillWhite);
        }
        draw_text_centered(font, label, x, w, y + 8);
        unsafe {
            let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeCopy);
        }
    } else {
        unsafe {
            api!(graphics.drawRect)(x, y, w, h, black);
        }
        draw_text_centered(font, label, x, w, y + 8);
    }
}

fn draw_divider(y: c_int) {
    let black = LCDSolidColor::kColorBlack as LCDColor;
    unsafe {
        api!(graphics.drawLine)(HUD_X, y, HUD_RIGHT, y, 1, black);
    }
}

fn draw_text(font: *mut LCDFont, text: &[u8], x: c_int, y: c_int) {
    unsafe {
        if !font.is_null() {
            api!(graphics.setFont)(font);
        }
        api!(graphics.drawText)(
            text.as_ptr() as *const c_void,
            text.len(),
            PDStringEncoding::kUTF8Encoding,
            x,
            y,
        );
    }
}

fn measure_text(font: *mut LCDFont, text: &[u8]) -> c_int {
    if font.is_null() {
        return (text.len() as c_int) * 7;
    }
    unsafe {
        api!(graphics.getTextWidth)(
            font,
            text.as_ptr() as *const c_void,
            text.len(),
            PDStringEncoding::kUTF8Encoding,
            0,
        )
    }
}

fn draw_text_centered(font: *mut LCDFont, text: &[u8], box_x: c_int, box_w: c_int, y: c_int) {
    let w = measure_text(font, text);
    let x = box_x + ((box_w - w) / 2).max(0);
    draw_text(font, text, x, y);
}

fn draw_text_right(font: *mut LCDFont, text: &[u8], right_x: c_int, y: c_int) {
    let w = measure_text(font, text);
    draw_text(font, text, right_x - w, y);
}
