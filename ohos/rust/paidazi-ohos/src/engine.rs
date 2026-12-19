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
    log::info!("Paidazi OHOS host: starting majiang-app");
    // The app takes over logging via Bevy's LogPlugin (disabled here? no: the
    // host keeps its own log subscriber) and runs the winit event loop.
    majiang_app::run();
    log::info!("Paidazi Bevy app exited");
}
