pub mod beat_tracker;
pub mod dsd;
pub mod dac_detector;
pub mod peq;
pub mod player_controller;
pub mod telemetry;

#[cfg(windows)]
pub mod wasapi_engine;
#[cfg(not(windows))]
pub mod wasapi_engine {
    #[derive(Debug, Clone)]
    pub enum StreamControlMsg { SetPaused(bool), SeekSecs(f64), Stop }
}
#[cfg(not(windows))]
pub mod macos_engine;
