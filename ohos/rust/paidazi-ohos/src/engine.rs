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
    // OHOS tablet visual defaults: SSAO, contact shadows, panorama, menu
    // DOF/bloom, FXAA, tile clearcoat and tile-body normal maps are expensive
    // on this GPU and visually minor on a small screen. The surface is
    // rendered at 960x640 and upscaled by ArkUI (33.33% XComponent).
    unsafe {
        for k in [
            "MJ3D_NO_SSAO",
            "MJ3D_NO_CONTACT",
            "MJ3D_NO_PANO",
            "MJ3D_NO_DOF",
        ] {
            std::env::set_var(k, "1");
        }
        std::env::set_var("MJ3D_IVORY_CC", "0");
        std::env::set_var("MJ3D_BODY_SURFACE", "0");
        std::env::set_var("MJ3D_LITE_TABLE", "1");
        std::env::set_var("MJ3D_MERGE_TILES", "1");
    }
    log::info!("Paidazi OHOS host: starting majiang-app");
    // Tell Game Service Kit that this is a game and request the high resource
    // tier for the gameplay scene. Optional; fails quietly when unavailable.
    crate::game_performance::start();
    // The app takes over logging via Bevy's LogPlugin (disabled here? no: the
    // host keeps its own log subscriber) and runs the winit event loop.
    majiang_app::run();
    log::info!("Paidazi Bevy app exited");
}
