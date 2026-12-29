//! The speaker output of the built-in players. It follows the system: when another output becomes
//! the default while music plays, the music moves there.
pub use rodio;

use rodio::{
    cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
        Device, SampleRate, StreamError,
    },
    mixer::Mixer,
    OutputStream, OutputStreamBuilder,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// How often to look whether another output became the default.
pub const CHECK_EVERY: Duration = Duration::from_millis(500);
/// Music is 44.1 kHz, so an output that takes that needs no conversion.
const MUSIC_RATE: SampleRate = SampleRate(44_100);

/// Finds the output to play on.
pub type Pick = fn() -> Option<Device>;

pub fn default_output() -> Option<Device> {
    cpal::default_host().default_output_device()
}

pub struct Output {
    stream: OutputStream,
    device: Device,
    pick: Pick,
    /// The device went away or changed its format.
    broken: Arc<AtomicBool>,
    checked: Instant,
}

impl Output {
    pub fn open(pick: Pick) -> Result<Self, String> {
        let device = pick().ok_or("There is no audio output.")?;
        let broken = Arc::new(AtomicBool::new(false));
        let report = {
            let broken = broken.clone();
            move |error: StreamError| {
                if !broken.swap(true, Ordering::Relaxed) {
                    log::warn!("Audio output stopped: {error}");
                }
            }
        };
        let stream = stereo(&device)
            .and_then(|config| {
                OutputStreamBuilder::default()
                    .with_device(device.clone())
                    .with_config(&config.config())
                    .with_sample_format(config.sample_format())
                    .with_error_callback(report.clone())
                    .open_stream()
                    .ok()
            })
            .map_or_else(
                || {
                    OutputStreamBuilder::from_device(device.clone())?
                        .with_error_callback(report)
                        .open_stream_or_fallback()
                },
                Ok,
            );
        let mut stream = stream.map_err(|error| format!("Audio output could not be opened: {error}"))?;
        stream.log_on_drop(false);
        log::info!("Playing on {}", device.name().as_deref().unwrap_or("an unnamed output"));
        Ok(Self { stream, device, pick, broken, checked: Instant::now() })
    }

    pub fn mixer(&self) -> &Mixer {
        self.stream.mixer()
    }

    pub fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Relaxed)
    }

    /// Whether the music should move to a newly opened output. Cheap enough to ask all the time.
    pub fn moved(&mut self) -> bool {
        if self.checked.elapsed() < CHECK_EVERY {
            return false;
        }
        self.checked = Instant::now();
        self.is_broken() || (self.pick)().is_some_and(|device| !same(&device, &self.device))
    }
}

/// A stereo format of the device, at the rate of the music when it has that. The list of formats
/// starts with 8 bits, in which quiet music disappears, so only the usual sample format counts.
fn stereo(device: &Device) -> Option<cpal::SupportedStreamConfig> {
    let usual = device.default_output_config().ok()?;
    let ranges: Vec<_> = device
        .supported_output_configs()
        .ok()?
        .filter(|range| range.channels() == 2 && range.sample_format() == usual.sample_format())
        .collect();
    let at = |rate| ranges.iter().find_map(|range| (*range).try_with_sample_rate(rate));
    at(MUSIC_RATE).or_else(|| at(usual.sample_rate()))
}

/// Two outputs can have the same name, so compare what Windows calls them.
#[cfg(windows)]
fn same(a: &Device, b: &Device) -> bool {
    use cpal::platform::DeviceInner::Wasapi;
    let (Wasapi(a), Wasapi(b)) = (a.as_inner(), b.as_inner());
    a == b
}

#[cfg(not(windows))]
fn same(a: &Device, b: &Device) -> bool {
    a.name().ok() == b.name().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs an audio output"]
    fn quiet_music_survives_the_sample_format() {
        for device in cpal::default_host().output_devices().unwrap() {
            let usual = device.default_output_config().unwrap().sample_format();
            if let Some(config) = stereo(&device) {
                assert_eq!(config.sample_format(), usual);
            }
        }
        let output = Output::open(default_output).unwrap();
        assert!(output.stream.config().sample_format().sample_size() >= 2);
    }
}
