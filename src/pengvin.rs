//! The mod on PengVIn (Linux): its settings, keys, overlay and sound are PengVIn's.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pengvin_mod::actions::{ActionId, KeyChord};
use pengvin_mod::input::{BLOCK_ALL_PAD, BLOCK_KEYBOARD, BLOCK_MOUSE, MOD_SHIFT, VK_F10, VK_F11};
use pengvin_mod::overlay::Overlay;
use pengvin_mod::{Host, LogLevel, NativeMod, declare_mod};

use crate::game::Game;
use crate::{Fpv, NUMBERS, osd, pads, sound};

struct Ids { numbers: [u32; NUMBERS.len()], mute: u32 }

pub struct PengVIn { host: Host, ids: OnceLock<Ids> }
impl Game for PengVIn {
    const OWN_KEYS: bool = false;
    fn native(&self, hash: u64, args: &[u64], out: &mut [u64]) -> bool {
        let n = self.host.natives();
        if !n.exists(hash) { return false; }
        // SAFETY: called only from `tick`, on the title's script thread, with that native's cells.
        unsafe {
            match out.len() {
                0 => n.call_void(hash, args),
                1 => n.call::<1>(hash, args).map(|r| out.copy_from_slice(&r)).is_some(),
                2 => n.call::<2>(hash, args).map(|r| out.copy_from_slice(&r)).is_some(),
                k => n.call::<4>(hash, args).map(|r| out.copy_from_slice(&r[..k.min(4)])).is_some(),
            }
        }
    }
    fn log(&self, text: &str) { self.host.log(LogLevel::Info, text); }
    fn toast(&self, text: &str) { self.host.toast(text, 4000); }
    fn block(&self, all: bool) {
        self.host.input().block_title(if all { BLOCK_KEYBOARD | BLOCK_MOUSE | BLOCK_ALL_PAD } else { BLOCK_MOUSE | BLOCK_ALL_PAD });
    }
    fn read(&self, at: usize, to: &mut [u8]) -> bool { self.host.memory().read(self.host.title_base() + at, to) }
    fn peek(&self, at: usize, to: &mut [u8]) -> bool { self.host.memory().read(at, to) }
    fn write(&self, at: usize, bytes: &[u8]) -> bool {
        // SAFETY: only the colour slot `look` names, with a value the game had there.
        unsafe { self.host.memory().write(self.host.title_base() + at, bytes) }
    }
    fn number(&self, i: usize) -> f64 { self.ids.get().map_or(NUMBERS[i].3, |ids| self.host.config().get_float(ids.numbers[i])) }
    fn set_number(&self, i: usize, v: f64) {
        if let Some(ids) = self.ids.get() { self.host.config().set_float(ids.numbers[i], v); }
    }
    fn mute(&self) -> bool { self.ids.get().is_none_or(|ids| self.host.config().get_bool(ids.mute)) }
    fn load(&self, name: &str) -> String { std::fs::read_to_string(format!("{}/{name}.txt", self.host.data_dir())).unwrap_or_default() }
    fn keep(&self, name: &str, text: &str) -> bool { std::fs::write(format!("{}/{name}.txt", self.host.data_dir()), text).is_ok() }
}

/// The display's drawing, on PengVIn's overlay.
struct Screen<'a>(&'a Overlay);
impl osd::Canvas for Screen<'_> {
    fn size(&self) -> (f32, f32) { (self.0.width, self.0.height) }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, colour: [f32; 4], round: f32) { self.0.rect(x, y, w, h, colour, round); }
    fn line(&self, a: (f32, f32), b: (f32, f32), colour: [f32; 4], thick: f32) { self.0.line(a.0, a.1, b.0, b.1, colour, thick); }
    fn text(&self, x: f32, y: f32, text: &str, size: f32, colour: [f32; 4]) { self.0.text(x, y, text, size, colour, 0); }
    fn measure(&self, text: &str, size: f32) -> (f32, f32) { self.0.measure(text, size) }
}

struct Mod { fpv: Fpv<PengVIn>, player: Mutex<Option<JoinHandle<()>>>, reader: Mutex<Option<JoinHandle<()>>> }

/// The audio thread: keeps about 40 ms queued while there is something to hear.
fn play(host: Host, shared: Arc<sound::Shared>) {
    const BLOCK: usize = 256;
    const AHEAD: usize = 2048;
    let (audio, mut synth, mut stream) = (host.audio(), sound::Synth::new(), None);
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
            stream = audio.stream_open(sound::RATE as u32, 2, 1.0);
            retry = Instant::now() + Duration::from_secs(3);
            host.log(LogLevel::Info, &format!("sound: stream {stream:?}"));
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

impl NativeMod for Mod {
    const HAS_OVERLAY: bool = true;
    const HAS_KEY_LISTENER: bool = true;

    fn init(host: Host) -> Result<Self, String> {
        host.log(LogLevel::Info, concat!("Grand Theft Drone VI ", env!("CARGO_PKG_VERSION"), ": F10 flies, F11 opens the menu"));
        Ok(Self { fpv: Fpv::new(PengVIn { host, ids: OnceLock::new() }), player: Mutex::default(), reader: Mutex::default() })
    }

    fn register(&self, host: Host) -> Result<(), String> {
        let (user, c) = (std::ptr::from_ref(self) as usize, host.config());
        let mut numbers = [0; NUMBERS.len()];
        for (id, (key, name, about, d, lo, hi, step)) in numbers.iter_mut().zip(NUMBERS) {
            *id = c.register_float(key, name, about, d, lo, hi, step, None, 0).ok_or(format!("setting {key}"))?;
        }
        let ids = Ids {
            numbers,
            mute: c.register_bool("mute_gta", "Mute GTA's drone", "In races, switches the game's drone engine off while you fly, for its sound.", true, None, 0).ok_or("setting mute_gta")?,
        };
        let _ = self.fpv.game.ids.set(ids);
        host.actions().action("fly", "Start or stop the drone").description("Starts the FPV drone where you stand.")
            .default_key(KeyChord::new(VK_F10, 0)).on_trigger(on_fly, user).ok_or("could not register F10")?;
        host.actions().action("reset", "Back to the launch spot").description("Puts the drone back where it started.")
            .default_key(KeyChord::new(VK_F10, MOD_SHIFT)).on_trigger(on_reset, user).ok_or("could not register Shift+F10")?;
        let shared = self.fpv.sound.clone();
        match std::thread::Builder::new().name("fpv-drone-sound".into()).spawn(move || play(host, shared)) {
            Ok(t) => *self.player.lock().unwrap_or_else(|e| e.into_inner()) = Some(t),
            Err(why) => host.log(LogLevel::Info, &format!("no sound: {why}")),
        }
        let shared = self.fpv.pads.clone();
        match std::thread::Builder::new().name("fpv-drone-pads".into()).spawn(move || pads::run(&shared)) {
            Ok(t) => *self.reader.lock().unwrap_or_else(|e| e.into_inner()) = Some(t),
            Err(why) => host.log(LogLevel::Info, &format!("no controllers: {why}")),
        }
        host.actions().action("menu", "Rates and wind menu").description("Opens the drone's rates, gravity and wind.")
            .default_key(KeyChord::new(VK_F11, 0)).on_trigger(on_menu, user).ok_or("could not register F11")?;
        Ok(())
    }

    fn on_key(&self, vk: u8, down: bool, _repeats: u16, modifiers: u8) -> bool { self.fpv.key(vk, down, modifiers) }
    fn tick(&self, _frame: u32, _dt: f64, player_ready: bool) { self.fpv.tick(player_ready); }
    fn overlay(&self, o: &Overlay) { self.fpv.draw(&Screen(o)); }

    fn shutdown(&self) {
        self.fpv.pads.stop.store(true, Ordering::Release);
        let reader = self.reader.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(t) = reader { let _ = t.join(); }
        self.fpv.sound.stop.store(true, Ordering::Release);
        let player = self.player.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(t) = player { let _ = t.join(); }
    }
}

fn press(user: usize, what: fn(&Fpv<PengVIn>)) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the live `Mod` registered in `register`.
        if let Some(m) = unsafe { (user as *const Mod).as_ref() } { what(&m.fpv); }
    }));
}
unsafe extern "C" fn on_fly(user: usize, _id: ActionId) { press(user, Fpv::fly_pressed); }
unsafe extern "C" fn on_menu(user: usize, _id: ActionId) { press(user, Fpv::menu_pressed); }
unsafe extern "C" fn on_reset(user: usize, _id: ActionId) { press(user, Fpv::reset_pressed); }

declare_mod!(Mod);
