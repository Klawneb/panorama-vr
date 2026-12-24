//! The key click. Generated once, then played with as little delay as Windows allows.
use windows::core::{Result, PCWSTR};
use windows::Win32::Media::Audio::XAudio2::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::Media::Audio::{AudioCategory_GameEffects, WAVEFORMATEX, WAVE_FORMAT_PCM};

const RATE: u32 = 48_000;

pub struct Clicker {
    // Voices belong to the engine, which has to outlive them.
    voices: Vec<IXAudio2SourceVoice>,
    _master: IXAudio2MasteringVoice,
    engine: IXAudio2,
    sample: Vec<i16>,
    count: usize,
    awake: bool,
}

fn sample() -> Vec<i16> {
    let mut noise = 0x2545_F491u32;
    (0..RATE / 25)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let hiss = noise as f32 / u32::MAX as f32 * 2.0 - 1.0;
            let tone = |hz: f32| (std::f32::consts::TAU * hz * t).sin();
            // A sharp tick on top of a soft thud.
            let v = 0.35 * hiss * (-t * 1400.0).exp() + 0.25 * tone(1900.0) * (-t * 420.0).exp() + 0.4 * tone(190.0) * (-t * 160.0).exp();
            (v * 0.9 * i16::MAX as f32) as i16
        })
        .collect()
}

impl Clicker {
    pub fn new() -> Result<Clicker> {
        unsafe {
            // Fine if this thread already did it.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut engine = None;
            XAudio2CreateWithVersionInfo(&mut engine, 0, XAUDIO2_DEFAULT_PROCESSOR, 0x0A00_0000)?;
            let engine: IXAudio2 = engine.unwrap();
            let mut master = None;
            engine.CreateMasteringVoice(&mut master, 0, 0, 0, PCWSTR::null(), None, AudioCategory_GameEffects)?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut voices = Vec::new();
            for _ in 0..4 {
                let mut v = None;
                engine.CreateSourceVoice(&mut v, &format, 0, 2.0, None, None, None)?;
                voices.push(v.unwrap());
            }
            engine.StopEngine();
            Ok(Clicker { voices, _master: master.unwrap(), engine, sample: sample(), count: 0, awake: false })
        }
    }

    /// Windows' audio costs CPU even when silent, so it only runs while a click might be needed.
    pub fn awake(&mut self, on: bool) {
        if std::mem::replace(&mut self.awake, on) == on {
            return;
        }
        unsafe {
            if on {
                let _ = self.engine.StartEngine();
            } else {
                self.engine.StopEngine();
            }
        }
    }

    pub fn play(&mut self, volume: f32) {
        if volume <= 0.0 {
            return;
        }
        self.count += 1;
        let voice = &self.voices[self.count % self.voices.len()];
        let buffer = XAUDIO2_BUFFER {
            Flags: XAUDIO2_END_OF_STREAM,
            AudioBytes: (self.sample.len() * 2) as u32,
            pAudioData: self.sample.as_ptr() as _,
            ..Default::default()
        };
        // Tiny pitch changes, so fast typing doesn't sound like a machine gun.
        let pitch = [1.0, 0.95, 1.04, 0.98, 1.02][self.count % 5];
        unsafe {
            let _ = voice.Stop(0, XAUDIO2_COMMIT_NOW);
            let _ = voice.FlushSourceBuffers();
            let _ = voice.SubmitSourceBuffer(&buffer, None);
            let _ = voice.SetFrequencyRatio(pitch, XAUDIO2_COMMIT_NOW);
            let _ = voice.SetVolume(volume, XAUDIO2_COMMIT_NOW);
            let _ = voice.Start(0, XAUDIO2_COMMIT_NOW);
        }
    }
}
