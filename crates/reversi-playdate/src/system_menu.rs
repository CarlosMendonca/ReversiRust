//! Hardware Playdate system-menu callbacks ("Restart" and "Main Menu").

use core::ffi::c_void;

use crate::app::PlaydateApp;

pub(crate) unsafe extern "C" fn on_restart_pressed(userdata: *mut c_void) {
    let ptr: *mut PlaydateApp = userdata.cast();
    let app = unsafe { ptr.as_mut().expect("missing PlaydateApp state") };
    app.restart_game();
}

pub(crate) unsafe extern "C" fn on_main_menu_pressed(userdata: *mut c_void) {
    let ptr: *mut PlaydateApp = userdata.cast();
    let app = unsafe { ptr.as_mut().expect("missing PlaydateApp state") };
    app.go_to_main_menu();
}
