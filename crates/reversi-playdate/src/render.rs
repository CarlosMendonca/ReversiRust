//! 1-bit Playdate LCD renderer (400x240): 8x8 game board, HUD panel, and placeholder title screen.

use core::ffi::*;
use core::fmt::{self, Write};

use pd::ffi::*;
use reversi_core::{BoardSquare, Coord, GameMode, GameOutcome, GamePhase, Piece, TurnType};

use crate::app::{PlaydateApp, Screen};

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
        Screen::Playing => {
            draw_board(app);
            draw_hud(app);
        }
        Screen::Title | Screen::HighScores => {
            draw_title_placeholder(app);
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

            // Highlight the most recently placed move with 4 corner triangles + a center pip.
            if last_coord == Some(coord) {
                let pip_color = match sq {
                    BoardSquare::Played(Piece::Black) => white,
                    BoardSquare::Played(Piece::White) => black,
                    _ => black,
                };
                unsafe {
                    api!(graphics.fillTriangle)(cx + 2, cy + 2, cx + 7, cy + 2, cx + 2, cy + 7, black);
                    api!(graphics.fillTriangle)(cx + 26, cy + 2, cx + 21, cy + 2, cx + 26, cy + 7, black);
                    api!(graphics.fillTriangle)(cx + 2, cy + 26, cx + 7, cy + 26, cx + 2, cy + 21, black);
                    api!(graphics.fillTriangle)(cx + 26, cy + 26, cx + 21, cy + 26, cx + 26, cy + 21, black);
                    api!(graphics.fillRect)(cx + 12, cy + 12, 5, 5, pip_color);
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

fn draw_title_placeholder(app: &PlaydateApp) {
    let black = LCDSolidColor::kColorBlack as LCDColor;
    unsafe {
        api!(graphics.drawRect)(16, 16, SCREEN_W - 32, SCREEN_H - 32, black);
        api!(graphics.drawRect)(18, 18, SCREEN_W - 36, SCREEN_H - 36, black);
    }

    draw_text_centered(app.font_title, b"REVERSI / OLLEHTO", 0, SCREEN_W, 52);
    draw_text_centered(app.font_body, b"MAIN MENU (PHASE 2 COMING SOON)", 0, SCREEN_W, 82);

    let mut mode_buf = StackStr::<32>::new();
    let mode_name = match app.mode {
        GameMode::Ollehto => "OLLEHTO",
        GameMode::Reversi => "REVERSI",
    };
    let _ = write!(mode_buf, "MODE: {}", mode_name);
    draw_text_centered(app.font_body, mode_buf.as_bytes(), 0, SCREEN_W, 118);

    let mut diff_buf = StackStr::<32>::new();
    let _ = write!(diff_buf, "LEVEL: {}", app.difficulty.hud_label());
    draw_text_centered(app.font_body, diff_buf.as_bytes(), 0, SCREEN_W, 138);

    unsafe {
        api!(graphics.fillRect)(110, 174, 180, 28, black);
        let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeFillWhite);
    }
    draw_text_centered(app.font_body, b"PRESS A TO PLAY", 110, 180, 182);
    unsafe {
        let _ = api!(graphics.setDrawMode)(LCDBitmapDrawMode::kDrawModeCopy);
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
