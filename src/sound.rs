//! The drone's sound, made from what its motors do: no recordings. Four motors with three-blade props,
//! the air rushing past, and knocks. `Synth` is pure; `run` feeds it to the host's audio stream.
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pengvin_mod::Host;

const RATE: f32 = 48_000.0;
/// Turns per second at full throttle and at idle: a 5 inch drone's 28,000 and 4,500 rpm.
const FULL: f32 = 467.0;
const IDLE: f32 = 75.0;
/// Front left, front right, rear left, rear right: how roll right, nose up and yaw left load each.
const MIX: [[f32; 3]; 4] = [[1.0, 1.0, -1.0], [-1.0, 1.0, 1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, -1.0]];
/// No two motors are quite alike: the difference makes the chorus of a real quad.
const UNLIKE: [f32; 4] = [1.0, 1.009, 0.992, 1.015];

#[derive(Clone, Copy, Default)]
pub struct Sound {
    pub on: bool,
    /// Thrust, 0..1 of the most.
    pub load: f32,
    /// How hard it is turning: nose up, roll right, yaw left, -1..1.
    pub effort: [f32; 3],
    /// Speed through the air, m/s, and how much it sinks into its own wash, 0..1.
    pub air: f32,
    pub wash: f32,
    pub volume: f32,
    /// Counts knocks, and how fast the last one was.
    pub knocks: u32,
    pub knock: f32,
}

pub struct Synth {
    turns: [f32; 4],
    phase: [f32; 4],
    shiver: [f32; 4],
    hiss: [f32; 4],
    air: f32,
    air_low: [f32; 2],
    volume: f32,
    knocks: u32,
    knock: f32,
    knock_low: f32,
    seed: u32,
}

impl Synth {
    pub fn new() -> Self {
        Self {
            turns: [0.0; 4], phase: [0.0, 1.3, 2.9, 4.4], shiver: [0.0; 4], hiss: [0.0; 4], air: 0.0, air_low: [0.0; 2],
            volume: 0.0, knocks: 0, knock: 0.0, knock_low: 0.0, seed: 0x9E37_79B9,
        }
    }
    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
    pub fn silent(&self) -> bool { self.volume < 0.0005 }

    /// Fills left, right, left, right... `heard` false fades it out.
    pub fn fill(&mut self, s: Sound, heard: bool, out: &mut [f32]) {
        if s.knocks != self.knocks {
            // the first look at the counter is no knock
            if self.volume > 0.0005 { self.knock = (s.knock / 12.0).clamp(0.1, 1.0); }
            self.knocks = s.knocks;
        }
        let goal: [f32; 4] = std::array::from_fn(|m| {
            if !s.on { return 0.0; }
            let e = s.effort;
            let load = s.load + 0.22 * (MIX[m][0] * e[1] + MIX[m][1] * e[0] + MIX[m][2] * e[2]);
            // thrust goes with the square of the speed
            (FULL * load.clamp(0.0, 1.0).sqrt()).max(IDLE) * UNLIKE[m]
        });
        let loud = if heard { s.volume } else { 0.0 };
        for frame in out.chunks_exact_mut(2) {
            self.volume += (loud - self.volume) / (0.02 * RATE);
            self.air += (s.air - self.air) / (0.08 * RATE);
            let (mut left, mut right) = (0.0, 0.0);
            for m in 0..4 {
                let lag = if !s.on { 0.35 } else if goal[m] > self.turns[m] { 0.035 } else { 0.06 };
                self.turns[m] += (goal[m] - self.turns[m]) / (lag * RATE);
                let n = self.noise();
                // a slow random drift; much more of it in the drone's own wash
                self.shiver[m] += (n * 9.0 - self.shiver[m]) * (TAU * 18.0 / RATE);
                let turns = self.turns[m] * (1.0 + self.shiver[m] * (0.012 + 0.10 * s.wash));
                self.phase[m] = (self.phase[m] + TAU * turns / RATE) % TAU;
                let (p, x) = (self.phase[m], (turns / FULL).clamp(0.0, 1.1));
                let blade = 3.0 * p;
                // brighter as it goes faster
                let bright = 0.35 + 0.45 * x;
                let (mut tone, mut a) = (0.10 * p.sin() + 0.08 * (2.0 * p).sin(), 0.5);
                for h in 1..=7 {
                    tone += a * (blade * h as f32 + 0.7 * h as f32).sin();
                    a *= bright;
                }
                tone += 0.05 * x * (14.0 * p).sin();
                let edge = (0.10 + 0.35 * x).min(0.6);
                self.hiss[m] += (n - self.hiss[m]) * edge;
                let rush = (n - self.hiss[m]) * 0.5 + self.hiss[m] * 0.6;
                let rush = rush * (1.0 + 0.6 * blade.sin()) * (0.10 + 0.35 * x);
                let spinning = (self.turns[m] / IDLE).min(1.0);
                let part = (tone + rush) * (0.05 + 0.95 * x * x) * spinning * spinning;
                let (l, r) = if m % 2 == 0 { (0.75, 0.5) } else { (0.5, 0.75) };
                left += part * l;
                right += part * r;
            }
            let fast = (self.air / 35.0).clamp(0.0, 1.5);
            let cut = TAU * (250.0 + 900.0 * fast) / RATE;
            for side in 0..2 {
                let n = self.noise();
                self.air_low[side] += (n - self.air_low[side]) * cut;
            }
            let n = self.noise();
            self.knock *= 1.0 - 1.0 / (0.06 * RATE);
            self.knock_low += (n - self.knock_low) * 0.06;
            let knock = self.knock * (self.knock_low * 5.0 + n * 0.25);
            let wind = fast * fast * 1.6;
            frame[0] = ((left * 0.55 + self.air_low[0] * wind + knock) * self.volume).tanh();
            frame[1] = ((right * 0.55 + self.air_low[1] * wind + knock) * self.volume).tanh();
        }
    }
}

pub struct Shared {
    /// What to sound like, and when that was last said: the game says it every frame, so a pause is quiet.
    pub now: Mutex<(Sound, Option<Instant>)>,
    pub stop: AtomicBool,
}

/// The audio thread: keeps about 40 ms queued while there is something to hear.
pub fn run(host: Host, shared: Arc<Shared>) {
    const BLOCK: usize = 256;
    const AHEAD: usize = 2048;
    let (audio, mut synth, mut stream) = (host.audio(), Synth::new(), None);
    let mut block = [0.0f32; BLOCK * 2];
    let mut retry = Instant::now();
    while !shared.stop.load(Ordering::Acquire) {
        let (sound, said) = *shared.now.lock().unwrap_or_else(|e| e.into_inner());
        let heard = said.is_some_and(|t| t.elapsed() < Duration::from_millis(200));
        if !heard && synth.silent() {
            std::thread::sleep(Duration::from_millis(30));
            continue;
        }
        if stream.is_none() && Instant::now() >= retry {
            stream = audio.stream_open(RATE as u32, 2, 1.0);
            retry = Instant::now() + Duration::from_secs(3);
            host.log(pengvin_mod::LogLevel::Info, &format!("sound: stream {stream:?}"));
        }
        if let Some(h) = stream {
            // bounded, in case the queue is not counted
            for _ in 0..AHEAD / BLOCK {
                if audio.stream_queued(h) >= AHEAD { break; }
                synth.fill(sound, heard, &mut block);
                if audio.stream_write(h, &block) == 0 { break; }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if let Some(h) = stream { audio.stream_close(h); }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Loudness and the strongest pitch between 60 and 1800 Hz, after it has settled.
    fn listen(s: Sound) -> (f32, f32) {
        let mut synth = Synth::new();
        let mut out = vec![0.0; 48_000 * 2];
        synth.fill(s, true, &mut out);
        let left: Vec<f32> = out[48_000..].iter().step_by(2).copied().collect();
        assert!(out.iter().all(|v| v.is_finite() && v.abs() < 1.0));
        let rms = (left.iter().map(|v| v * v).sum::<f32>() / left.len() as f32).sqrt();
        let power = |hz: f32| {
            let (mut a, mut b) = (0.0, 0.0);
            for (i, v) in left.iter().take(9600).enumerate() {
                let p = TAU * ((hz * i as f32 / RATE) % 1.0);
                a += v * p.cos();
                b += v * p.sin();
            }
            a * a + b * b
        };
        let pitch = (12..360).map(|i| i as f32 * 5.0).max_by(|a, b| power(*a).total_cmp(&power(*b))).unwrap();
        (rms, pitch)
    }
    const FLY: Sound = Sound { on: true, load: 0.0, effort: [0.0; 3], air: 0.0, wash: 0.0, volume: 0.5, knocks: 0, knock: 0.0 };
    #[test]
    fn more_throttle_is_higher_and_louder() {
        let heard: Vec<(f32, f32)> = [0.0, 0.1, 0.3, 0.6, 1.0].iter().map(|&load| listen(Sound { load, ..FLY })).collect();
        println!("loudness and pitch by thrust: {heard:.3?}");
        for w in heard.windows(2) { assert!(w[1].0 > w[0].0 * 1.1 && w[1].1 > w[0].1 * 1.1, "{heard:?}"); }
        assert!((180.0..280.0).contains(&heard[0].1) && (1300.0..1500.0).contains(&heard[4].1), "{heard:?}");
    }
    #[test]
    fn it_goes_quiet_when_the_game_pauses_or_the_motors_stop() {
        let mut synth = Synth::new();
        let mut out = vec![0.0; 48_000];
        synth.fill(Sound { load: 0.5, ..FLY }, true, &mut out);
        assert!(!synth.silent());
        synth.fill(Sound { load: 0.5, ..FLY }, false, &mut out);
        assert!(synth.silent() && out[47_000..].iter().all(|v| v.abs() < 0.001));
        assert!(listen(Sound { on: false, ..FLY }).0 < 0.001);
    }
    #[test]
    fn a_knock_is_heard_once_and_turning_changes_the_sound() {
        let quiet = Sound { on: false, ..FLY };
        let mut synth = Synth::new();
        let mut out = vec![0.0; 24_000];
        let peak = |o: &[f32]| o.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        synth.fill(quiet, true, &mut out);
        synth.fill(Sound { knocks: 1, knock: 10.0, ..quiet }, true, &mut out);
        assert!(peak(&out) > 0.1, "{}", peak(&out));
        for _ in 0..4 { synth.fill(Sound { knocks: 1, knock: 10.0, ..quiet }, true, &mut out); }
        assert!(peak(&out) < 0.01);
        let turning = Sound { load: 0.3, effort: [0.0, 0.8, 0.0], ..FLY };
        let (mut a, mut b) = (Synth::new(), Synth::new());
        let mut other = out.clone();
        a.fill(Sound { load: 0.3, ..FLY }, true, &mut out);
        b.fill(turning, true, &mut other);
        assert!(b.turns[0] > a.turns[0] * 1.1 && b.turns[1] < a.turns[1] * 0.9);
    }
}
