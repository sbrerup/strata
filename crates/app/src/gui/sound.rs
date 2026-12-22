//! Sounds of placed and broken blocks, made by formula and played beside the window.
//!
//! A thread of its own opens the device and makes the sounds, so no frame waits for either.
//! The device only mixes what is ready.

use super::editor::Editor;
use super::widgets::COLLECT;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use strata_core::Id;

/// Sounds at the same time. More than that are left out.
const VOICES: usize = 3;
const RATE: u32 = 48_000;
/// Without a sound for so long, the device may rest and the computer may sleep.
const QUIET: Duration = Duration::from_secs(20);

#[derive(Debug, Default)]
pub struct Sounds {
    worker: Option<Sender<Order>>,
    count: u32,
}
#[derive(Clone, Copy, Debug)]
enum Order {
    /// Have the device open before the first sound.
    Ready,
    Strike {
        block: Id,
        remove: bool,
        count: u32,
    },
}

/// Tests never make a sound.
fn silent() -> bool {
    cfg!(test) || COLLECT.load(Relaxed)
}
fn send(ed: &mut Editor, order: Order) {
    if silent() || !ed.settings.flag("sound", true) {
        return;
    }
    let worker = ed.sounds.worker.get_or_insert_with(|| {
        let (send, orders) = channel();
        // Without a thread it stays quiet, which stops nobody from building.
        let _ = std::thread::Builder::new().name("sound".into()).spawn(move || work(&orders));
        send
    });
    if worker.send(order).is_err() {
        ed.sounds.worker = None;
    }
}
pub fn play(ed: &mut Editor, block: Id, remove: bool) {
    if !block.is_air() {
        ed.sounds.count = ed.sounds.count.wrapping_add(1);
        let count = ed.sounds.count;
        send(ed, Order::Strike { block, remove, count });
    }
}
/// A sound will soon be needed.
pub fn ready(ed: &mut Editor) {
    send(ed, Order::Ready);
}
pub fn toggle(ed: &mut Editor) {
    let on = !ed.settings.flag("sound", true);
    ed.settings.set("sound", on);
    ed.toast(if on { "Placement sounds on" } else { "Placement sounds muted" });
    if on && !silent() {
        let found = || Ok(cpal::default_host().default_output_device().is_some());
        ed.later(found, |ed, found| {
            if matches!(found, Ok(false)) {
                ed.settings.set("sound", false);
                ed.toast("No sound output was found");
            }
        });
        ready(ed);
    }
}

fn work(orders: &Receiver<Order>) {
    let mut output: Option<Output> = None;
    loop {
        let busy = output.as_ref().is_some_and(|o| !o.rests);
        let order = match orders.recv_timeout(if busy { QUIET } else { Duration::MAX }) {
            Ok(order) => order,
            Err(RecvTimeoutError::Timeout) => {
                if let Some(output) = &mut output {
                    output.rests = output.stream.pause().is_ok();
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        output = output.filter(Output::usable).or_else(Output::open);
        let Some(output) = &mut output else { continue };
        if output.rests {
            output.rests = output.stream.play().is_err();
        }
        if let Order::Strike { block, remove, count } = order {
            let _ = output.voices.send(at_rate(&strike(block, remove, count), output.rate));
        }
    }
}

/// An open device.
struct Output {
    device: Option<cpal::DeviceId>,
    stream: cpal::Stream,
    voices: Sender<Vec<f32>>,
    rate: u32,
    lost: Arc<AtomicBool>,
    rests: bool,
}
impl Output {
    fn open() -> Option<Self> {
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?;
        let open = match config.sample_format() {
            SampleFormat::F32 => stream::<f32>,
            SampleFormat::I16 => stream::<i16>,
            SampleFormat::U16 => stream::<u16>,
            SampleFormat::I32 => stream::<i32>,
            SampleFormat::U8 => stream::<u8>,
            _ => return None,
        };
        let config: StreamConfig = config.into();
        let (rate, lost) = (config.sample_rate, Arc::new(AtomicBool::new(false)));
        let (voices, incoming) = channel();
        let stream = open(&device, config, Mixer::new(incoming), lost.clone()).ok()?;
        stream.play().ok()?;
        Some(Self { device: device.id().ok(), stream, voices, rate, lost, rests: false })
    }
    /// The headphones may be gone, or others may be in use after a pause.
    fn usable(&self) -> bool {
        let now = || cpal::default_host().default_output_device().and_then(|d| d.id().ok());
        !self.lost.load(Relaxed) && (!self.rests || self.device == now())
    }
}
fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    mut mixer: Mixer,
    lost: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels).max(1);
    let fill = move |out: &mut [T], _: &cpal::OutputCallbackInfo| mixer.fill(out, channels);
    let failed = move |error: cpal::Error| {
        // These three go on by themselves.
        let passes =
            matches!(error.kind(), ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied);
        lost.fetch_or(!passes, Relaxed);
    };
    device.build_output_stream(config, fill, failed, None)
}

/// What the device asks for its next moments.
struct Mixer {
    incoming: Receiver<Vec<f32>>,
    voices: [Option<(Vec<f32>, usize)>; VOICES],
}
impl Mixer {
    fn new(incoming: Receiver<Vec<f32>>) -> Self {
        Self { incoming, voices: Default::default() }
    }
    fn fill<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], channels: usize) {
        while let Ok(sound) = self.incoming.try_recv() {
            if let Some(free) = self.voices.iter_mut().find(|v| v.is_none()) {
                *free = Some((sound, 0));
            }
        }
        for frame in out.chunks_mut(channels) {
            let mut sum = 0.0;
            for voice in &mut self.voices {
                let Some((sound, at)) = voice else { continue };
                sum += sound.get(*at).copied().unwrap_or(0.0);
                *at += 1;
                if *at >= sound.len() {
                    *voice = None;
                }
            }
            frame.fill(T::from_sample(sum.clamp(-1.0, 1.0)));
        }
    }
}

/// How a material sounds.
struct Timbre {
    pitch: f64,
    /// The second tone over the first.
    ratio: f64,
    /// Noise instead of tone, 0 to 1.
    grit: f64,
    decay: f64,
}
fn timbre(block: Id) -> Timbre {
    let has = |words: &str| words.split(' ').any(|w| block.base().contains(w));
    let [pitch, ratio, grit, decay] = if has("glass ice crystal amethyst") {
        [1130.0, 1.53, 0.13, 35.0]
    } else if has("iron copper gold chain anvil lantern") {
        [490.0, 2.71, 0.21, 33.0]
    } else if has("leaves grass sand dirt gravel wool mud snow moss") {
        [128.0, 2.41, 0.89, 48.0]
    } else if has(
        "oak spruce cherry birch jungle mangrove bamboo acacia wood plank chest barrel crimson warped",
    ) {
        [287.0, 1.79, 0.28, 57.0]
    } else {
        [188.0, 3.27, 0.54, 64.0]
    };
    Timbre { pitch, ratio, grit, decay }
}
/// A tone, a thud and a crackle that die away within a seventh of a second. `count` makes
/// every one a little different.
fn strike(block: Id, remove: bool, count: u32) -> Vec<f32> {
    let mut seed = count.wrapping_mul(0x9e37_79b9);
    let mut noise = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(seed >> 8) / 8_388_608.0 - 1.0
    };
    let sound = timbre(block);
    let pitch = sound.pitch * (1.0 + 0.055 * noise()) * if remove { 1.18 } else { 1.0 };
    let count = RATE as usize * if remove { 14 } else { 11 } / 100;
    let (body_part, crackle) = if remove { (0.27, 2.6) } else { (0.68, 1.8) };
    let (mut mid, mut low) = (0.0, 0.0);
    let sample = |i: usize| {
        let t = i as f64 / f64::from(RATE);
        let phase = TAU * t * pitch;
        let contact = phase.sin() + 0.57 * (phase * sound.ratio).sin();
        let body = (TAU * t * (103.0 - 350.0 * t)).sin();
        mid += (noise() - mid) * 0.32;
        low += (mid - low) * 0.06;
        let second = if remove { 0.62 * (-70.0 * (t - 0.037).abs()).exp() } else { 0.0 };
        let burst = (-54.0 * t).exp() + second;
        let fade = (850.0 * t).min((count - i - 1) as f64 / 576.0).min(1.0);
        let tone = contact * (1.0 - sound.grit) * 0.45 * (-sound.decay * t).exp();
        let thud = body * body_part * (-44.0 * t).exp();
        (0.126 * fade * (thud + tone + (mid - low) * sound.grit * crackle * burst)) as f32
    };
    (0..count).map(sample).collect()
}
/// The same sound for a device with another rate.
fn at_rate(sound: &[f32], rate: u32) -> Vec<f32> {
    if rate == RATE || rate == 0 || sound.is_empty() {
        return sound.to_vec();
    }
    let step = f64::from(RATE) / f64::from(rate);
    let count = (sound.len() as f64 / step).ceil() as usize;
    let at = |i: usize| sound.get(i).copied().unwrap_or(0.0);
    let sample = |i: usize| {
        let place = i as f64 * step;
        let part = place.fract() as f32;
        at(place as usize) * (1.0 - part) + at(place as usize + 1) * part
    };
    (0..count).map(sample).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::block;

    #[test]
    fn every_strike_begins_and_ends_in_silence() {
        for name in ["glass", "copper_block", "sand", "spruce_planks", "stone", "waxed_copper_grate"] {
            for (remove, count) in [(false, 5280), (true, 6720)] {
                for turn in 1..5 {
                    let sound = strike(block(name), remove, turn);
                    assert_eq!((sound.len(), sound[0], sound[count - 1]), (count, 0.0, 0.0));
                    let peak = sound.iter().fold(0.0_f32, |a, b| a.max(b.abs()));
                    assert!((0.02..0.45).contains(&peak), "{name} {peak}");
                }
            }
        }
        assert_ne!(strike(block("stone"), true, 1), strike(block("stone"), true, 2));
    }
    /// Only by hand: `cargo test -p strata --lib sound -- --ignored`. It stays silent.
    #[test]
    #[ignore = "opens the sound device"]
    fn the_device_opens() {
        let output = Output::open().expect("a device");
        std::thread::sleep(Duration::from_millis(100));
        assert!(output.usable() && output.rate >= 8000);
        assert!(output.stream.pause().is_ok() && output.stream.play().is_ok());
    }
    #[test]
    fn another_rate_keeps_the_length() {
        let sound = strike(block("stone"), false, 1);
        for rate in [44_100, 96_000, 192_000, 8_000] {
            let other = at_rate(&sound, rate);
            let length = other.len() as f64 / f64::from(rate);
            assert!((length - 0.11).abs() < 0.001, "{length}");
            assert!(other[0] == 0.0 && other[other.len() - 1].abs() < 0.01);
        }
    }
    #[test]
    fn three_sounds_are_mixed_and_a_fourth_is_left_out() {
        let (send, incoming) = channel();
        let mut mixer = Mixer::new(incoming);
        for _ in 0..4 {
            send.send(vec![0.25; 4]).unwrap();
        }
        let mut out = [9.0_f32; 12];
        mixer.fill(&mut out, 2);
        assert_eq!(out, [0.75, 0.75, 0.75, 0.75, 0.75, 0.75, 0.75, 0.75, 0.0, 0.0, 0.0, 0.0]);
        send.send(vec![0.5; 1]).unwrap();
        let mut out = [0_i16; 2];
        mixer.fill(&mut out, 1);
        assert_eq!(out, [16384, 0]);
    }
}
