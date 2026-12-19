//! Runs the Paidazi (Bevy) app on the XComponent surface.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

static STARTED: AtomicBool = AtomicBool::new(false);

pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    match thread::Builder::new()
        .name("paidazi-loop".to_owned())
        .spawn(run)
    {
        Ok(_) => log::info!("Started the Paidazi Bevy thread"),
        Err(error) => log::error!("Could not start the Bevy thread: {error}"),
    }
}

fn run() {
    // OHOS tablet visual defaults: these four effects are expensive on the
    // Maleoon GPU/driver and their 3D changes are subtle (menu DOF/bloom,
    // SSAO, contact shadows, panorama). Disabling them takes the play scene
    // from ~16-17 fps to ~20-23 fps and the menu from ~17-21 to ~24 fps.
    unsafe {
        for k in [
            "MJ3D_NO_SSAO",
            "MJ3D_NO_CONTACT",
            "MJ3D_NO_PANO",
            "MJ3D_NO_DOF",
        ] {
            std::env::set_var(k, "1");
        }
    }
    log::info!("Paidazi OHOS host: starting majiang-app");
    // The app takes over logging via Bevy's LogPlugin (disabled here? no: the
    // host keeps its own log subscriber) and runs the winit event loop.
    majiang_app::run();
    log::info!("Paidazi Bevy app exited");
}
