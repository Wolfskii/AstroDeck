//! Plays decoded Spotify audio on the output that is the system's default right now.
use astrodeck_audio::{rodio, Output, Pick, CHECK_EVERY};
use librespot_playback::{
    audio_backend::{Sink, SinkError, SinkResult},
    convert::Converter,
    decoder::AudioPacket,
    NUM_CHANNELS, SAMPLE_RATE,
};
use std::{
    collections::VecDeque,
    thread,
    time::{Duration, Instant},
};

/// Packets handed to the output ahead of time, about half a second.
const AHEAD: usize = 26;
const DRAIN_LIMIT: Duration = Duration::from_secs(2);

pub struct Speaker {
    pick: Pick,
    open: Option<(rodio::Sink, Output)>,
    /// The packets that may still have to be played, to repeat them on another output.
    ahead: VecDeque<Vec<f32>>,
    tried: Option<Instant>,
}

impl Speaker {
    pub fn new(pick: Pick) -> Self {
        Self { pick, open: None, ahead: VecDeque::new(), tried: None }
    }

    fn waiting(&self) -> usize {
        self.open.as_ref().map_or(0, |(sink, _)| sink.len())
    }

    fn append(sink: &rodio::Sink, samples: Vec<f32>) {
        sink.append(rodio::buffer::SamplesBuffer::new(
            rodio::ChannelCount::from(NUM_CHANNELS),
            SAMPLE_RATE,
            samples,
        ));
    }

    /// Goes to the current default output, with what the previous one had not played yet.
    fn follow(&mut self) {
        let stay = self.open.as_mut().is_some_and(|(_, output)| !output.moved());
        if stay || self.tried.is_some_and(|at| at.elapsed() < CHECK_EVERY) {
            return;
        }
        let waiting = self.waiting().min(self.ahead.len());
        match Output::open(self.pick) {
            Ok(output) => {
                let sink = rodio::Sink::connect_new(output.mixer());
                self.ahead.drain(..self.ahead.len() - waiting);
                for samples in &self.ahead {
                    Self::append(&sink, samples.clone());
                }
                self.open = Some((sink, output));
                self.tried = None;
            }
            Err(error) => {
                log::warn!("{error}");
                self.tried = Some(Instant::now());
                if self.open.as_ref().is_some_and(|(_, output)| output.is_broken()) {
                    self.open = None;
                }
            }
        }
    }
}

impl Sink for Speaker {
    fn start(&mut self) -> SinkResult<()> {
        self.follow();
        if let Some((sink, _)) = &self.open {
            sink.play();
        }
        Ok(())
    }

    fn stop(&mut self) -> SinkResult<()> {
        let since = Instant::now();
        while self.waiting() > 0 && since.elapsed() < DRAIN_LIMIT {
            thread::sleep(Duration::from_millis(10));
            self.follow();
        }
        if let Some((sink, _)) = &self.open {
            sink.pause();
        }
        Ok(())
    }

    fn write(&mut self, packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        let samples = packet.samples().map_err(|error| SinkError::OnWrite(error.to_string()))?;
        let samples = converter.f64_to_f32(samples);
        self.follow();
        let Some((sink, _)) = &self.open else {
            // Without any output the song goes on in silence, at its own pace.
            let frames = samples.len() as f64 / f64::from(NUM_CHANNELS);
            thread::sleep(Duration::from_secs_f64(frames / f64::from(SAMPLE_RATE)));
            return Ok(());
        };
        Self::append(sink, samples.clone());
        self.ahead.push_back(samples);
        while self.ahead.len() > AHEAD + 2 {
            self.ahead.pop_front();
        }
        while self.waiting() > AHEAD {
            thread::sleep(Duration::from_millis(10));
            self.follow();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use astrodeck_audio::rodio::cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
        Device,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    static CHOSEN: AtomicUsize = AtomicUsize::new(0);

    fn chosen() -> Option<Device> {
        cpal::default_host().output_devices().ok()?.nth(CHOSEN.load(Ordering::Relaxed))
    }

    #[test]
    #[ignore = "needs two audio outputs"]
    fn music_moves_to_the_new_default_output() {
        let mut speaker = Speaker::new(chosen);
        let mut converter = Converter::new(None);
        // Packets of a tenth of a second, without sound.
        let packet = || AudioPacket::Samples(vec![0.0; SAMPLE_RATE as usize / 10 * 2]);
        speaker.start().unwrap();
        let first = chosen().unwrap().name().unwrap();
        for _ in 0..8 {
            speaker.write(packet(), &mut converter).unwrap();
        }
        CHOSEN.store(1, Ordering::Relaxed);
        assert_ne!(first, chosen().unwrap().name().unwrap());
        thread::sleep(CHECK_EVERY);
        let before = speaker.waiting();
        speaker.follow();
        assert!((1..=before).contains(&speaker.waiting()), "{before} {}", speaker.waiting());
        let since = Instant::now();
        speaker.stop().unwrap();
        assert_eq!(speaker.waiting(), 0);
        assert!(since.elapsed() < Duration::from_secs(1));
    }
}
