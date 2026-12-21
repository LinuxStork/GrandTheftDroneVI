//! FPV drone: a drone of our own, flown with an RC radio or a gamepad and seen
//! through a script camera, with the player frozen meanwhile. While one of the game's own drones is in
//! use (a race), that one is flown instead: it stays the game's, only its speed and tilt come from here.
mod controls;
mod look;
mod osd;
mod pads;
mod sim;
mod sound;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;

use pengvin_mod::actions::{ActionId, KeyChord};
use pengvin_mod::input::{BLOCK_ALL_PAD, BLOCK_KEYBOARD, BLOCK_MOUSE, MOD_SHIFT, VK_A, VK_BACK, VK_D, VK_DOWN, VK_ESCAPE, VK_F10, VK_F11, VK_LEFT, VK_RETURN, VK_RIGHT, VK_S, VK_SPACE, VK_TAB, VK_UP, VK_W};
use pengvin_mod::overlay::Overlay;
use pengvin_mod::{Host, LogLevel, NativeMod, declare_mod};
use sim::{Drone, Input, Tune, V, add, axes, angles, dot, len, mul, qmul, rate, turn, wind};
use controls::{Controls, Reading};
use look::Look;
use osd::{Key, Osd, Show, Status};
use sound::Sound;

const PLAYER_PED_ID: u64 = 0x6471F11FF69D8A77;
const EXISTS: u64 = 0xD1F0E9882BD42914;
const DEAD: u64 = 0x18AFB44582A4E077;
const COORDS: u64 = 0x6C660BB25792A0F9;
const IN_VEHICLE: u64 = 0xE2DA35F466854298;
const FREEZE: u64 = 0x294E68AB82610485;
const INVINCIBLE: u64 = 0x3BD903475A3C78C9;
const FADED_OUT: u64 = 0x20D007B80AB8D37F;
const CAM_COORD: u64 = 0x13D4BE90ACAD1FDA;
const CAM_ROT: u64 = 0x7A22D9359FD97A42;
const CAM_CREATE: u64 = 0x15B993B9A8320786;
const CAM_DESTROY: u64 = 0x2802AEBAB1981F49;
const CAM_ACTIVE: u64 = 0x9EC7FF3778D6A435;
const CAM_SET_COORD: u64 = 0x611B6219061182BE;
const CAM_SET_ROT: u64 = 0xF52878E69C20597E;
const CAM_SET_FOV: u64 = 0x77262BD6D89991A6;
const CAM_NEAR: u64 = 0x8D59EC9B56DBFD7D;
const CAM_BLUR: u64 = 0x9BE7E061BA0276EC;
const RENDER_CAMS: u64 = 0x1B6BD1B0CCD7EE98;
const FOCUS: u64 = 0x99BABF1DDA091077;
const CLEAR_FOCUS: u64 = 0x1B6C104179335083;
const RAY: u64 = 0x5CE1AA79C886F927;
const RAY_RESULT: u64 = 0xAEF704E212175383;

const TYPE: u64 = 0x5B994B1F68096953;
const MODEL: u64 = 0x6DEF2C9A2589560C;
const ROTATION: u64 = 0x3CD34B701F635079;
const VELOCITY: u64 = 0x27306B56B7FA2D4E;
const ATTACHED_TO: u64 = 0x75A99B7EA928EC77;
const ENTITY_SCRIPT: u64 = 0x5B4D4934A2E49B9E;
const GAMEPLAY_CAM: u64 = 0xB7CB1BED799F158E;
const SET_VELOCITY: u64 = 0x91692E90E3664484;
const SET_ROTATION: u64 = 0x0121BBE16337CEB2;
const SET_SPIN: u64 = 0x6C024422F1CAC1EA;
const SET_COORDS: u64 = 0x53E25C7ADC65CCAE;

const ENGINE_ON: u64 = 0x3465D18749B305EB;
const WIND_SPEED: u64 = 0xFBEEAF5B004818B1;
const RAIN_LEVEL: u64 = 0x3ECFDDB46CE4A0B3;

/// The settings that are numbers: key, name, about, default, lowest, highest, step.
/// The first nine are the rates: roll, pitch, yaw, each centre, max, expo.
type Number = (&'static str, &'static str, &'static str, f64, f64, f64, f64);
const CENTRE: &str = "Degrees per second around the stick's centre: how direct it feels.";
const MAX: &str = "Degrees per second at full stick.";
const EXPO: &str = "Higher is softer in the middle of the stick.";
const NUMBERS: [Number; 20] = [
    ("roll_centre", "Roll centre", CENTRE, 70.0, 10.0, 500.0, 5.0),
    ("roll_max", "Roll max", MAX, 670.0, 100.0, 1500.0, 10.0),
    ("roll_expo", "Roll expo", EXPO, 0.0, 0.0, 1.0, 0.05),
    ("pitch_centre", "Pitch centre", CENTRE, 70.0, 10.0, 500.0, 5.0),
    ("pitch_max", "Pitch max", MAX, 670.0, 100.0, 1500.0, 10.0),
    ("pitch_expo", "Pitch expo", EXPO, 0.0, 0.0, 1.0, 0.05),
    ("yaw_centre", "Yaw centre", CENTRE, 70.0, 10.0, 500.0, 5.0),
    ("yaw_max", "Yaw max", MAX, 670.0, 100.0, 1500.0, 10.0),
    ("yaw_expo", "Yaw expo", EXPO, 0.0, 0.0, 1.0, 0.05),
    ("gravity", "Gravity", "1 is real. Higher falls faster.", 1.0, 0.5, 2.5, 0.05),
    ("power", "Power", "Thrust compared with weight.", 7.0, 2.0, 15.0, 0.5),
    ("drag", "Air drag", "Higher slows it down sooner, and wind pushes it more.", 1.0, 0.2, 3.0, 0.1),
    ("wind", "Weather wind", "How much of the game's wind reaches the drone. 0 is off.", 1.0, 0.0, 3.0, 0.1),
    ("extra_wind", "Extra wind", "Metres per second on top, whatever the weather.", 0.0, 0.0, 20.0, 1.0),
    ("tilt", "Camera tilt", "Degrees up.", 25.0, 0.0, 60.0, 1.0),
    ("fov", "Field of view", "Degrees.", 85.0, 50.0, 120.0, 1.0),
    ("crash", "Crash speed", "Hitting something faster than this (m/s) is a crash. Not for the game's drone.", 7.0, 2.0, 100.0, 1.0),
    ("volume", "Sound volume", "Of everything the drone does. 0 is off.", 0.5, 0.0, 1.0, 0.05),
    ("air_sound", "Wind sound", "The air rushing past, from speed and wind. 1 is on, 0 is off.", 0.0, 0.0, 1.0, 1.0),
    ("look", "Drone camera look", "The grainy picture of GTA's own drones. 1 is on, 0 is off.", 0.0, 0.0, 1.0, 1.0),
];
const GRAVITY: usize = 9;
const POWER: usize = 10;
const DRAG: usize = 11;
const WIND: usize = 12;
const EXTRA_WIND: usize = 13;
const TILT: usize = 14;
const FOV: usize = 15;
const CRASH: usize = 16;
const VOLUME: usize = 17;
const AIR_SOUND: usize = 18;
const LOOK: usize = 19;
/// Rates for all three: centre, max, expo.
const PRESETS: [(&str, [[f64; 3]; 3]); 4] = [
    ("Smooth", [[50.0, 400.0, 0.2], [50.0, 400.0, 0.2], [50.0, 300.0, 0.2]]),
    ("Betaflight", [[70.0, 670.0, 0.0]; 3]),
    ("Race", [[150.0, 600.0, 0.1], [150.0, 600.0, 0.1], [130.0, 500.0, 0.1]]),
    ("Freestyle", [[120.0, 850.0, 0.4], [120.0, 850.0, 0.4], [100.0, 650.0, 0.3]]),
];

const RADIUS: f64 = 0.12;
const CAMERAS: [&str; 2] = ["DEFAULT_SCRIPTED_CAMERA", "DEFAULT_SCRIPTED_FLY_CAMERA"];
type Ent = [u64; 2];

fn joaat(s: &str) -> u32 {
    let mut h = s.bytes().fold(0u32, |h, b| {
        let h = h.wrapping_add(u32::from(b.to_ascii_lowercase()));
        let h = h.wrapping_add(h << 10);
        h ^ (h >> 6)
    });
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}
fn fbits(v: f64) -> u64 { u64::from((v as f32).to_bits()) }
fn cells(v: V) -> [u64; 2] { [fbits(v[0]) | fbits(v[1]) << 32, fbits(v[2])] }
fn vec3(r: [u64; 2]) -> V {
    [r[0] as u32, (r[0] >> 32) as u32, r[1] as u32].map(|b| f64::from(f32::from_bits(b)))
}

struct Ids { numbers: [u32; NUMBERS.len()], mute: u32 }

struct Flight {
    drone: Drone,
    launch: (V, f64),
    player: Ent,
    cam: i32,
    cam_try: usize,
    cam_made: Instant,
    cam_ok: bool,
    last: Instant,
    armed: bool,
    crashed: Option<Instant>,
    throttle: f64,
    sticks: Input,
    /// For the display: seconds armed, metres flown, top speed, and the pull on it in g with the speed before.
    time: f64,
    trip: f64,
    top_speed: f64,
    g: f64,
    vel: V,
    /// Knocks so far, and how fast the last one was.
    knocks: (u32, f64),
    /// The wind on it now, how sheltered it is (0..1), and the weather's own numbers.
    wind: V,
    open: f64,
    weather: (f64, f64),
    taken: Option<Taken>,
}
/// One of the game's drones that we fly.
struct Taken {
    e: Ent,
    /// Ours since the first throttle; the game holds it until then.
    lifted: bool,
    /// Whether it goes at the speed we give it: not known yet, yes, or no (then it is placed instead).
    obeys: Option<bool>,
    asked: f64,
    got: f64,
    pos: V,
    /// Added to the speed we give it, as the game always takes a little off.
    extra: V,
    /// The game showed its ordinary camera before, not one of a script's.
    plain_view: bool,
    log_at: Instant,
    logs: u32,
    /// When we last switched its engine off, which is what makes the game's own sound.
    muted: Option<Instant>,
}
/// The player stays frozen until the ground under them is loaded again.
struct Landing { player: Ent, since: Instant }

#[derive(Clone, Copy, Default, PartialEq)]
enum Page { #[default] Rates, Osd, Controls }

#[derive(Default)]
struct State {
    controls: Option<Controls>,
    /// The controller, as of the last tick.
    now: Reading,
    toggle: bool,
    reset: bool,
    flight: Option<Flight>,
    landing: Option<Landing>,
    /// The menu's selected row while it is open, and the one it had last.
    menu: Option<usize>,
    row: usize,
    look: Look,
    /// What is shown over the picture, once read from its file, and the menu's page.
    osd: Option<Osd>,
    page: Page,
    /// The screen's width over its height.
    wide: f32,
}

struct Fpv { host: Host, state: Mutex<State>, ids: OnceLock<Ids>, born: Instant, wind_from: f64, sound: Arc<sound::Shared>, player: Mutex<Option<JoinHandle<()>>>, pads: Arc<pads::Shared>, reader: Mutex<Option<JoinHandle<()>>> }

impl Fpv {
    fn lock(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(|e| e.into_inner()) }
    fn call<const N: usize>(&self, hash: u64, args: &[u64]) -> Option<[u64; N]> {
        let n = self.host.natives();
        // SAFETY: called only from `tick`, on the title's script thread, with that native's cells.
        n.exists(hash).then(|| unsafe { n.call::<N>(hash, args) }).flatten()
    }
    fn run(&self, hash: u64, args: &[u64]) -> bool {
        let n = self.host.natives();
        // SAFETY: as in `call`.
        n.exists(hash) && unsafe { n.call_void(hash, args) }
    }
    fn yes(&self, hash: u64, args: &[u64]) -> bool { self.call::<1>(hash, args).is_some_and(|r| r[0] & 0xFF != 0) }
    fn say(&self, text: &str) {
        self.host.log(LogLevel::Info, text);
        self.host.toast(text, 4000);
    }

    /// Where a line from `a` to `b` first meets something, and that surface's direction.
    fn ray(&self, a: V, b: V, ignore: Ent) -> Option<(V, V)> { self.ray_to(a, b, ignore).map(|r| (r.0, r.1)) }

    /// The same, and the entity it met (zeros for the ground and buildings).
    fn ray_to(&self, a: V, b: V, ignore: Ent) -> Option<(V, V, Ent)> {
        #[repr(C, align(16))]
        struct Out([u64; 2]);
        let (from, to) = (cells(a), cells(b));
        let h = self.call::<1>(RAY, &[from[0], from[1], to[0], to[1], 0xFFFF_FFFF, ignore[0], ignore[1], 7])?[0] as u32;
        if h == 0 { return None; }
        let mut o = [Out([0; 2]), Out([0; 2]), Out([0; 2]), Out([0; 2])];
        let p = o.as_mut_ptr() as u64;
        let done = self.call::<1>(RAY_RESULT, &[u64::from(h), p, p + 16, p + 32, p + 48, 0])?[0] as u32 == 2;
        // SAFETY: a plain read of our own cells, which the native wrote through the pointers above.
        let o = unsafe { std::ptr::read_volatile(&o) };
        let (at, normal) = (vec3(o[1].0), vec3(o[2].0));
        let size = len(normal);
        (done && o[0].0[0] & 0xFF != 0 && at.iter().all(|v| v.is_finite()) && (0.5..2.0).contains(&size))
            .then(|| (at, mul(normal, 1.0 / size), o[3].0))
    }

    fn log(&self, text: &str) { self.host.log(LogLevel::Info, text); }
    fn get(&self, hash: u64, e: Ent) -> Option<V> {
        match hash {
            ROTATION => self.call::<2>(hash, &[e[0], e[1], 2]),
            VELOCITY => self.call::<2>(hash, &[e[0], e[1], 0xFFFF_FFFF]),
            _ => self.call::<2>(hash, &e),
        }
        .map(vec3)
        .filter(|v| v.iter().all(|x| x.is_finite()))
    }
    fn describe(&self, e: Ent) -> String {
        let n = |h| self.call::<1>(h, &e).map_or(0, |r| r[0]);
        let to = self.call::<2>(ATTACHED_TO, &e).unwrap_or([0; 2]);
        format!("{:x}:{:x} type={} model={:#x} script={:#x} pos={:.2?} rot={:.2?} vel={:.2?} attached={:x}:{:x}",
            e[0], e[1], n(TYPE) as u32, n(MODEL), n(ENTITY_SCRIPT) as u32, self.get(COORDS, e), self.get(ROTATION, e), self.get(VELOCITY, e), to[0], to[1])
    }

    /// The game's drone the camera is on: what most short lines through the camera meet, else what is
    /// straight ahead of it (a view from behind). `skip`: the player and their vehicle.
    fn find_drone(&self, cam: V, rot: V, skip: [Ent; 2]) -> Option<Ent> {
        let usable = |e: Ent| e != [0; 2] && !skip.contains(&e) && self.yes(EXISTS, &e) && self.call::<1>(TYPE, &e).is_some_and(|r| r[0] as u32 != 1);
        let mut near: Vec<(Ent, u32)> = Vec::new();
        for i in 0..27 {
            let d = [f64::from(i % 3) - 1.0, f64::from(i / 3 % 3) - 1.0, f64::from(i / 9) - 1.0];
            if len(d) == 0.0 { continue; }
            let d = mul(d, 2.0 / len(d));
            if let Some((_, _, e)) = self.ray_to(add(cam, d), add(cam, mul(d, -1.0)), skip[0]) && usable(e) {
                match near.iter_mut().find(|n| n.0 == e) { Some(n) => n.1 += 1, None => near.push((e, 1)) }
            }
        }
        for (e, n) in &near { self.log(&format!("near the camera, {n} lines: {}", self.describe(*e))); }
        let mut found = near.iter().max_by_key(|n| n.1).map(|n| n.0);
        if found.is_none() {
            let (p, y) = (rot[0], rot[2]);
            let ahead = [-y.sin() * p.cos(), y.cos() * p.cos(), p.sin()];
            for down in [0.0, -0.08, -0.16, -0.24, 0.08] {
                let to = add(cam, mul(add(ahead, [0.0, 0.0, down]), 12.0));
                if let Some((_, _, e)) = self.ray_to(cam, to, skip[0]) && usable(e) {
                    self.log(&format!("ahead of the camera: {}", self.describe(e)));
                    found = found.or(Some(e));
                }
            }
        }
        let mut e = found?;
        for _ in 0..3 {
            match self.call::<2>(ATTACHED_TO, &e) { Some(to) if usable(to) => e = to, _ => break }
        }
        Some(e)
    }

    /// Whether the vehicle the player counts as sitting in is really a drone: no known kind of
    /// vehicle, and small.
    fn is_drone(&self, car: Ent) -> bool {
        const DIMENSIONS: u64 = 0x2FAB58182347222A;
        const KINDS: [(&str, u64); 8] = [
            ("car", 0x53852E42645E00E9), ("bike", 0xDEDA33888CCE42E0), ("bicycle", 0xD7CA5AE9D45F5198),
            ("boat", 0xA48BC4EA86630383), ("plane", 0x535078529427C5E3), ("quad bike", 0xEAFCEB0E8164EABF),
            ("train", 0x3E120E8B03F73707), ("jetski", 0xB9874E62FB539C94),
        ];
        #[repr(C, align(32))]
        struct Out([f32; 8]);
        let model = self.call::<1>(MODEL, &car).map_or(0, |r| r[0]);
        let kind = KINDS.iter().find(|k| self.yes(k.1, &[model])).map(|k| k.0);
        let mut o = [Out([0.0; 8]), Out([0.0; 8])];
        let at = o.as_mut_ptr() as u64;
        self.run(DIMENSIONS, &[model, at, at + 32]);
        // SAFETY: a plain read of our own floats, which the native wrote through the pointers above.
        let o = unsafe { std::ptr::read_volatile(&o) };
        let size: [f32; 3] = std::array::from_fn(|i| o[1].0[i] - o[0].0[i]);
        let known = size.iter().all(|v| v.is_finite() && *v > 0.0);
        let drone = kind.is_none() && (!known || size[0].max(size[1]) < 2.5);
        self.log(&format!("in a vehicle: {} kind={kind:?} size={size:.2?} drone={drone}", self.describe(car)));
        drone
    }

    /// Takes the game's drone over if the camera is away from the player. True: that settled it.
    fn take(&self, s: &mut State, me: Ent, at: V, cam: V, rot: V) -> bool {
        const USING: u64 = 0xE5D157829F6B52FE;
        let car = self.call::<2>(USING, &[me[0], me[1], 0]).unwrap_or([0; 2]);
        let away = len(add(cam, mul(at, -1.0)));
        let inside = self.yes(EXISTS, &car) && self.is_drone(car);
        if !inside && away < if car == [0; 2] { 8.0 } else { 25.0 } { return false; }
        let plain_view = self.yes(GAMEPLAY_CAM, &[]);
        self.log(&format!("camera is {away:.1} m from the player at {cam:.2?} rot={rot:.2?} plain_view={plain_view}"));
        self.log(&format!("player: {}", self.describe(me)));
        let Some(e) = (if inside { Some(car) } else { self.find_drone(cam, rot, [me, car]) }) else {
            self.say("FPV: could not find the game's drone. I wrote down what I saw.");
            return true;
        };
        self.log(&format!("taking over: {}", self.describe(e)));
        let pos = self.get(COORDS, e).unwrap_or(cam);
        let yaw = self.get(ROTATION, e).map_or(rot[2], |r| r[2]);
        let now = Instant::now();
        let mut f = Flight {
            drone: Drone::at(pos, yaw), launch: (pos, yaw), player: me, cam: -1, cam_try: 0, cam_made: now,
            cam_ok: false, last: now, armed: false, crashed: None, throttle: 0.0, sticks: Input::default(), time: 0.0, trip: 0.0, top_speed: 0.0, g: 1.0, vel: [0.0; 3], knocks: (0, 0.0), wind: [0.0; 3], open: 0.0, weather: (0.0, 0.0),
            taken: Some(Taken { e, lifted: false, obeys: None, asked: 0.0, got: 0.0, pos, extra: [0.0; 3], plain_view, log_at: now, logs: 0, muted: None }),
        };
        if !self.make_cam(&mut f) { self.say("FPV: the game gave no camera."); return true; }
        s.landing = None;
        s.flight = Some(f);
        self.say("FPV: flying the game's drone. Throttle down to arm, then up. F10 stops.");
        true
    }

    fn unmute(&self, t: &mut Taken) {
        if t.muted.take().is_some() && self.yes(EXISTS, &t.e) { self.run(ENGINE_ON, &[t.e[0], t.e[1], 1, 1, 0]); }
    }

    /// One frame of the game's drone. False: it is gone.
    fn fly_taken(&self, f: &mut Flight, i: Input, tune: Tune, dt: f64, mute: bool) -> bool {
        let Some(t) = &mut f.taken else { return true };
        let e = t.e;
        if !self.yes(EXISTS, &e) { return false; }
        let (Some(pos), Some(vel)) = (self.get(COORDS, e), self.get(VELOCITY, e)) else { return false };
        let went = len(add(pos, mul(t.pos, -1.0)));
        if t.lifted && went > 5.0 + 3.0 * len(f.drone.vel) * dt {
            self.log(&format!("the game moved it {went:.1} m: waiting for the throttle again"));
            t.lifted = false;
            self.unmute(t);
        }
        // only while we fly it: on its own the game may need the engine to hold it
        if mute && t.lifted && t.muted.is_none_or(|m| m.elapsed().as_secs_f32() > 0.5) {
            self.run(ENGINE_ON, &[e[0], e[1], 0, 1, 1]);
            if t.muted.is_none() { self.log("switched the game's drone engine off for its sound"); }
            t.muted = Some(Instant::now());
        }
        t.pos = pos;
        if !t.lifted {
            let yaw = self.get(ROTATION, e).map_or(f.drone.yaw(), |r| r[2]);
            f.drone = Drone::at(pos, yaw);
            f.drone.vel = vel;
            t.extra = [0.0; 3];
            if !(f.armed && i.throttle > 0.08) { return true; }
            t.lifted = true;
            f.drone.step(i, f.armed, tune, dt);
        } else {
            if t.obeys.is_none() {
                t.got += went;
                if t.asked > 1.0 {
                    t.obeys = Some(t.got > 0.4 * t.asked);
                    self.log(&format!("asked {:.2} m, went {:.2} m: obeys={:?}", t.asked, t.got, t.obeys));
                }
            }
            if t.obeys != Some(false) {
                // Far from the speed we gave it: it met something, and the game decided how it goes on.
                if t.obeys == Some(true) {
                    let short = add(f.drone.vel, mul(vel, -1.0));
                    if len(short) > 4.0 {
                        f.knocks = (f.knocks.0 + 1, len(short));
                        f.drone.vel = vel;
                        t.extra = [0.0; 3];
                    } else {
                        t.extra = add(t.extra, mul(short, 0.1));
                        let most = 0.5 + 0.2 * len(f.drone.vel);
                        if len(t.extra) > most { t.extra = mul(t.extra, most / len(t.extra)); }
                    }
                }
                f.drone.pos = pos;
                f.drone.step(i, f.armed, tune, dt);
            } else {
                let before = f.drone.pos;
                f.drone.step(i, f.armed, tune, dt);
                let moved = add(f.drone.pos, mul(before, -1.0));
                let far = len(moved);
                if far > 1e-6 && let Some((at, normal)) = self.ray(before, add(before, mul(moved, (far + 0.25) / far)), e) {
                    let normal = if dot(normal, moved) > 0.0 { mul(normal, -1.0) } else { normal };
                    f.drone.hit(at, normal, 0.25);
                }
                let c = cells(f.drone.pos);
                self.run(SET_COORDS, &[e[0], e[1], c[0], c[1], 0, 0, 0, fbits(-1.0)]);
                t.pos = f.drone.pos;
            }
        }
        t.asked += len(f.drone.vel) * dt;
        let (v, r) = (cells(add(f.drone.vel, t.extra)), cells(angles(axes(f.drone.q))));
        self.run(SET_ROTATION, &[e[0], e[1], r[0], r[1], 2, 1]);
        self.run(SET_SPIN, &[e[0], e[1], 0, 0]);
        self.run(SET_VELOCITY, &[e[0], e[1], v[0], v[1]]);
        if t.logs < 60 && t.log_at.elapsed().as_secs_f32() > 0.5 {
            t.log_at = Instant::now();
            t.logs += 1;
            self.log(&format!("drone at {pos:.2?} goes {vel:.2?}, told {:.2?} + {:.2?}, obeys={:?}, wind {:.1?} open={:.2} weather={:.2?}", f.drone.vel, t.extra, t.obeys, f.wind, f.open, f.weather));
        }
        true
    }

    fn make_cam(&self, f: &mut Flight) -> bool {
        self.drop_cam(f);
        while let Some(name) = CAMERAS.get(f.cam_try) {
            f.cam_try += 1;
            let cam = self.call::<1>(CAM_CREATE, &[u64::from(joaat(name)), 0]).map_or(-1, |r| r[0] as i32);
            if cam < 0 { continue; }
            f.cam = cam;
            f.cam_made = Instant::now();
            let c = u64::from(cam as u32);
            self.run(CAM_NEAR, &[c, fbits(0.05)]);
            self.run(CAM_BLUR, &[c, 0]);
            self.run(CAM_ACTIVE, &[c, 1]);
            self.run(RENDER_CAMS, &[1, 0, 0, 1, 0, 0]);
            self.host.log(LogLevel::Info, &format!("camera {name}: {cam}"));
            return true;
        }
        false
    }
    fn drop_cam(&self, f: &mut Flight) {
        if f.cam >= 0 {
            self.run(CAM_ACTIVE, &[u64::from(f.cam as u32), 0]);
            self.run(CAM_DESTROY, &[u64::from(f.cam as u32), 0]);
            f.cam = -1;
        }
    }

    fn start(&self, s: &mut State, alive: bool) {
        if !alive { return self.say("FPV: no radio or gamepad. F11, then Tab to Controls, shows why."); }
        let me = self.call::<2>(PLAYER_PED_ID, &[]).unwrap_or([0; 2]);
        if me == [0, 0] || !self.yes(EXISTS, &me) || self.yes(DEAD, &me) { return; }
        let (Some(at), Some(rot)) = (self.call::<2>(COORDS, &me).map(vec3), self.call::<2>(CAM_ROT, &[2]).map(vec3)) else {
            return self.say("FPV: the game did not say where you are.");
        };
        if let Some(cam) = self.call::<2>(CAM_COORD, &[]).map(vec3) && self.take(s, me, at, cam, rot) { return; }
        if self.yes(IN_VEHICLE, &[me[0], me[1], 0, 0, 0]) { return self.say("FPV: get out of the vehicle first."); }
        let yaw = rot[2];
        let mut from = add(at, [-yaw.sin() * 1.5, yaw.cos() * 1.5, 0.2]);
        if self.ray(at, from, me).is_some() { from = add(at, [0.0, 0.0, 1.2]); }
        let now = Instant::now();
        let mut f = Flight {
            drone: Drone::at(from, yaw), launch: (from, yaw), player: me, cam: -1, cam_try: 0, cam_made: now,
            cam_ok: false, last: now, armed: false, crashed: None, throttle: 0.0, sticks: Input::default(), time: 0.0, trip: 0.0, top_speed: 0.0, g: 1.0, vel: [0.0; 3], knocks: (0, 0.0), wind: [0.0; 3], open: 0.0, weather: (0.0, 0.0), taken: None,
        };
        if !self.make_cam(&mut f) { return self.say("FPV: the game gave no camera."); }
        self.run(FREEZE, &[me[0], me[1], 1]);
        self.run(INVINCIBLE, &[me[0], me[1], 1]);
        s.landing = None;
        s.flight = Some(f);
        self.say("FPV: throttle down to arm. F10 stops.");
    }

    fn stop(&self, s: &mut State, why: &str) {
        let Some(mut f) = s.flight.take() else { return };
        self.drop_cam(&mut f);
        if let Some(t) = &mut f.taken {
            self.unmute(t);
            if t.plain_view { self.run(RENDER_CAMS, &[0, 0, 0, 1, 0, 0]); }
            if t.lifted && self.yes(EXISTS, &t.e) {
                let r = cells([0.0, 0.0, f.drone.yaw()]);
                self.run(SET_ROTATION, &[t.e[0], t.e[1], r[0], r[1], 2, 1]);
            }
            return self.say(why);
        }
        self.run(RENDER_CAMS, &[0, 0, 0, 1, 0, 0]);
        self.run(CLEAR_FOCUS, &[]);
        s.landing = Some(Landing { player: f.player, since: Instant::now() });
        self.say(why);
    }

    fn land(&self, s: &mut State) {
        let Some(l) = &s.landing else { return };
        let (p, waited) = (l.player, l.since.elapsed().as_secs_f32());
        let ground = || {
            let at = self.call::<2>(COORDS, &p).map(vec3)?;
            self.ray(add(at, [0.0, 0.0, 0.3]), add(at, [0.0, 0.0, -3.0]), p)
        };
        if waited < 0.3 || (waited < 10.0 && ground().is_none()) { return; }
        if self.yes(EXISTS, &p) {
            self.run(FREEZE, &[p[0], p[1], 0]);
            self.run(INVINCIBLE, &[p[0], p[1], 0]);
        }
        s.landing = None;
    }

    /// The wind where the drone is: the weather's, less near the ground and behind walls, none when it
    /// stands. The game does not tell where its wind comes from, so the direction is ours.
    fn blow(&self, f: &mut Flight, share: f64, more: f64, dt: f64) -> V {
        let read = |hash| self.call::<1>(hash, &[]).map(|r| f64::from(f32::from_bits(r[0] as u32))).filter(|v| v.is_finite()).unwrap_or(0.0);
        f.weather = (read(WIND_SPEED).clamp(0.0, 30.0), read(RAIN_LEVEL).clamp(0.0, 1.0));
        let speed = f.weather.0 * share + more;
        let rain = f.weather.1 * share.min(1.0);
        let (air, shake) = wind(self.born.elapsed().as_secs_f64(), self.wind_from, speed, rain);
        let strength = len(air);
        if strength < 0.05 {
            f.wind = [0.0; 3];
            return [0.0; 3];
        }
        let (at, skip) = (f.drone.pos, f.taken.as_ref().map_or(f.player, |t| t.e));
        let clear = |to: V, far: f64| self.ray(at, add(at, mul(to, far)), skip).map_or(far, |hit| len(add(hit.0, mul(at, -1.0))));
        let height = clear([0.0, 0.0, -1.0], 20.0);
        let wall = clear(mul(air, -1.0 / strength), 12.0);
        let open = if height < 0.3 { 0.0 } else { (0.5 + 0.5 * height / 20.0) * (0.25 + 0.75 * wall / 12.0) };
        f.open += (open - f.open) * (dt / 0.3).min(1.0);
        f.wind = mul(air, f.open);
        mul(shake, f.open)
    }

    fn fly(&self, s: &mut State, alive: bool) {
        let (Some(ids), Reading { input: i, arm: wanted, .. }) = (self.ids.get(), s.now) else { return };
        let Some(f) = &mut s.flight else { return };
        let own = f.taken.is_none();
        self.host.input().block_title(if own { BLOCK_KEYBOARD | BLOCK_MOUSE | BLOCK_ALL_PAD } else { BLOCK_MOUSE | BLOCK_ALL_PAD });
        if own { self.run(FREEZE, &[f.player[0], f.player[1], 1]); }
        let c = self.host.config();
        let dt = f.last.elapsed().as_secs_f64().min(0.05);
        f.last = Instant::now();
        f.throttle = i.throttle;
        f.sticks = i;

        if std::mem::take(&mut s.reset) && own {
            f.drone = Drone::at(f.launch.0, f.launch.1);
            (f.armed, f.crashed) = (false, None);
            (f.time, f.trip, f.top_speed) = (0.0, 0.0, 0.0);
        }
        if f.crashed.is_some_and(|t| t.elapsed().as_secs_f32() > 1.5) && i.throttle < 0.05 {
            let up = self.ray(f.drone.pos, add(f.drone.pos, [0.0, 0.0, 0.8]), f.player).is_none();
            f.drone = Drone::at(add(f.drone.pos, [0.0, 0.0, if up { 0.5 } else { 0.0 }]), f.drone.yaw());
            f.crashed = None;
        }
        if !alive || !wanted || f.crashed.is_some() {
            f.armed = false;
        } else if i.throttle < 0.05 {
            f.armed = true;
        }

        let n = |i: usize| c.get_float(ids.numbers[i]);
        let shake = self.blow(f, n(WIND), n(EXTRA_WIND), dt);
        let tune = Tune {
            rates: std::array::from_fn(|a| std::array::from_fn(|k| n(a * 3 + k))),
            power: n(POWER), drag: n(DRAG), gravity: n(GRAVITY), wind: f.wind, shake,
        };
        if !own && !self.fly_taken(f, i, tune, dt, c.get_bool(ids.mute)) { return self.stop(s, "FPV: the game took its drone away."); }
        let before = f.drone.pos;
        if own { f.drone.step(i, f.armed, tune, dt); }
        let moved = add(f.drone.pos, mul(before, -1.0));
        let far = len(moved);
        if far > 1e-6 {
            let end = add(before, mul(moved, (far + RADIUS) / far));
            if let Some((at, normal)) = self.ray(before, end, f.player) {
                let normal = if dot(normal, moved) > 0.0 { mul(normal, -1.0) } else { normal };
                let speed = f.drone.hit(at, normal, RADIUS);
                if speed > 1.5 { f.knocks = (f.knocks.0 + 1, speed); }
                if speed > n(CRASH) && f.crashed.is_none() {
                    f.crashed = Some(Instant::now());
                    f.armed = false;
                    // a crash tumbles it
                    f.drone.spin = [speed * 0.4, -speed * 0.3, speed * 0.2];
                }
            }
        }

        if f.armed {
            let speed = len(f.drone.vel);
            f.time += dt;
            f.trip += speed * dt;
            f.top_speed = f.top_speed.max(speed);
        }
        if dt > 0.0 {
            let pull = add(mul(add(f.drone.vel, mul(f.vel, -1.0)), 1.0 / dt), [0.0, 0.0, 9.81]);
            f.g += (len(pull).min(300.0) / 9.81 - f.g) * (dt / 0.1).min(1.0);
        }
        f.vel = f.drone.vel;

        let (up, load) = (axes(f.drone.q)[2], f.drone.thrust / (9.81 * tune.gravity * tune.power));
        let through_air = add(f.drone.vel, mul(f.wind, -1.0));
        *self.sound.now.lock().unwrap_or_else(|e| e.into_inner()) = (Sound {
            on: f.armed,
            load: load.clamp(0.0, 1.0) as f32,
            effort: f.drone.effort.map(|v| v as f32),
            air: if n(AIR_SOUND) > 0.5 { len(through_air) as f32 } else { 0.0 },
            wash: if load > 0.03 { ((-dot(through_air, up) - 2.0) / 8.0).clamp(0.0, 1.0) as f32 } else { 0.0 },
            volume: n(VOLUME) as f32,
            knocks: f.knocks.0,
            knock: f.knocks.1 as f32,
        }, Some(Instant::now()));

        let view = qmul(f.drone.q, turn([n(TILT).to_radians(), 0.0, 0.0]));
        // in front of the game's drone, so its own body is not in the way
        let [_, front, top] = axes(f.drone.q);
        let eye = if own { f.drone.pos } else { add(f.drone.pos, add(mul(front, 0.2), mul(top, 0.05))) };
        let (at, rot, cam) = (cells(eye), cells(angles(axes(view))), u64::from(f.cam as u32));
        self.run(CAM_SET_COORD, &[cam, at[0], at[1], 0]);
        self.run(CAM_SET_ROT, &[cam, rot[0], rot[1], 2, 0]);
        self.run(CAM_SET_FOV, &[cam, fbits(n(FOV))]);
        let v = cells(f.drone.vel);
        if own { self.run(FOCUS, &[at[0], at[1], v[0], v[1]]); }

        if !f.cam_ok && f.cam_made.elapsed().as_secs_f32() > 0.4 {
            let seen = self.call::<2>(CAM_COORD, &[]).map(vec3);
            f.cam_ok = seen.is_some_and(|p| len(add(p, mul(f.drone.pos, -1.0))) < 5.0);
            self.host.log(LogLevel::Info, &format!("camera check: ok={} seen={seen:?} drone={:?}", f.cam_ok, f.drone.pos));
            if !f.cam_ok && !self.make_cam(f) { self.stop(s, "FPV: the game does not show the drone's camera."); }
        }
    }

    fn step(&self, ready: bool) {
        let mut s = self.lock();
        let s = &mut *s;
        let devices = self.devices();
        s.now = s.controls.get_or_insert_with(|| self.load_controls()).read(&devices);
        let alive = s.now.alive;
        s.toggle |= s.now.start;
        s.reset |= s.now.reset;
        let game_look = s.flight.is_some() && self.ids.get().is_some_and(|ids| self.host.config().get_float(ids.numbers[LOOK]) > 0.5);
        if game_look { s.look.show(self.host); } else { s.look.hide(self.host); }
        if std::mem::take(&mut s.toggle) {
            if s.flight.is_some() { self.stop(s, "FPV: stopped."); } else if ready {
                if let Some(c) = &mut s.controls { c.disarm(); }
                self.start(s, alive);
            }
        }
        if let Some(f) = &s.flight {
            if !ready || self.yes(DEAD, &f.player) || self.yes(FADED_OUT, &[]) { self.stop(s, "FPV: stopped by the game."); }
        }
        if s.flight.is_some() { self.fly(s, alive); } else { s.reset = false; self.land(s); }
    }
}

impl Fpv {
    fn set_rates(&self, ids: &Ids, to: [[f64; 3]; 3]) {
        for (id, v) in ids.numbers.iter().zip(to.iter().flatten()) { self.host.config().set_float(*id, *v); }
    }
    fn rates(&self, ids: &Ids) -> [[f64; 3]; 3] {
        std::array::from_fn(|a| std::array::from_fn(|k| self.host.config().get_float(ids.numbers[a * 3 + k])))
    }
    fn change(&self, ids: &Ids, row: usize, way: f64, fast: bool) {
        if row == 0 {
            let n = PRESETS.len();
            let next = match (preset(self.rates(ids)), way > 0.0) {
                (Some(i), true) => (i + 1) % n,
                (Some(i), false) => (i + n - 1) % n,
                (None, _) => 1,
            };
            return self.set_rates(ids, PRESETS[next].1);
        }
        let (_, _, _, _, lo, hi, step) = NUMBERS[row - 1];
        let (id, c) = (ids.numbers[row - 1], self.host.config());
        c.set_float(id, moved(c.get_float(id), way * if fast { 5.0 } else { 1.0 }, lo, hi, step));
    }

    fn draw_menu(&self, o: &Overlay, ids: &Ids, row: usize, active: bool) {
        let k = (o.height / 1080.0).max(0.75);
        let (white, grey, blue) = ([0.95, 0.96, 0.98, 1.0], [0.65, 0.69, 0.75, 1.0], [0.35, 0.72, 1.0, 1.0]);
        let colours = [[1.0, 0.45, 0.4, 1.0], [0.45, 0.9, 0.55, 1.0], [0.4, 0.65, 1.0, 1.0]];
        let (x, y, line) = (40.0 * k, 90.0 * k, 29.0 * k);
        let (wide, rows) = (400.0 * k, NUMBERS.len() + 1);
        let tall = 56.0 * k + line * rows as f32 + 84.0 * k;
        o.rect(x, y, wide, tall, [0.04, 0.05, 0.07, 0.88], 10.0 * k);
        o.text(x + 18.0 * k, y + 14.0 * k, "GRAND THEFT DRONE VI", 1.2 * k, white, 0);
        let rates = self.rates(ids);
        for r in 0..rows {
            let top = y + 52.0 * k + line * r as f32;
            if r == row && active { o.rect(x + 8.0 * k, top - 3.0 * k, wide - 16.0 * k, line - 2.0 * k, [0.35, 0.72, 1.0, 0.22], 5.0 * k); }
            let (name, value) = if r == 0 {
                ("Rates preset", preset(rates).map_or("Custom", |i| PRESETS[i].0).to_owned())
            } else {
                let (n, v) = (NUMBERS[r - 1], self.host.config().get_float(ids.numbers[r - 1]));
                (n.1, if [LOOK, AIR_SOUND].contains(&(r - 1)) { if v > 0.5 { "On" } else { "Off" }.to_owned() } else if n.6 < 1.0 { format!("{v:.2}") } else { format!("{v:.0}") })
            };
            let value = if r == row && active { format!("<  {value}  >") } else { value };
            let colour = if r == row && active { white } else if (1..10).contains(&r) { colours[(r - 1) / 3] } else { grey };
            o.text(x + 18.0 * k, top, name, 0.95 * k, colour, 0);
            let tw = o.measure(&value, 0.95 * k).0;
            o.text(x + wide - 18.0 * k - tw, top, &value, 0.95 * k, if r == row && active { blue } else { white }, 0);
        }
        let foot = y + 60.0 * k + line * rows as f32;
        let about = if row == 0 { "Sets all nine rates at once." } else { NUMBERS[row - 1].2 };
        for (i, part) in wrap(about, 48).iter().enumerate() { o.text(x + 18.0 * k, foot + 20.0 * k * i as f32, part, 0.75 * k, white, 0); }
        o.text(x + 18.0 * k, foot + 46.0 * k, if active { "Arrows change, Shift = faster, Backspace = default, Tab = OSD" } else { "Tab = edit these" }, 0.7 * k, grey, 0);

        // the rate curves: stick from centre to full, against degrees per second
        let (px, py, size) = (x + wide + 14.0 * k, y, 260.0 * k);
        o.rect(px, py, size, size + 34.0 * k, [0.04, 0.05, 0.07, 0.88], 10.0 * k);
        let most = rates.iter().map(|r| r[1].max(r[0])).fold(100.0, f64::max);
        o.text(px + 14.0 * k, py + 10.0 * k, &format!("{most:.0} deg/s at full stick"), 0.75 * k, grey, 0);
        let (gx, gy, g) = (px + 14.0 * k, py + 34.0 * k, size - 28.0 * k);
        o.line(gx, gy + g, gx + g, gy + g, grey, k);
        o.line(gx, gy, gx, gy + g, grey, k);
        for (r, colour) in rates.iter().zip(colours) {
            let point = |i: i32| {
                let s = f64::from(i) / 24.0;
                (gx + g * s as f32, gy + g * (1.0 - rate(s, r[0], r[1], r[2]).to_degrees() / most) as f32)
            };
            for i in 0..24 {
                let (a, b) = (point(i), point(i + 1));
                o.line(a.0, a.1, b.0, b.1, colour, 2.5 * k);
            }
        }
    }
}
/// The display's drawing, on this loader's overlay.
struct Screen<'a>(&'a Overlay);
impl osd::Canvas for Screen<'_> {
    fn size(&self) -> (f32, f32) { (self.0.width, self.0.height) }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, colour: [f32; 4], round: f32) { self.0.rect(x, y, w, h, colour, round); }
    fn line(&self, a: (f32, f32), b: (f32, f32), colour: [f32; 4], thick: f32) { self.0.line(a.0, a.1, b.0, b.1, colour, thick); }
    fn text(&self, x: f32, y: f32, text: &str, size: f32, colour: [f32; 4]) { self.0.text(x, y, text, size, colour, 0); }
    fn measure(&self, text: &str, size: f32) -> (f32, f32) { self.0.measure(text, size) }
}
impl Fpv {
    fn devices(&self) -> Vec<pads::Device> { self.pads.devices.lock().unwrap_or_else(|e| e.into_inner()).clone() }
    fn controls_file(&self) -> String { format!("{}/controls.txt", self.host.data_dir()) }
    fn load_controls(&self) -> Controls { Controls::load(&std::fs::read_to_string(self.controls_file()).unwrap_or_default()) }
    fn keep_controls(&self, c: &Controls) {
        if let Err(why) = std::fs::write(self.controls_file(), c.save()) { self.log(&format!("the controls were not saved: {why}")); }
    }
    fn osd_file(&self) -> String { format!("{}/osd.txt", self.host.data_dir()) }
    fn keep_osd(&self, osd: &Osd) {
        if let Err(why) = std::fs::write(self.osd_file(), osd.save()) { self.log(&format!("the display's layout was not saved: {why}")); }
    }
}
fn show(f: &Flight, live: bool) -> Show {
    let [pitch, roll, yaw] = angles(axes(f.drone.q));
    let from_nose = |v: V| (v[0] * yaw.cos() + v[1] * yaw.sin(), v[1] * yaw.cos() - v[0] * yaw.sin());
    Show {
        speed: len(f.drone.vel), height: f.drone.pos[2] - f.launch.0[2], climb: f.drone.vel[2],
        throttle: f.throttle, yaw_stick: f.sticks.yaw, roll_stick: f.sticks.roll, pitch_stick: f.sticks.pitch,
        status: if !live { Status::NoRadio } else if f.crashed.is_some() { Status::Crashed } else if f.armed { Status::Armed } else { Status::Disarmed },
        game_drone: f.taken.is_some(), pitch, roll, yaw,
        wind: from_nose(f.wind), home: from_nose(add(f.launch.0, mul(f.drone.pos, -1.0))),
        time: f.time, trip: f.trip, top_speed: f.top_speed, g: f.g,
    }
}
fn preset(rates: [[f64; 3]; 3]) -> Option<usize> {
    PRESETS.iter().position(|p| p.1.iter().flatten().zip(rates.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6))
}
/// A setting some steps further, on a whole step and within its limits.
fn moved(v: f64, steps: f64, lo: f64, hi: f64, step: f64) -> f64 {
    let v = ((v / step).round() + steps) * step;
    ((v * 1000.0).round() / 1000.0).clamp(lo, hi)
}
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        let last = lines.last_mut().expect("never empty");
        if !last.is_empty() && last.len() + word.len() >= width { lines.push(word.to_owned()); continue; }
        if !last.is_empty() { last.push(' '); }
        last.push_str(word);
    }
    lines
}

impl NativeMod for Fpv {
    const HAS_OVERLAY: bool = true;
    const HAS_KEY_LISTENER: bool = true;

    fn init(host: Host) -> Result<Self, String> {
        host.log(LogLevel::Info, "Grand Theft Drone VI 0.8.0: F10 flies, F11 opens the menu");
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_millis());
        Ok(Self { host, state: Mutex::default(), ids: OnceLock::new(), born: Instant::now(), wind_from: f64::from(seed) / 1000.0 * std::f64::consts::TAU,
            sound: Arc::new(sound::Shared { now: Mutex::default(), stop: AtomicBool::new(false) }), player: Mutex::default(), pads: Arc::default(), reader: Mutex::default() })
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
        let _ = self.ids.set(ids);
        host.actions().action("fly", "Start or stop the drone").description("Starts the FPV drone where you stand.")
            .default_key(KeyChord::new(VK_F10, 0)).on_trigger(on_fly, user).ok_or("could not register F10")?;
        host.actions().action("reset", "Back to the launch spot").description("Puts the drone back where it started.")
            .default_key(KeyChord::new(VK_F10, MOD_SHIFT)).on_trigger(on_reset, user).ok_or("could not register Shift+F10")?;
        let shared = self.sound.clone();
        match std::thread::Builder::new().name("fpv-drone-sound".into()).spawn(move || sound::run(host, shared)) {
            Ok(t) => *self.player.lock().unwrap_or_else(|e| e.into_inner()) = Some(t),
            Err(why) => host.log(LogLevel::Info, &format!("no sound: {why}")),
        }
        let shared = self.pads.clone();
        match std::thread::Builder::new().name("fpv-drone-pads".into()).spawn(move || pads::run(&shared)) {
            Ok(t) => *self.reader.lock().unwrap_or_else(|e| e.into_inner()) = Some(t),
            Err(why) => host.log(LogLevel::Info, &format!("no controllers: {why}")),
        }
        host.actions().action("menu", "Rates and wind menu").description("Opens the drone's rates, gravity and wind.")
            .default_key(KeyChord::new(VK_F11, 0)).on_trigger(on_menu, user).ok_or("could not register F11")?;
        Ok(())
    }

    fn on_key(&self, vk: u8, down: bool, _repeats: u16, modifiers: u8) -> bool {
        if !down { return false; }
        let mut s = self.lock();
        let (Some(row), Some(ids)) = (s.menu, self.ids.get()) else { return false };
        let s = &mut *s;
        let busy = s.osd.as_ref().is_some_and(Osd::moving) || s.controls.as_ref().is_some_and(Controls::listening);
        if vk == VK_TAB {
            if !busy { s.page = match s.page { Page::Rates => Page::Osd, Page::Osd => Page::Controls, Page::Controls => Page::Rates }; }
            return true;
        }
        if s.page != Page::Rates {
            let key = match vk {
                VK_UP | VK_W => Key::Up,
                VK_DOWN | VK_S => Key::Down,
                VK_LEFT | VK_A => Key::Left,
                VK_RIGHT | VK_D => Key::Right,
                VK_RETURN => Key::Select,
                VK_SPACE => Key::Toggle,
                VK_BACK => Key::Default,
                VK_ESCAPE => Key::Leave,
                _ => return false,
            };
            if s.page == Page::Osd {
                let Some(osd) = &mut s.osd else { return false };
                if osd.key(key, modifiers & MOD_SHIFT != 0, s.wide) { self.keep_osd(osd); }
            } else {
                let Some(c) = &mut s.controls else { return false };
                if c.key(key, &self.devices()) { self.keep_controls(c); }
            }
            if key == Key::Leave && !busy { s.menu = None; }
            return true;
        }
        let rows = NUMBERS.len() + 1;
        match vk {
            VK_UP => s.menu = Some((row + rows - 1) % rows),
            VK_DOWN => s.menu = Some((row + 1) % rows),
            VK_LEFT => self.change(ids, row, -1.0, modifiers & MOD_SHIFT != 0),
            VK_RIGHT => self.change(ids, row, 1.0, modifiers & MOD_SHIFT != 0),
            VK_BACK if row > 0 => { self.host.config().set_float(ids.numbers[row - 1], NUMBERS[row - 1].3); }
            VK_BACK => self.set_rates(ids, PRESETS[1].1),
            VK_ESCAPE => s.menu = None,
            _ => return false,
        }
        s.row = s.menu.unwrap_or(row);
        true
    }

    fn tick(&self, _frame: u32, _dt: f64, player_ready: bool) { self.step(player_ready); }

    fn overlay(&self, o: &Overlay) {
        let mut s = self.lock();
        let s = &mut *s;
        let c = Screen(o);
        s.wide = o.width / o.height.max(1.0);
        let osd = s.osd.get_or_insert_with(|| Osd::load(&std::fs::read_to_string(self.osd_file()).unwrap_or_default()));
        let controls = s.controls.get_or_insert_with(|| self.load_controls());
        if s.menu.is_none() { controls.settle(); }
        let devices = if s.menu.is_some() { self.devices() } else { Vec::new() };
        if s.menu.is_some() && controls.listen(&devices) { self.keep_controls(controls); }
        // closing the menu in the middle of a move keeps it where it is
        if s.menu.is_none() && osd.moving() {
            osd.settle();
            self.keep_osd(osd);
        }
        let editing = s.menu.is_some() && s.page == Page::Osd;
        if let Some(f) = &s.flight { osd.draw(&c, &show(f, s.now.alive), editing); } else if editing { osd.draw(&c, &Show::example(), true); }
        // the lists would cover what is being moved
        if let (Some(row), Some(ids), false) = (s.menu, self.ids.get(), osd.moving()) {
            if s.page == Page::Controls {
                controls.panel(&c, &devices, self.pads.denied.lock().unwrap_or_else(|e| e.into_inner()).as_deref());
            } else { self.draw_menu(o, ids, row, s.page == Page::Rates); }
            osd.panel(&c, s.page == Page::Osd);
            let k = osd::scale(&c);
            for (i, (page, name)) in [(Page::Rates, "RATES"), (Page::Osd, "OSD"), (Page::Controls, "CONTROLS")].into_iter().enumerate() {
                let (x, on) = ((40.0 + 130.0 * i as f32) * k, s.page == page);
                o.rect(x, 50.0 * k, 122.0 * k, 32.0 * k, if on { [0.12, 0.33, 0.5, 0.95] } else { [0.04, 0.05, 0.07, 0.88] }, 6.0 * k);
                let tw = o.measure(name, 0.85 * k).0;
                o.text(x + (122.0 * k - tw) / 2.0, 57.0 * k, name, 0.85 * k, if on { osd::WHITE } else { osd::GREY }, 0);
            }
        }
    }

    fn shutdown(&self) {
        self.pads.stop.store(true, Ordering::Release);
        let reader = self.reader.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(t) = reader { let _ = t.join(); }
        self.sound.stop.store(true, Ordering::Release);
        let player = self.player.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(t) = player { let _ = t.join(); }
    }
}

fn press(user: usize, set: fn(&mut State)) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the live `Fpv` registered in `register`.
        if let Some(m) = unsafe { (user as *const Fpv).as_ref() } { set(&mut m.lock()); }
    }));
}
unsafe extern "C" fn on_fly(user: usize, _id: ActionId) { press(user, |s| s.toggle = true); }
unsafe extern "C" fn on_menu(user: usize, _id: ActionId) { press(user, |s| s.menu = if s.menu.is_some() { None } else { Some(s.row) }); }
unsafe extern "C" fn on_reset(user: usize, _id: ActionId) { press(user, |s| s.reset = true); }

declare_mod!(Fpv);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_values_stay_in_range_and_on_their_steps() {
        for (key, _, about, d, lo, hi, step) in NUMBERS {
            assert!(lo <= d && d <= hi && wrap(about, 48).len() <= 2, "{key}");
            assert_eq!(moved(hi, 5.0, lo, hi, step), hi, "{key}");
            assert_eq!(moved(lo, -5.0, lo, hi, step), lo, "{key}");
            assert!((moved(moved(d, 1.0, lo, hi, step), -1.0, lo, hi, step) - d).abs() < 1e-9, "{key}");
        }
        for (i, (name, rates)) in PRESETS.iter().enumerate() {
            assert_eq!(preset(*rates), Some(i), "{name}");
            for (v, n) in rates.iter().flatten().zip(NUMBERS) { assert!(n.4 <= *v && *v <= n.5, "{name} {}", n.0); }
        }
        assert_eq!(preset(std::array::from_fn(|a| std::array::from_fn(|k| NUMBERS[a * 3 + k].3))), Some(1));
    }
    #[test]
    fn helpers() {
        assert_eq!(vec3(cells([1.5, -2.25, 1000.0])), [1.5, -2.25, 1000.0]);
        assert_eq!(joaat("default"), 0xE4DF46D5);
    }
}
