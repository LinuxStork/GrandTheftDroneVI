//! The mod as a ViceHook plugin (an .asi, for Windows and for Proton: Vodka, LARP). ViceHook keeps
//! nothing for a plugin, so the keys and every setting live in one file of our own beside it, and
//! the sound and the controllers are read here with Windows' own calls.
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::game::{Game, MOD_ALT, MOD_CTRL, MOD_SHIFT};
use crate::keys::{self, Keys};
use crate::settings::Settings;
use crate::{EXISTS, Fpv, NUMBERS, PLAYER_PED_ID, osd, pads_win, sound};

type H = *mut c_void;
type KeyHandler = extern "C" fn(u32, u16, u8, i32, i32, i32, i32);

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> H;
    fn GetProcAddress(module: H, name: *const u8) -> *const c_void;
    fn GetModuleFileNameW(module: H, out: *mut u16, size: u32) -> u32;
    fn GetModuleHandleExW(flags: u32, name: *const u16, out: *mut H) -> i32;
    fn GetTempPathW(size: u32, out: *mut u16) -> u32;
    fn VirtualQuery(at: *const c_void, info: *mut Region, size: usize) -> usize;
    fn GetCurrentProcessId() -> u32;
}
#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn FindWindowW(class: *const u16, title: *const u16) -> H;
    fn GetForegroundWindow() -> H;
    fn GetWindowThreadProcessId(window: H, process: *mut u32) -> u32;
    fn GetClientRect(window: H, rect: *mut [i32; 4]) -> i32;
}
#[link(name = "winmm", kind = "raw-dylib")]
unsafe extern "system" {
    fn waveOutOpen(out: *mut H, device: u32, format: *const WaveFormat, callback: usize, user: usize, flags: u32) -> u32;
    fn waveOutPrepareHeader(out: H, header: *mut WaveHeader, size: u32) -> u32;
    fn waveOutUnprepareHeader(out: H, header: *mut WaveHeader, size: u32) -> u32;
    fn waveOutWrite(out: H, header: *mut WaveHeader, size: u32) -> u32;
    fn waveOutReset(out: H) -> u32;
    fn waveOutClose(out: H) -> u32;
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
fn c_text(s: &str) -> Vec<u8> { s.bytes().filter(|b| *b != 0).chain([0]).collect() }

/// What ViceHook.dll gives plugins (its SDK's main.h).
struct Vh {
    script_register: unsafe extern "C" fn(H, extern "C" fn()),
    script_unregister: unsafe extern "C" fn(H),
    script_wait: unsafe extern "C" fn(u32),
    native_init: unsafe extern "C" fn(u64),
    native_push: unsafe extern "C" fn(u64),
    native_call: unsafe extern "C" fn() -> *const u64,
    native_exists: unsafe extern "C" fn(u64) -> i32,
    key_register: unsafe extern "C" fn(KeyHandler),
    key_unregister: unsafe extern "C" fn(KeyHandler),
    block: unsafe extern "C" fn(u32),
    log_line: unsafe extern "C" fn(*const u8),
    game_base: unsafe extern "C" fn() -> *mut c_void,
    game_version: unsafe extern "C" fn() -> u32,
    draw_rect: unsafe extern "C" fn(f32, f32, f32, f32, u32),
    draw_text: unsafe extern "C" fn(*const u8, f32, f32, f32, u32, i32),
    /// Newer ViceHooks (0.11.0 and up); drawn or measured another way without them.
    text_width: Option<unsafe extern "C" fn(*const u8, f32) -> f32>,
    draw_line: Option<unsafe extern "C" fn(f32, f32, f32, f32, f32, u32)>,
    draw_poly: Option<unsafe extern "C" fn(*const f32, i32, u32)>,
}
impl Vh {
    fn find() -> Option<Self> {
        // SAFETY: looking up exports of a loaded module by name; each is cast to the type main.h gives it.
        unsafe {
            let m = GetModuleHandleW(wide("ViceHook.dll").as_ptr());
            if m.is_null() { return None; }
            macro_rules! get { ($name:literal) => {{
                let f = GetProcAddress(m, concat!($name, "\0").as_ptr());
                if f.is_null() { return None; }
                std::mem::transmute::<*const c_void, _>(f)
            }}}
            macro_rules! maybe { ($name:literal) => {{
                let f = GetProcAddress(m, concat!($name, "\0").as_ptr());
                (!f.is_null()).then(|| std::mem::transmute::<*const c_void, _>(f))
            }}}
            Some(Self {
                script_register: get!("scriptRegister"), script_unregister: get!("scriptUnregister"), script_wait: get!("scriptWait"),
                native_init: get!("nativeInit"), native_push: get!("nativePush64"), native_call: get!("nativeCall"), native_exists: get!("nativeExists"),
                key_register: get!("keyboardHandlerRegister"), key_unregister: get!("keyboardHandlerUnregister"), block: get!("blockGameInput"),
                log_line: get!("logLine"),
                game_base: get!("getGameBase"), game_version: get!("getGameVersion"),
                draw_rect: get!("drawRect"), draw_text: get!("drawText"),
                text_width: maybe!("getTextWidth"), draw_line: maybe!("drawLine"), draw_poly: maybe!("drawPoly"),
            })
        }
    }
}
static VH: OnceLock<Vh> = OnceLock::new();
static MODULE: AtomicUsize = AtomicUsize::new(0);
static FPV: OnceLock<Fpv<Vice>> = OnceLock::new();

/// The build whose memory `look` knows: Xbox Series 1.0.2.1.
const KNOWN_BUILD: u32 = 1_794_606_036;
const BLOCK_KEYBOARD: u32 = 1;
const BLOCK_PAD_NAV: u32 = 2;
const FILE: &str = "GrandTheftDroneVI.ini";

#[repr(C)]
struct Region { base: usize, allocation: usize, allocation_protect: u32, partition: u16, size: usize, state: u32, protect: u32, kind: u32 }
/// Whether all of `len` bytes at `at` are there to read, or to write too.
fn reachable(at: usize, len: usize, write: bool) -> bool {
    // SAFETY: VirtualQuery only describes the address; it reads nothing there.
    let mut r: Region = unsafe { std::mem::zeroed() };
    if unsafe { VirtualQuery(at as *const c_void, &mut r, size_of::<Region>()) } == 0 { return false; }
    let fits = at.checked_add(len).is_some_and(|end| end <= r.base + r.size);
    let readable = r.state == 0x1000 && r.protect & 0x101 == 0 && r.protect != 0;
    let writable = r.protect & (0x04 | 0x08 | 0x40 | 0x80) != 0;
    fits && readable && (!write || writable)
}

pub struct Vice { file: PathBuf, saved: Mutex<(Settings, Option<Instant>)>, said: Mutex<bool>, message: Mutex<Option<(String, Instant)>> }
impl Vice {
    fn new(vh: &Vh) -> Self {
        let file = settings_folder().join(FILE);
        let read = std::fs::read_to_string(&file);
        let me = Self { saved: Mutex::new((read.as_deref().map(Settings::parse).unwrap_or_default(), None)), file, said: Mutex::new(false), message: Mutex::new(None) };
        let made = read.is_err() && me.save();
        let line = format!("[Grand Theft Drone VI] settings: {}{}", me.file.display(), if made { " (made it)" } else { "" });
        // SAFETY: a NUL-ended string for the duration of the call.
        unsafe { (vh.log_line)(c_text(&line).as_ptr()) };
        me
    }
    /// The last message, for 4 s, fading in its last half second.
    fn draw_message(&self, c: &dyn osd::Canvas) {
        let mut m = self.message.lock().unwrap_or_else(|e| e.into_inner());
        let Some((text, at)) = m.as_ref() else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 4.0 { *m = None; return; }
        let fade = ((4.0 - age) / 0.5).min(1.0);
        let (w, _) = c.size();
        let k = osd::scale(c);
        let size = 1.15 * k;
        let (tw, th) = c.measure(text, size);
        let pad = 12.0 * k;
        let (x, y) = ((w - tw) / 2.0, 70.0 * k);
        c.rect(x - pad, y - pad, tw + 2.0 * pad, th + 2.0 * pad, [0.05, 0.06, 0.08, 0.85 * fade], 8.0 * k);
        c.text(x, y, text, size, [1.0, 1.0, 1.0, fade]);
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, (Settings, Option<Instant>)> { self.saved.lock().unwrap_or_else(|e| e.into_inner()) }
    fn save(&self) -> bool {
        let text = self.lock().0.write(&Keys::load("").save());
        let ok = std::fs::write(&self.file, text).is_ok();
        let mut said = self.said.lock().unwrap_or_else(|e| e.into_inner());
        if !ok && !std::mem::replace(&mut *said, true) { self.log(&format!("could not write {}", self.file.display())); }
        ok
    }
    /// Writes the file a little after the last change, not at every step of a held arrow key.
    fn flush(&self) {
        let due = self.lock().1.is_some_and(|t| t.elapsed() > Duration::from_millis(400));
        if due {
            self.lock().1 = None;
            self.save();
        }
    }
    fn changed(&self) { self.lock().1 = Some(Instant::now()); }
}
impl Game for Vice {
    const OWN_KEYS: bool = true;
    fn native(&self, hash: u64, args: &[u64], out: &mut [u64]) -> bool {
        let Some(vh) = VH.get() else { return false };
        // SAFETY: on the script fiber (only `tick` calls natives), with that native's cells; ViceHook
        // returns up to 16 result cells.
        unsafe {
            if (vh.native_exists)(hash) == 0 { return false; }
            (vh.native_init)(hash);
            for a in args { (vh.native_push)(*a); }
            let r = (vh.native_call)();
            if r.is_null() { return false; }
            for (i, o) in out.iter_mut().enumerate().take(16) { *o = *r.add(i); }
        }
        true
    }
    fn log(&self, text: &str) {
        // SAFETY: a NUL-ended string for the duration of the call.
        if let Some(vh) = VH.get() { unsafe { (vh.log_line)(c_text(&format!("[Grand Theft Drone VI] {text}")).as_ptr()) } }
    }
    /// Drawn at the top of the picture with the rest of the display: ViceHook's notifications open its window over
    /// the game, which under Linux takes the game out of full screen.
    fn toast(&self, text: &str) {
        *self.message.lock().unwrap_or_else(|e| e.into_inner()) = Some((text.to_owned(), Instant::now()));
    }
    fn block(&self, all: bool) {
        // SAFETY: a plain call; it lasts this frame.
        if let Some(vh) = VH.get() { unsafe { (vh.block)(if all { BLOCK_KEYBOARD | BLOCK_PAD_NAV } else { BLOCK_PAD_NAV }) } }
    }
    fn read(&self, at: usize, to: &mut [u8]) -> bool {
        let Some(base) = game_base() else { return false };
        if !reachable(base + at, to.len(), false) { return false; }
        // SAFETY: committed, readable memory of the game image, checked just above.
        unsafe { std::ptr::copy_nonoverlapping((base + at) as *const u8, to.as_mut_ptr(), to.len()) };
        true
    }
    fn peek(&self, at: usize, to: &mut [u8]) -> bool {
        if at < 0x10000 || !reachable(at, to.len(), false) { return false; }
        // SAFETY: committed, readable memory, checked just above.
        unsafe { std::ptr::copy_nonoverlapping(at as *const u8, to.as_mut_ptr(), to.len()) };
        true
    }
    fn write(&self, at: usize, bytes: &[u8]) -> bool {
        let Some(base) = game_base() else { return false };
        if !reachable(base + at, bytes.len(), true) { return false; }
        // SAFETY: writable memory of the game image, checked just above; only the slot `look` names.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), (base + at) as *mut u8, bytes.len()) };
        true
    }
    fn number(&self, i: usize) -> f64 { self.lock().0.numbers[i] }
    fn set_number(&self, i: usize, v: f64) {
        self.lock().0.numbers[i] = v.clamp(NUMBERS[i].4, NUMBERS[i].5);
        self.changed();
    }
    fn mute(&self) -> bool { self.lock().0.mute }
    fn load(&self, name: &str) -> String { self.lock().0.text(name).to_owned() }
    fn keep(&self, name: &str, text: &str) -> bool {
        self.lock().0.set_text(name, text);
        self.changed();
        true
    }
    fn fly_key(&self) -> String { keys::chord_name(Keys::load(&self.load("keys")).chords[keys::FLY]) }
}
/// The game image, for the build `look` knows only.
fn game_base() -> Option<usize> {
    let vh = VH.get()?;
    // SAFETY: plain calls.
    let (base, build) = unsafe { ((vh.game_base)() as usize, (vh.game_version)()) };
    (base != 0 && build == KNOWN_BUILD).then_some(base)
}

/// The folder of the .asi: ViceHook loads a copy from the temporary folder, but says where the file is.
fn settings_folder() -> PathBuf {
    let path_of = |m: H| {
        let mut buf = vec![0u16; 1024];
        // SAFETY: the buffer is as long as we say.
        let n = unsafe { GetModuleFileNameW(m, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        (n > 0 && n < buf.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    };
    let mut temp = vec![0u16; 1024];
    // SAFETY: as above.
    let n = unsafe { GetTempPathW(temp.len() as u32, temp.as_mut_ptr()) } as usize;
    let temp = String::from_utf16_lossy(&temp[..n.min(temp.len())]).to_ascii_lowercase();
    let mine = path_of(MODULE.load(Ordering::Relaxed) as H).filter(|p| temp.is_empty() || !p.to_string_lossy().to_ascii_lowercase().starts_with(&temp));
    // SAFETY: a plain lookup.
    let hook = path_of(unsafe { GetModuleHandleW(wide("ViceHook.dll").as_ptr()) });
    mine.or(hook).and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."))
}

/// The game window's size: ViceHook draws in fractions of it.
fn window() -> (f32, f32) {
    static SEEN: Mutex<Option<(Instant, (f32, f32))>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, size)) = *seen && at.elapsed() < Duration::from_secs(1) { return size; }
    // SAFETY: plain window queries; the rectangle is ours.
    let size = unsafe {
        let mut w = FindWindowW(wide("sgaWindowClass").as_ptr(), std::ptr::null());
        if w.is_null() {
            let front = GetForegroundWindow();
            let mut pid = 0;
            GetWindowThreadProcessId(front, &mut pid);
            if pid == GetCurrentProcessId() { w = front; }
        }
        let mut r = [0i32; 4];
        (!w.is_null() && GetClientRect(w, &mut r) != 0 && r[2] > r[0] + 100 && r[3] > r[1] + 100)
            .then(|| ((r[2] - r[0]) as f32, (r[3] - r[1]) as f32))
            .unwrap_or((1920.0, 1080.0))
    };
    *seen = Some((Instant::now(), size));
    size
}

/// The display, drawn with ViceHook's overlay calls, which take fractions of the window.
struct Screen<'a> { vh: &'a Vh, w: f32, h: f32 }
fn rgba(c: [f32; 4]) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    b(c[0]) << 24 | b(c[1]) << 16 | b(c[2]) << 8 | b(c[3])
}
/// Text of size 1 is this many pixels high on a picture 1080 high; the display scales sizes itself.
const EM: f32 = 16.0;
impl osd::Canvas for Screen<'_> {
    fn size(&self) -> (f32, f32) { (self.w, self.h) }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, colour: [f32; 4], round: f32) {
        if colour[3] <= 0.0 || w <= 0.0 || h <= 0.0 { return; }
        let r = round.min(w / 2.0).min(h / 2.0);
        // SAFETY: ViceHook's drawing calls; the points live through the call.
        unsafe {
            match self.vh.draw_poly {
                Some(poly) if r >= 1.5 => {
                    const STEPS: usize = 5;
                    let mut xy = Vec::with_capacity(4 * (STEPS + 1) * 2);
                    for (cx, cy, from) in [(x + w - r, y + r, -0.5f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 0.5), (x + r, y + r, 1.0)] {
                        for s in 0..=STEPS {
                            let a = (from + 0.5 * s as f32 / STEPS as f32) * std::f32::consts::PI;
                            xy.extend([(cx + r * a.cos()) / self.w, (cy + r * a.sin()) / self.h]);
                        }
                    }
                    poly(xy.as_ptr(), (xy.len() / 2) as i32, rgba(colour));
                }
                _ => (self.vh.draw_rect)(x / self.w, y / self.h, w / self.w, h / self.h, rgba(colour)),
            }
        }
    }
    fn line(&self, a: (f32, f32), b: (f32, f32), colour: [f32; 4], thick: f32) {
        if colour[3] <= 0.0 { return; }
        if let Some(line) = self.vh.draw_line {
            // SAFETY: ViceHook's drawing call.
            unsafe { line(a.0 / self.w, a.1 / self.h, b.0 / self.w, b.1 / self.h, thick.max(1.0) / self.h, rgba(colour)) };
            return;
        }
        // an older ViceHook: a row of small squares
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let steps = (dx.abs().max(dy.abs()) / thick.max(1.0)).ceil().clamp(1.0, 400.0) as usize;
        let t = thick.max(1.0);
        for i in 0..=steps {
            let k = i as f32 / steps as f32;
            self.rect(a.0 + dx * k - t / 2.0, a.1 + dy * k - t / 2.0, t, t, colour, 0.0);
        }
    }
    fn text(&self, x: f32, y: f32, text: &str, size: f32, colour: [f32; 4]) {
        if colour[3] <= 0.0 || text.is_empty() { return; }
        // SAFETY: a NUL-ended string for the duration of the call.
        unsafe { (self.vh.draw_text)(c_text(text).as_ptr(), x / self.w, y / self.h, EM * size / self.h, rgba(colour), 0) };
    }
    fn measure(&self, text: &str, size: f32) -> (f32, f32) {
        let px = EM * size;
        // SAFETY: as in `text`.
        let measured = self.vh.text_width.map(|f| unsafe { f(c_text(text).as_ptr(), px / self.h) } * self.w).filter(|w| *w > 0.0 || text.is_empty());
        (measured.unwrap_or_else(|| osd::segoe_em(text) * px), px)
    }
}

/// The time of the last frame, in ms since the mod started: the threads stop a while after it
/// stops (the plugins were reloaded, or the game is closing).
static BEAT: AtomicU64 = AtomicU64::new(0);
fn since_start() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}
fn alive() -> bool { since_start().saturating_sub(BEAT.load(Ordering::Acquire)) < 3000 }

#[repr(C)]
struct WaveFormat { tag: u16, channels: u16, rate: u32, bytes_per_second: u32, align: u16, bits: u16, extra: u16 }
#[repr(C)]
struct WaveHeader { data: *mut u8, len: u32, recorded: u32, user: usize, flags: u32, loops: u32, next: *mut WaveHeader, reserved: usize }
const PREPARED: u32 = 2;
const DONE: u32 = 1;

/// The sound thread: about 50 ms queued with winmm while there is something to hear.
fn play(shared: Arc<sound::Shared>) {
    const FRAMES: usize = 400;
    const COUNT: usize = 6;
    // Never freed: winmm may still read them after this thread ends.
    let samples: &'static mut [[i16; FRAMES * 2]; COUNT] = Box::leak(Box::new([[0; FRAMES * 2]; COUNT]));
    let headers: &'static mut [WaveHeader; COUNT] = Box::leak(Box::new(std::array::from_fn(|i| WaveHeader {
        data: samples[i].as_mut_ptr().cast(), len: (FRAMES * 4) as u32, recorded: 0, user: 0, flags: 0, loops: 0, next: std::ptr::null_mut(), reserved: 0,
    })));
    let format = WaveFormat { tag: 1, channels: 2, rate: sound::RATE as u32, bytes_per_second: sound::RATE as u32 * 4, align: 4, bits: 16, extra: 0 };
    let (mut synth, mut block) = (sound::Synth::new(), vec![0.0f32; FRAMES * 2]);
    let (mut out, mut retry): (H, Instant) = (std::ptr::null_mut(), Instant::now());
    let size = size_of::<WaveHeader>() as u32;
    while alive() {
        let (now, said) = *shared.now.lock().unwrap_or_else(|e| e.into_inner());
        let heard = said.is_some_and(|t| t.elapsed() < Duration::from_millis(200));
        if !heard && synth.silent() {
            std::thread::sleep(Duration::from_millis(30));
            continue;
        }
        if out.is_null() && Instant::now() >= retry {
            retry = Instant::now() + Duration::from_secs(3);
            // SAFETY: a plain call with our format; no callback.
            if unsafe { waveOutOpen(&mut out, u32::MAX, &format, 0, 0, 0) } != 0 { out = std::ptr::null_mut(); }
        }
        if !out.is_null() {
            for (h, buffer) in headers.iter_mut().zip(samples.iter_mut()) {
                // SAFETY: winmm sets the flags from its own thread.
                let flags = unsafe { std::ptr::read_volatile(&h.flags) };
                if flags & PREPARED != 0 && flags & DONE == 0 { continue; }
                synth.fill(now, heard, &mut block);
                for (s, v) in buffer.iter_mut().zip(&block) { *s = (v.clamp(-1.0, 1.0) * 32767.0) as i16; }
                // SAFETY: the header and its samples live for ever; winmm owns them until DONE.
                unsafe {
                    if flags & PREPARED == 0 { waveOutPrepareHeader(out, h, size); }
                    waveOutWrite(out, h, size);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    if !out.is_null() {
        // SAFETY: stops the queue, then hands the headers back before closing.
        unsafe {
            waveOutReset(out);
            for h in headers.iter_mut() { waveOutUnprepareHeader(out, h, size); }
            waveOutClose(out);
        }
    }
}

#[derive(Default)]
struct Threads { sound: Option<JoinHandle<()>>, pads: Option<JoinHandle<()>>, pinned: bool }
impl Threads {
    /// Starts what is not running, again after a long load or a reload.
    fn keep(&mut self, fpv: &Fpv<Vice>) {
        if !self.pinned {
            // Our threads must outlive the plugin being unloaded on a reload: the module stays.
            let mut h = std::ptr::null_mut();
            // SAFETY: FROM_ADDRESS | PIN, with an address inside this module.
            self.pinned = unsafe { GetModuleHandleExW(4 | 1, script_main as *const u16, &mut h) } != 0;
            if !self.pinned { return; }
        }
        if self.sound.as_ref().is_none_or(JoinHandle::is_finished) {
            let shared = fpv.sound.clone();
            self.sound = std::thread::Builder::new().name("fpv-drone-sound".into()).spawn(move || play(shared)).ok();
        }
        if self.pads.as_ref().is_none_or(JoinHandle::is_finished) {
            let shared = fpv.pads.clone();
            self.pads = std::thread::Builder::new().name("fpv-drone-pads".into()).spawn(move || pads_win::run(&shared, &alive)).ok();
        }
    }
}

fn frame(fpv: &Fpv<Vice>, vh: &Vh) {
    let mut me = [0u64; 2];
    let ready = fpv.game.native(PLAYER_PED_ID, &[], &mut me) && me != [0; 2] && {
        let mut yes = [0u64; 1];
        fpv.game.native(EXISTS, &me, &mut yes) && yes[0] & 0xFF != 0
    };
    fpv.tick(ready);
    // the menu's arrows, Enter and Escape are not the game's while it is open
    // SAFETY: a plain call; it lasts this frame.
    if fpv.menu_open() { unsafe { (vh.block)(BLOCK_KEYBOARD | BLOCK_PAD_NAV) } }
    let (w, h) = window();
    let screen = Screen { vh, w, h };
    fpv.draw(&screen);
    fpv.game.draw_message(&screen);
    fpv.game.flush();
}

extern "C" fn script_main() {
    let Some(vh) = VH.get() else { return };
    let fpv = FPV.get_or_init(|| Fpv::new(Vice::new(vh)));
    let keys = Keys::load(&fpv.game.load("keys"));
    fpv.game.log(&format!("{}: {} flies, {} opens the menu", concat!("Grand Theft Drone VI ", env!("CARGO_PKG_VERSION")),
        keys::chord_name(keys.chords[keys::FLY]), keys::chord_name(keys.chords[keys::MENU])));
    let mut threads = Threads::default();
    loop {
        BEAT.store(since_start(), Ordering::Release);
        threads.keep(fpv);
        let _ = catch_unwind(AssertUnwindSafe(|| frame(fpv, vh)));
        // SAFETY: on our script's fiber, as ViceHook asks.
        unsafe { (vh.script_wait)(0) };
    }
}

extern "C" fn on_key(key: u32, _repeats: u16, _scan: u8, _extended: i32, alt: i32, _was_down: i32, up: i32) {
    // pads' buttons come here too, as VK_GAMEPAD_*: the mod reads controllers itself
    if up != 0 || key == 0 || key > 0xFE || (0xC3..=0xDA).contains(&key) { return; }
    let Some(fpv) = FPV.get() else { return };
    // SAFETY: plain calls.
    let held = |vk: i32| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
    let mods = if held(0x11) { MOD_CTRL } else { 0 } | if held(0x10) { MOD_SHIFT } else { 0 } | if alt != 0 || held(0x12) { MOD_ALT } else { 0 };
    let _ = catch_unwind(AssertUnwindSafe(|| fpv.key(key as u8, true, mods)));
}

/// Registers the script and the keys with ViceHook, as Script Hook V plugins do.
#[unsafe(no_mangle)]
pub extern "system" fn DllMain(module: H, reason: u32, reserved: *mut c_void) -> i32 {
    const ATTACH: u32 = 1;
    const DETACH: u32 = 0;
    match reason {
        ATTACH => {
            MODULE.store(module as usize, Ordering::Relaxed);
            if let Some(vh) = Vh::find() && VH.set(vh).is_ok() && let Some(vh) = VH.get() {
                // SAFETY: ViceHook's own calls for a plugin that is being loaded.
                unsafe {
                    (vh.script_register)(module, script_main);
                    (vh.key_register)(on_key);
                }
            }
        }
        // a reload, before anything was pinned (the process ending needs nothing)
        DETACH if reserved.is_null() => {
            if let Some(vh) = VH.get() {
                // SAFETY: as above.
                unsafe {
                    (vh.key_unregister)(on_key);
                    (vh.script_unregister)(module);
                }
            }
        }
        _ => {}
    }
    1
}
