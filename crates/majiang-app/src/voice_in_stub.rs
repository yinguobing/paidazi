//! HarmonyOS first cut: no microphone recorder (cpal has no OHOS backend).

use bevy::prelude::Resource;

#[derive(Resource)]
pub struct Recorder {
    pub ready: bool,
}

impl Recorder {
    pub fn new() -> Self {
        Self { ready: false }
    }

    pub fn start(&self) {}

    pub fn stop(&self) -> Option<Vec<u8>> {
        None
    }

    pub fn recording(&self) -> bool {
        false
    }
}
