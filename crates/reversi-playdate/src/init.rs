//! Playdate entry point (`event_handler`), font loading, and system menu registration.

use alloc::boxed::Box;
use core::ffi::*;
use core::ptr::NonNull;

use pd::ffi::*;
use pd::EventLoopCtrl;

use crate::app::PlaydateApp;
use crate::scores::HighScoreTable;
use crate::system_menu::{on_main_menu_pressed, on_restart_pressed};
use crate::update::update_handler;

// Keep `ll_symbols!()` in the same module/CGU as `event_handler` so GNU ld always extracts
// `_exit`, `_kill`, `_getpid`, `__exidx_start`, and `__exidx_end` from the staticlib archive
// before resolving `libgcc.a` / `libc.a` in debug ARM builds.
ll_symbols!();

fn load_system_font(path: &CStr) -> *mut LCDFont {
    let mut err: *const c_char = core::ptr::null();
    let font = unsafe { api!(graphics.loadFont)(path.as_ptr(), &mut err) };
    if font.is_null() {
        println!("reversi-playdate: failed to load font");
    }
    font
}

#[no_mangle]
fn event_handler(_api: NonNull<PlaydateAPI>, event: PDSystemEvent, _arg: u32) -> EventLoopCtrl {
    match event {
        PDSystemEvent::kEventInit => {
            println!("reversi-playdate: init");

            unsafe { api!(display.setRefreshRate)(30.0) };

            let font_logo = load_system_font(c"/System/Fonts/Roobert-20-Medium.pft");
            let font_title = load_system_font(c"/System/Fonts/Asheville-Sans-14-Bold.pft");
            let font_body = load_system_font(c"/System/Fonts/Roobert-10-Bold.pft");
            if !font_body.is_null() {
                unsafe { api!(graphics.setFont)(font_body) };
            }

            let seed = unsafe { api!(system.getCurrentTimeMilliseconds)() } as u64;
            let high_scores = HighScoreTable::load_from_playdate();
            let state = Box::into_raw(Box::new(PlaydateApp::new(
                seed,
                high_scores,
                font_logo,
                font_title,
                font_body,
            )));

            unsafe {
                api!(system.addMenuItem)(
                    c"Restart".as_ptr(),
                    Some(on_restart_pressed),
                    state as *mut c_void,
                );
                api!(system.addMenuItem)(
                    c"Main Menu".as_ptr(),
                    Some(on_main_menu_pressed),
                    state as *mut c_void,
                );
                api!(system.setUpdateCallback)(Some(update_handler), state as *mut c_void);
            }
        }
        PDSystemEvent::kEventResume => {}
        _ => {}
    }

    EventLoopCtrl::Continue
}
