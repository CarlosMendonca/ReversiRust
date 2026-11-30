//! Per-frame Playdate update callback: button polling, 2-frame AI turn execution, and rendering.

use core::ffi::*;

use pd::ffi::*;

use crate::app::{PlaydateApp, Screen};
use crate::render;

/// Wall-clock budget per AI move in milliseconds so Playdate's watchdog never triggers.
const AI_THINK_BUDGET_MS: u32 = 250;

pub(crate) unsafe extern "C" fn update_handler(state: *mut c_void) -> c_int {
    let ptr: *mut PlaydateApp = state.cast();
    let app = ptr.as_mut().expect("missing PlaydateApp state");

    let mut current = PDButtons(0);
    let mut pushed = PDButtons(0);
    let mut released = PDButtons(0);
    unsafe { api!(system.getButtonState)(&mut current, &mut pushed, &mut released) };

    let up_pushed = (pushed.0 & PDButtons::kButtonUp.0) != 0;
    let down_pushed = (pushed.0 & PDButtons::kButtonDown.0) != 0;
    let left_pushed = (pushed.0 & PDButtons::kButtonLeft.0) != 0;
    let right_pushed = (pushed.0 & PDButtons::kButtonRight.0) != 0;
    let a_pushed = (pushed.0 & PDButtons::kButtonA.0) != 0;
    let b_pushed = (pushed.0 & PDButtons::kButtonB.0) != 0;

    match app.screen {
        Screen::Title => {
            if up_pushed {
                app.menu_up();
            } else if down_pushed {
                app.menu_down();
            }

            if left_pushed {
                app.menu_left();
            } else if right_pushed {
                app.menu_right();
            }

            if a_pushed {
                app.menu_confirm();
            }

            render::render(app);
            1
        }
        Screen::Playing => {
            if app.invalid_move_frames > 0 {
                app.invalid_move_frames -= 1;
            }

            if app.ai_pending {
                let start_ms = unsafe { api!(system.getCurrentTimeMilliseconds)() };
                app.run_ai_turn(&mut || {
                    let now_ms = unsafe { api!(system.getCurrentTimeMilliseconds)() };
                    now_ms.wrapping_sub(start_ms) >= AI_THINK_BUDGET_MS
                });
                render::render(app);
                return 1;
            }

            if b_pushed {
                app.go_to_main_menu();
                render::render(app);
                return 1;
            }

            if up_pushed {
                app.move_cursor(-1, 0);
            } else if down_pushed {
                app.move_cursor(1, 0);
            }
            if left_pushed {
                app.move_cursor(0, -1);
            } else if right_pushed {
                app.move_cursor(0, 1);
            }

            if a_pushed {
                app.confirm_cursor();
            }

            render::render(app);
            1
        }
        Screen::HighScores => {
            if b_pushed {
                app.scores_cancel();
            } else if a_pushed {
                app.scores_confirm();
            } else if up_pushed {
                app.scores_scroll_up();
            } else if down_pushed {
                app.scores_scroll_down();
            } else if left_pushed || right_pushed {
                app.scores_toggle_action();
            }
            render::render(app);
            1
        }
    }
}
