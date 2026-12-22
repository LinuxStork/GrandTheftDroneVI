//! FPV drone: a drone of our own, flown with an RC radio or a gamepad and seen
//! through a script camera, with the player frozen meanwhile. While one of the game's own drones is in
//! use (a race), that one is flown instead: it stays the game's, only its speed and tilt come from here.
//!
//! This file and the ones it names are the same for every program that runs the game; `pengvin.rs`
//! (Linux) and `vicehook.rs` (Windows, and Proton: Vodka, LARP) connect them to one.
mod controls;
mod crowd;
mod device;
mod game;
mod keys;
mod look;
mod osd;
mod sim;
mod sound;
#[cfg(any(windows, test))]
mod settings;

#[cfg(target_os = "linux")]
mod pads;
#[cfg(target_os = "linux")]
mod pengvin;
#[cfg(windows)]
mod pads_win;
#[cfg(windows)]
mod vicehook;

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use game::{Game, MOD_SHIFT, VK_A, VK_BACK, VK_D, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_S, VK_SPACE, VK_TAB, VK_UP, VK_W};
use keys::Keys;
use sim::{Drone, FRAMES, Frame, Input, Tune, V, add, axes, angles, dot, len, mul, qmul, rate, turn, wind};
use controls::{Controls, Reading};
use look::Look;
use osd::{Canvas, Key, Osd, Show, Status};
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
// people (crowd.rs): GET_PED_NEARBY_PEDS read as Kerosene does, and what they are told to do
const NEARBY_PEDS: u64 = 0x8173B594DC070A03;
const CLOSEST_PED: u64 = 0x58807E9B3CC54789;
const IS_A_PED: u64 = 0xD225B15A307E896E;
const IS_PLAYER: u64 = 0x73934974EDACB3CB;
const HUMAN: u64 = 0x566D8862467FF9E2;
const MALE: u64 = 0x8B7745B99260A055;
const ON_FOOT: u64 = 0x4C80A64DFE011982;
const MISSION: u64 = 0xB24B442EEC7E6F09;
const FLEEING: u64 = 0xC7E07B7D44331FF4;
const FACE_COORD: u64 = 0xF53C7A8EE2256CF5;
const SCENARIO: u64 = 0xEDD6EAB0ADB4ABC9;
const COWER: u64 = 0x716F71EAC14E0161;
const FLEE_COORD: u64 = 0x40B49B1BA7BD7DB7;
const FLEE_PED: u64 = 0x9202831602BAE8A5;
/// ADD_EXPLOSION: where, type, size, audible, invisible, camera shake. Type 2 and its sizes as Kerosene uses them.
const EXPLOSION: u64 = 0x6256DACF8290A709;
const IN_SCENARIO: u64 = 0x7F07AEBCA854B5CF;
const SPRINTING: u64 = 0xD3F03E97A81BA832;
const DESIRED_MOVE: u64 = 0x8E96ED3AE167D537;
const MOVE_RATE: u64 = 0x5AF5C62EF7A407F0;
const FORCE_MOTION: u64 = 0xB0A8F2350D769A2F;
const GET_DESIRED_MOVE: u64 = 0x357AEC127AE82B59;

/// The settings that are numbers: key, name, about, default, lowest, highest, step.
/// The first nine are the rates: roll, pitch, yaw, each centre, max, expo.
type Number = (&'static str, &'static str, &'static str, f64, f64, f64, f64);
const CENTRE: &str = "Degrees per second around the stick's centre: how direct it feels.";
const MAX: &str = "Degrees per second at full stick.";
const EXPO: &str = "Higher is softer in the middle of the stick.";
pub(crate) const NUMBERS: [Number; 22] = [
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
    ("power_x", "Power", "Thrust, times the drone's own. 1 is as built.", 1.0, 0.5, 2.0, 0.05),
    ("drag_x", "Air drag", "Times the drone's own. Higher slows it sooner, and wind pushes it more.", 1.0, 0.5, 2.0, 0.05),
    ("wind", "Weather wind", "How much of the game's wind reaches the drone. 0 is off.", 1.0, 0.0, 3.0, 0.1),
    ("extra_wind", "Extra wind", "Metres per second on top, whatever the weather.", 0.0, 0.0, 20.0, 1.0),
    ("tilt", "Camera tilt", "Degrees up.", 25.0, 0.0, 60.0, 1.0),
    ("fov", "Field of view", "Degrees.", 85.0, 50.0, 120.0, 1.0),
    ("volume", "Sound volume", "Of everything the drone does. 0 is off.", 0.5, 0.0, 1.0, 0.05),
    ("air_sound", "Wind sound", "The air rushing past, from speed and wind. 1 is on, 0 is off.", 0.0, 0.0, 1.0, 1.0),
    ("look", "Drone camera look", "The grainy picture of GTA's own drones. 1 is on, 0 is off.", 0.0, 0.0, 1.0, 1.0),
    ("people", "People react", "How much people notice the drone: look, film, cheer, cower, run. 0 is off, 2 is a lot.", 1.0, 0.0, 2.0, 0.25),
    ("people_labels", "People labels", "Over people: temper, noticed %, fear %. 1 is on, 0 is off.", 0.0, 0.0, 1.0, 1.0),
    ("drone", "Drone", "Which drone you fly.", 1.0, 0.0, 2.0, 1.0),
];
const GRAVITY: usize = 9;
const POWER: usize = 10;
const DRAG: usize = 11;
const WIND: usize = 12;
const EXTRA_WIND: usize = 13;
const TILT: usize = 14;
const FOV: usize = 15;
const VOLUME: usize = 16;
const AIR_SOUND: usize = 17;
const LOOK: usize = 18;
const PEOPLE: usize = 19;
const PEOPLE_LABELS: usize = 20;
const DRONE: usize = 21;
/// The settings that are on or off.
const SWITCHES: [usize; 3] = [AIR_SOUND, LOOK, PEOPLE_LABELS];
/// What each page of the menu holds, from the top; `None` is the rates preset.
const DRONE_ROWS: [Option<usize>; 4] = [Some(DRONE), Some(POWER), Some(DRAG), Some(GRAVITY)];
const RATE_ROWS: [Option<usize>; 10] = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6), Some(7), Some(8)];
const SETTING_ROWS: [Option<usize>; 9] =
    [Some(TILT), Some(FOV), Some(LOOK), Some(VOLUME), Some(AIR_SOUND), Some(WIND), Some(EXTRA_WIND), Some(PEOPLE), Some(PEOPLE_LABELS)];
/// Rates for all three: centre, max, expo.
const PRESETS: [(&str, [[f64; 3]; 3]); 4] = [
    ("Smooth", [[50.0, 400.0, 0.2], [50.0, 400.0, 0.2], [50.0, 300.0, 0.2]]),
    ("Betaflight", [[70.0, 670.0, 0.0]; 3]),
    ("Race", [[150.0, 600.0, 0.1], [150.0, 600.0, 0.1], [130.0, 500.0, 0.1]]),
    ("Freestyle", [[120.0, 850.0, 0.4], [120.0, 850.0, 0.4], [100.0, 650.0, 0.3]]),
];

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

/// The labels over people, placed through the drone's camera.
fn tags(c: &dyn Canvas, tags: &[(V, String, osd::Colour)], (eye, q, fov): (V, sim::Q, f64), wide: f32) {
    let (w, h) = c.size();
    let [right, front, up] = axes(q);
    let tan = (fov.to_radians() / 2.0).tan();
    let k = osd::scale(c);
    for (at, text, colour) in tags {
        let d = add(*at, mul(eye, -1.0));
        let ahead = dot(d, front);
        if !(0.5..35.0).contains(&ahead) { continue; }
        let x = 0.5 + dot(d, right) / (ahead * tan * f64::from(wide.max(0.1))) * 0.5;
        let y = 0.5 - dot(d, up) / (ahead * tan) * 0.5;
        if !(-0.1..1.1).contains(&x) || !(-0.1..1.1).contains(&y) { continue; }
        let size = (0.75 * k * (12.0 / ahead.max(4.0)).sqrt() as f32).max(0.5 * k);
        let (tw, th) = c.measure(text, size);
        let (x, y) = (x as f32 * w - tw / 2.0, y as f32 * h - th);
        c.rect(x - 5.0 * k, y - 2.0 * k, tw + 10.0 * k, th + 4.0 * k, [0.0, 0.0, 0.0, 0.55], 4.0 * k);
        c.text(x, y, text, size, *colour);
    }
}

struct Flight {
    /// Seconds armed without touching anything; the bomber's bomb is live after one, until a new drone.
    aloft: f64,
    bomb_live: bool,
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
enum Page { #[default] Drones, Rates, Osd, Settings, Controls, Keys }
impl Page {
    /// The rows of a page that is a list of settings.
    fn rows(self) -> Option<&'static [Option<usize>]> {
        match self {
            Page::Drones => Some(&DRONE_ROWS),
            Page::Rates => Some(&RATE_ROWS),
            Page::Settings => Some(&SETTING_ROWS),
            _ => None,
        }
    }
}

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
    /// The mod's own keys, where the program does not keep them.
    keys: Option<Keys>,
    /// People near the drone and what they think of it.
    crowd: crowd::Crowd,
    /// Labels over people: where (a little over their head), text, colour; and the camera they are
    /// seen through: where, which way, field of view in degrees.
    tags: Vec<(V, String, osd::Colour)>,
    cam: Option<(V, sim::Q, f64)>,
}

pub(crate) struct Fpv<G: Game> {
    pub game: G,
    state: Mutex<State>,
    born: Instant,
    wind_from: f64,
    /// What the sound thread plays, and the radios and gamepads the reader thread sees.
    pub sound: Arc<sound::Shared>,
    pub pads: Arc<device::Shared>,
}

impl<G: Game> Fpv<G> {
    pub fn new(game: G) -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_millis());
        Self { game, state: Mutex::default(), born: Instant::now(), wind_from: f64::from(seed) / 1000.0 * std::f64::consts::TAU,
            sound: Arc::default(), pads: Arc::default() }
    }
    fn lock(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(|e| e.into_inner()) }
    fn call<const N: usize>(&self, hash: u64, args: &[u64]) -> Option<[u64; N]> {
        let mut out = [0; N];
        self.game.native(hash, args, &mut out).then_some(out)
    }
    fn run(&self, hash: u64, args: &[u64]) -> bool { self.game.native(hash, args, &mut []) }
    fn yes(&self, hash: u64, args: &[u64]) -> bool { self.call::<1>(hash, args).is_some_and(|r| r[0] & 0xFF != 0) }
    fn say(&self, text: &str) {
        self.game.log(text);
        self.game.toast(text);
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

    fn log(&self, text: &str) { self.game.log(text); }
    /// The drone flown now.
    fn frame(&self) -> &'static Frame { &FRAMES[(self.game.number(DRONE).round() as usize).min(FRAMES.len() - 1)] }
    /// The bomber's crash: one blast of the game's type 7 at its biggest where it hit, and three rings of
    /// more around it (each wider), so it is bigger than any one the game makes.
    fn bomb(&self, at: V) {
        let (kind, size): (u64, f64) = (7, 4.0);
        let blast = |p: V, shake: f64| {
            let c = cells(p);
            self.run(EXPLOSION, &[c[0], c[1], kind, fbits(10.0), 1, 0, fbits(shake)]);
        };
        blast(at, 3.0);
        let rings = (size.round() as usize).saturating_sub(1);
        for r in 1..=rings {
            let (count, wide) = (4 + r * 2, 2.5 * r as f64);
            for k in 0..count {
                let a = std::f64::consts::TAU * (k as f64 + 0.5 * r as f64) / count as f64;
                blast(add(at, [a.cos() * wide, a.sin() * wide, 0.6 * r as f64]), 0.0);
            }
        }
        self.log(&format!("bomber: exploded at {at:.1?}"));
    }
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
            cam_ok: false, last: now, armed: false, crashed: None, throttle: 0.0, sticks: Input::default(), time: 0.0, trip: 0.0, top_speed: 0.0, g: 1.0, vel: [0.0; 3], knocks: (0, 0.0), aloft: 0.0, bomb_live: false, wind: [0.0; 3], open: 0.0, weather: (0.0, 0.0),
            taken: Some(Taken { e, lifted: false, obeys: None, asked: 0.0, got: 0.0, pos, extra: [0.0; 3], plain_view, log_at: now, logs: 0, muted: None }),
        };
        if !self.make_cam(&mut f) { self.say("FPV: the game gave no camera."); return true; }
        s.landing = None;
        s.flight = Some(f);
        self.say(&format!("FPV: flying the game's drone. Throttle down to arm, then up. {} stops.", self.game.fly_key()));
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
            self.log(&format!("camera {name}: {cam}"));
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
        // the player's position is at the hips: set it down on the ground below, sitting on its own size
        if let Some((ground, _)) = self.ray(from, add(from, [0.0, 0.0, -3.0]), me) {
            from = add(ground, [0.0, 0.0, self.frame().radius + 0.02]);
        }
        let now = Instant::now();
        let mut f = Flight {
            drone: Drone::at(from, yaw), launch: (from, yaw), player: me, cam: -1, cam_try: 0, cam_made: now,
            cam_ok: false, last: now, armed: false, crashed: None, throttle: 0.0, sticks: Input::default(), time: 0.0, trip: 0.0, top_speed: 0.0, g: 1.0, vel: [0.0; 3], knocks: (0, 0.0), aloft: 0.0, bomb_live: false, wind: [0.0; 3], open: 0.0, weather: (0.0, 0.0), taken: None,
        };
        if !self.make_cam(&mut f) { return self.say("FPV: the game gave no camera."); }
        self.run(FREEZE, &[me[0], me[1], 1]);
        self.run(INVINCIBLE, &[me[0], me[1], 1]);
        s.landing = None;
        s.flight = Some(f);
        self.say(&format!("FPV: throttle down to arm. {} stops.", self.game.fly_key()));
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
        let Reading { input: i, arm: wanted, .. } = s.now;
        let Some(f) = &mut s.flight else { return };
        let own = f.taken.is_none();
        self.game.block(own);
        if own { self.run(FREEZE, &[f.player[0], f.player[1], 1]); }
        let dt = f.last.elapsed().as_secs_f64().min(0.05);
        f.last = Instant::now();
        f.throttle = i.throttle;
        f.sticks = i;

        if std::mem::take(&mut s.reset) && own {
            f.drone = Drone::at(f.launch.0, f.launch.1);
            (f.armed, f.crashed, f.bomb_live) = (false, None, false);
            (f.time, f.trip, f.top_speed) = (0.0, 0.0, 0.0);
        }
        if f.crashed.is_some_and(|t| t.elapsed().as_secs_f32() > 1.5) && i.throttle < 0.05 {
            // a bomber is gone: a new one where it took off
            if self.frame().bomb {
                f.drone = Drone::at(f.launch.0, f.launch.1);
                f.bomb_live = false;
            } else {
                let up = self.ray(f.drone.pos, add(f.drone.pos, [0.0, 0.0, 0.8]), f.player).is_none();
                f.drone = Drone::at(add(f.drone.pos, [0.0, 0.0, if up { 0.5 } else { 0.0 }]), f.drone.yaw());
            }
            f.crashed = None;
        }
        if !alive || !wanted || f.crashed.is_some() {
            f.armed = false;
        } else if i.throttle < 0.05 {
            f.armed = true;
        }

        let n = |i: usize| self.game.number(i);
        let frame = self.frame();
        let shake = self.blow(f, n(WIND), n(EXTRA_WIND), dt);
        let tune = Tune {
            rates: std::array::from_fn(|a| std::array::from_fn(|k| n(a * 3 + k))),
            power: frame.power * n(POWER), drag: frame.drag * n(DRAG), gravity: n(GRAVITY), wind: f.wind, shake,
            spin_lag: frame.spin_lag, motor_lag: frame.motor_lag, rate_scale: frame.rate_scale,
        };
        if !own && !self.fly_taken(f, i, tune, dt, self.game.mute()) { return self.stop(s, "FPV: the game took its drone away."); }
        let before = f.drone.pos;
        if own { f.drone.step(i, f.armed, tune, dt); }
        let moved = add(f.drone.pos, mul(before, -1.0));
        let far = len(moved);
        let mut touched = false;
        if far > 1e-6 {
            let end = add(before, mul(moved, (far + frame.radius) / far));
            if let Some((at, normal)) = self.ray(before, end, f.player) {
                let normal = if dot(normal, moved) > 0.0 { mul(normal, -1.0) } else { normal };
                let speed = f.drone.hit(at, normal, frame.radius);
                touched = true;
                if speed > 1.5 { f.knocks = (f.knocks.0 + 1, speed); }
                if speed > frame.crash && f.crashed.is_none() {
                    f.crashed = Some(Instant::now());
                    f.armed = false;
                    if frame.bomb && f.bomb_live {
                        self.bomb(at);
                        f.bomb_live = false;
                    } else if frame.bomb {
                        self.log("bomber: crashed before its bomb was live (not a second in the air yet)");
                    }
                    // a crash tumbles it
                    f.drone.spin = [speed * 0.4, -speed * 0.3, speed * 0.2];
                }
            }
        }
        // the bomb goes live after a second in the air, so taking off (or landing on the spot) is safe
        f.aloft = if f.armed && !touched { f.aloft + dt } else { 0.0 };
        if f.aloft > 1.0 && !f.bomb_live && frame.bomb {
            f.bomb_live = true;
            self.log("bomber: bomb live");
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
            pitch: frame.pitch as f32,
        }, Some(Instant::now()));

        let view = qmul(f.drone.q, turn([n(TILT).to_radians(), 0.0, 0.0]));
        // in front of the game's drone, so its own body is not in the way
        let [_, front, top] = axes(f.drone.q);
        let eye = if own { f.drone.pos } else { add(f.drone.pos, add(mul(front, 0.2), mul(top, 0.05))) };
        s.cam = Some((eye, view, n(FOV)));
        let (at, rot, cam) = (cells(eye), cells(angles(axes(view))), u64::from(f.cam as u32));
        self.run(CAM_SET_COORD, &[cam, at[0], at[1], 0]);
        self.run(CAM_SET_ROT, &[cam, rot[0], rot[1], 2, 0]);
        self.run(CAM_SET_FOV, &[cam, fbits(n(FOV))]);
        let v = cells(f.drone.vel);
        if own { self.run(FOCUS, &[at[0], at[1], v[0], v[1]]); }

        if !f.cam_ok && f.cam_made.elapsed().as_secs_f32() > 0.4 {
            let seen = self.call::<2>(CAM_COORD, &[]).map(vec3);
            f.cam_ok = seen.is_some_and(|p| len(add(p, mul(f.drone.pos, -1.0))) < 5.0);
            self.log(&format!("camera check: ok={} seen={seen:?} drone={:?}", f.cam_ok, f.drone.pos));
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
        let game_look = s.flight.is_some() && self.game.number(LOOK) > 0.5;
        if game_look { s.look.show(&self.game); } else { s.look.hide(&self.game); }
        if std::mem::take(&mut s.toggle) {
            if s.flight.is_some() { self.stop(s, "FPV: stopped."); } else if ready {
                if let Some(c) = &mut s.controls { c.disarm(); }
                self.start(s, alive);
            }
        }
        if let Some(f) = &s.flight {
            if !ready || self.yes(DEAD, &f.player) || self.yes(FADED_OUT, &[]) { self.stop(s, "FPV: stopped by the game."); }
        }
        if s.flight.is_some() {
            self.fly(s, alive);
            self.people(s);
        } else {
            s.reset = false;
            self.land(s);
            if !s.crowd.people.is_empty() { s.crowd = crowd::Crowd::default(); }
            s.tags.clear();
            s.cam = None;
        }
    }

    /// The people the game keeps near `of` (its AI's own list): the managed array GET_PED_NEARBY_PEDS
    /// points its first cell at, {type, ?, count, ?, element type, then 16-byte handles} (Kerosene,
    /// seen in game 2026-12-02). Every handle is checked again before use.
    fn nearby(&self, of: Ent, out: &mut Vec<Ent>) {
        #[repr(C, align(16))]
        struct Buf([u64; 8]);
        let mut b = Buf([0; 8]);
        if !self.game.native(NEARBY_PEDS, &[of[0], of[1], b.0.as_mut_ptr() as u64, 0xFFFF_FFFF], &mut []) { return; }
        // SAFETY: a plain read of our own buffer, which the native wrote through the pointer above.
        let list = unsafe { std::ptr::read_volatile(&b.0[0]) } as usize;
        if list < 0x10000 { return; }
        let mut head = [0u8; 0x28];
        if !self.game.peek(list, &mut head) { return; }
        let count = u64::from_le_bytes(head[16..24].try_into().unwrap_or_default()) as usize;
        if count == 0 || count > 512 { return; }
        let mut cells = vec![0u8; count * 16];
        if !self.game.peek(list + 0x28, &mut cells) { return; }
        for c in cells.chunks_exact(16) {
            let e = [u64::from_le_bytes(c[..8].try_into().unwrap_or_default()), u64::from_le_bytes(c[8..].try_into().unwrap_or_default())];
            if e != [0; 2] && !out.contains(&e) { out.push(e); }
        }
    }
    /// The person nearest `at`, for a drone far from the player's own surroundings.
    fn closest(&self, at: V, radius: f64) -> Option<Ent> {
        #[repr(C, align(16))]
        struct Out([u64; 2]);
        let mut o = Out([0; 2]);
        let c = cells(at);
        let found = self.call::<1>(CLOSEST_PED, &[c[0], c[1], fbits(radius), 1, 1, &mut o as *mut Out as u64, 0, 0, 0, 0])?[0] & 0xFF != 0;
        // SAFETY: as in `nearby`.
        let e = unsafe { std::ptr::read_volatile(&o.0) };
        (found && e != [0; 2]).then_some(e)
    }

    /// The ones told to sprint: the game's flee is a brisk walk for most, so for a while they are told,
    /// every tick, to go at sprint speed (move blend 3) and a little faster than that. If after a
    /// second the game still does not have them sprinting, their sprint is forced as well (stage 1).
    fn sprint(&self, c: &mut crowd::Crowd, now: f64) {
        const SPRINT: f64 = 3.0;
        let motion = u64::from(joaat("MotionState_Sprint"));
        let mut done = Vec::new();
        for (e, since, stage) in &mut c.sprint {
            let t = now - *since;
            if t > 9.0 || !self.yes(EXISTS, e) || self.yes(DEAD, e) {
                if self.yes(EXISTS, e) { self.run(MOVE_RATE, &[e[0], e[1], fbits(1.0)]); }
                done.push(*e);
                continue;
            }
            if t < 0.2 { continue; } // let the flee task start first
            self.run(DESIRED_MOVE, &[e[0], e[1], fbits(SPRINT)]);
            self.run(MOVE_RATE, &[e[0], e[1], fbits(1.15)]);
            let fast = self.yes(SPRINTING, e);
            match *stage {
                0 if t > 1.2 => {
                    if fast {
                        c.obeyed[3].0 += 1;
                        self.log(&format!("people: {e:x?} sprinting (move blend is enough)"));
                        *stage = 3;
                    } else {
                        self.log(&format!("people: {e:x?} not sprinting with move blend {:.2}, forcing the sprint",
                            self.call::<1>(GET_DESIRED_MOVE, e).map_or(f64::NAN, |r| f64::from(f32::from_bits(r[0] as u32)))));
                        self.run(FORCE_MOTION, &[e[0], e[1], motion, 0, 0, 0]);
                        *stage = 1;
                    }
                }
                1 if t > 2.5 => {
                    if fast { c.obeyed[3].0 += 1 } else { c.obeyed[3].1 += 1 }
                    self.log(&format!("people: {e:x?} {}", if fast { "sprinting after forcing it" } else { "still NOT sprinting after forcing it" }));
                    *stage = 2;
                }
                1 | 2 if !fast && t < 6.0 => { self.run(FORCE_MOTION, &[e[0], e[1], motion, 0, 0, 0]); }
                _ => {}
            }
        }
        c.sprint.retain(|r| !done.contains(&r.0));
    }

    /// People notice the drone, and do something about it (`crowd.rs` decides what).
    fn people(&self, s: &mut State) {
        let keen = self.game.number(PEOPLE);
        let labels = self.game.number(PEOPLE_LABELS) > 0.5;
        let Some(f) = &s.flight else { return };
        let c = &mut s.crowd;
        if keen <= 0.0 {
            if !c.people.is_empty() { *c = crowd::Crowd::default(); }
            s.tags.clear();
            return;
        }
        // the labels follow people every tick; the rest is every 0.4 s
        s.tags.clear();
        if labels {
            for (e, p) in &c.people {
                if let Some(pos) = self.get(COORDS, *e) { s.tags.push((add(pos, [0.0, 0.0, 1.15]), p.label(), p.colour())); }
            }
        }
        let now = self.born.elapsed().as_secs_f64();
        self.sprint(c, now);
        if now - c.scanned < 0.4 { return; }
        let dt = (now - c.scanned).min(1.0);
        c.scanned = now;
        let (drone, speed, player) = (f.drone.pos, len(f.drone.vel), f.player);
        let ours = f.taken.as_ref().map(|t| t.e);
        let dist = |a: V, b: V| len(add(a, mul(b, -1.0)));

        // who is around: the player's list, the lists of those nearest the drone, and the one nearest it
        let mut found = Vec::new();
        self.nearby(player, &mut found);
        let mut known: Vec<(f64, Ent)> = c.people.keys().filter_map(|e| self.get(COORDS, *e).map(|p| (dist(p, drone), *e))).collect();
        known.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, e) in known.iter().take(3) { self.nearby(*e, &mut found); }
        if self.get(COORDS, player).is_some_and(|p| dist(p, drone) > 30.0) && let Some(e) = self.closest(drone, crowd::RANGE) {
            found.push(e);
            self.nearby(e, &mut found);
        }
        for e in found {
            if e == player || Some(e) == ours || c.people.contains_key(&e) || c.not.contains_key(&e) { continue; }
            let ours_to_use = self.yes(EXISTS, &e) && self.yes(IS_A_PED, &e) && !self.yes(IS_PLAYER, &e) && self.yes(HUMAN, &e)
                && !self.yes(MISSION, &e);
            if !ours_to_use { c.not.insert(e, now); continue; }
            if self.get(COORDS, e).is_some_and(|p| dist(p, drone) < crowd::RANGE + 5.0) {
                c.people.insert(e, crowd::Person::new(e, self.yes(MALE, &e)));
            }
        }
        c.not.retain(|_, t| now - *t < 60.0);

        // whether telling them to flee from a place works here; if not, they flee from the player
        let due: Vec<Ent> = c.check_flee.iter().filter(|(_, t)| now - t > 1.5).map(|(e, _)| *e).collect();
        c.check_flee.retain(|(_, t)| now - t <= 1.5);
        for e in due {
            if !self.yes(EXISTS, &e) || c.flee_from_place.is_some() { continue; }
            let works = self.yes(FLEEING, &e);
            c.flee_from_place = Some(works);
            self.log(&format!("people: fleeing from a place {}", if works { "works" } else { "does not work here, they flee from the player instead" }));
            if !works { self.run(FLEE_PED, &[e[0], e[1], player[0], player[1], 0, 0]); }
        }

        // did the game go along with what they were told?
        let due: Vec<(Ent, crowd::Act)> = c.check.iter().filter(|(_, _, t)| now - t > 1.5).map(|(e, a, _)| (*e, *a)).collect();
        c.check.retain(|(_, _, t)| now - t <= 1.5);
        for (e, a) in due {
            if !self.yes(EXISTS, &e) { continue; }
            let (kind, did) = match a {
                crowd::Act::Flee(_) => (0, self.yes(FLEEING, &e)),
                crowd::Act::Scenario(..) => (1, self.yes(IN_SCENARIO, &[e[0], e[1], 0])),
                crowd::Act::Cower(_) => (2, !self.yes(ON_FOOT, &e) || self.yes(FLEEING, &e) || self.yes(IN_SCENARIO, &[e[0], e[1], 0])),
                crowd::Act::Face => continue,
            };
            let o = &mut c.obeyed[kind];
            if did { o.0 += 1 } else { o.1 += 1 }
            self.log(&format!("people: {e:x?} {a:?} -> game says {}", if did { "doing it" } else { "NOT doing it" }));
        }

        let mut busy = c.busy();
        let mut acts = Vec::new();
        let ids: Vec<Ent> = c.people.keys().copied().collect();
        for e in ids {
            let pos = if self.yes(EXISTS, &e) && !self.yes(DEAD, &e) { self.get(COORDS, e) } else { None };
            let Some(pos) = pos else { c.people.remove(&e); continue };
            let head = add(pos, [0.0, 0.0, 0.6]);
            let away = dist(head, drone);
            if away > crowd::RANGE + 15.0 { c.people.remove(&e); continue; }
            let on_foot = self.yes(ON_FOOT, &e);
            // seen: nothing between their eyes and the drone (the game's drone itself does not count)
            let seen = on_foot && away < crowd::RANGE
                && self.ray_to(head, drone, e).is_none_or(|(at, _, _)| dist(at, drone) < 1.0 || dist(head, at) >= away - 0.5);
            let doing = if !labels { "" } else if self.yes(SPRINTING, &e) { "game: sprinting" } else if self.yes(FLEEING, &e) { "game: fleeing" }
                else if self.yes(IN_SCENARIO, &[e[0], e[1], 0]) { "game: scenario" } else if !on_foot { "game: not on foot" } else { "" };
            let Some(p) = c.people.get_mut(&e) else { continue };
            p.doing = doing;
            let was = p.busy();
            let act = if on_foot { p.update(now, dt, away, seen, speed, keen, busy < crowd::MOST_BUSY) } else { None };
            match (was, p.busy()) { (false, true) => busy += 1, (true, false) => busy = busy.saturating_sub(1), _ => {} }
            if let Some(a) = act {
                if a != crowd::Act::Face { p.told = Some(a); }
                acts.push((e, a, p.temper, away));
            }
        }
        for (e, a, temper, away) in acts {
            let d = cells(drone);
            match a {
                crowd::Act::Face => self.run(FACE_COORD, &[e[0], e[1], d[0], d[1], 2000]),
                crowd::Act::Scenario(h, secs) => self.run(SCENARIO, &[e[0], e[1], u64::from(h), u64::from(secs * 1000), 1, 0, fbits(-1.0), 0]),
                crowd::Act::Cower(secs) => self.run(COWER, &[e[0], e[1], u64::from(secs * 1000), player[0], player[1], 0]),
                crowd::Act::Flee(sprint) if c.flee_from_place == Some(false) => {
                    if sprint { c.sprint.retain(|r| r.0 != e); c.sprint.push((e, now, 0)); }
                    self.run(FLEE_PED, &[e[0], e[1], player[0], player[1], 0, 0])
                }
                crowd::Act::Flee(sprint) => {
                    if sprint { c.sprint.retain(|r| r.0 != e); c.sprint.push((e, now, 0)); }
                    let sent = self.run(FLEE_COORD, &[e[0], e[1], d[0], d[1], 0, 0]);
                    if c.flee_from_place.is_none() { c.check_flee.push((e, now)); }
                    sent
                }
            };
            if a != crowd::Act::Face { c.check.push((e, a, now)); }
            let what = match a {
                crowd::Act::Scenario(h, _) => crowd::scenario_name(h).to_owned(),
                crowd::Act::Flee(true) => "flee SPRINTING".to_owned(),
                crowd::Act::Flee(false) => "flee walking".to_owned(),
                _ => format!("{a:?}"),
            };
            self.log(&format!("people: {temper:?} {e:x?} {what} at {away:.1} m"));
        }
        if now - c.said > 15.0 {
            c.said = now;
            let [f, sc, cw, sp] = c.obeyed;
            self.log(&format!("people: {} near the drone, {busy} busy with it; the game went along with flee {}/{}, sprint {}/{}, scenarios {}/{}, cower {}/{}",
                c.people.len(), f.0, f.0 + f.1, sp.0, sp.0 + sp.1, sc.0, sc.0 + sc.1, cw.0, cw.0 + cw.1));
        }
    }
}

impl<G: Game> Fpv<G> {
    fn set_rates(&self, to: [[f64; 3]; 3]) {
        for (i, v) in to.iter().flatten().enumerate() { self.game.set_number(i, *v); }
    }
    fn rates(&self) -> [[f64; 3]; 3] {
        std::array::from_fn(|a| std::array::from_fn(|k| self.game.number(a * 3 + k)))
    }
    fn change(&self, row: Option<usize>, way: f64, fast: bool) {
        let Some(i) = row else {
            let n = PRESETS.len();
            let next = match (preset(self.rates()), way > 0.0) {
                (Some(i), true) => (i + 1) % n,
                (Some(i), false) => (i + n - 1) % n,
                (None, _) => 1,
            };
            return self.set_rates(PRESETS[next].1);
        };
        let (_, _, _, _, lo, hi, step) = NUMBERS[i];
        // the drone goes round, the rest stop at their ends
        if i == DRONE {
            let n = FRAMES.len() as f64;
            return self.game.set_number(i, (self.game.number(i).round() + way.signum() + n) % n);
        }
        self.game.set_number(i, moved(self.game.number(i), way * if fast { 5.0 } else { 1.0 }, lo, hi, step));
    }
    fn value(&self, row: Option<usize>) -> (&'static str, String) {
        let Some(i) = row else { return ("Rates preset", preset(self.rates()).map_or("Custom", |i| PRESETS[i].0).to_owned()) };
        let (n, v) = (NUMBERS[i], self.game.number(i));
        let text = if SWITCHES.contains(&i) { if v > 0.5 { "On" } else { "Off" }.to_owned() }
            else if i == DRONE { self.frame().name.to_owned() }
            else if i == POWER || i == DRAG { format!("x{v:.2}") }
            else if n.6 < 1.0 { format!("{v:.2}") } else { format!("{v:.0}") };
        (n.1, text)
    }

    fn draw_menu(&self, o: &dyn Canvas, page: Page, row: usize) {
        let Some(list) = page.rows() else { return };
        let k = osd::scale(o);
        let (white, grey, blue) = ([0.95, 0.96, 0.98, 1.0], [0.65, 0.69, 0.75, 1.0], [0.35, 0.72, 1.0, 1.0]);
        let colours = [[1.0, 0.45, 0.4, 1.0], [0.45, 0.9, 0.55, 1.0], [0.4, 0.65, 1.0, 1.0]];
        let (x, y, line) = (40.0 * k, 90.0 * k, 29.0 * k);
        let (wide, rows) = (400.0 * k, list.len());
        let row = row.min(rows - 1);
        let tall = 56.0 * k + line * rows as f32 + 84.0 * k;
        o.rect(x, y, wide, tall, [0.04, 0.05, 0.07, 0.88], 10.0 * k);
        o.text(x + 18.0 * k, y + 14.0 * k, "GRAND THEFT DRONE VI", 1.2 * k, white);
        for (r, entry) in list.iter().enumerate() {
            let top = y + 52.0 * k + line * r as f32;
            if r == row { o.rect(x + 8.0 * k, top - 3.0 * k, wide - 16.0 * k, line - 2.0 * k, [0.35, 0.72, 1.0, 0.22], 5.0 * k); }
            let (name, value) = self.value(*entry);
            let value = if r == row { format!("<  {value}  >") } else { value };
            let colour = match entry { _ if r == row => white, Some(i) if *i < 9 => colours[i / 3], _ => grey };
            o.text(x + 18.0 * k, top, name, 0.95 * k, colour);
            let tw = o.measure(&value, 0.95 * k).0;
            o.text(x + wide - 18.0 * k - tw, top, &value, 0.95 * k, if r == row { blue } else { white });
        }
        let foot = y + 60.0 * k + line * rows as f32;
        let about = match list[row] { None => "Sets all nine rates at once.", Some(i) => NUMBERS[i].2 };
        for (i, part) in wrap(about, 48).iter().enumerate() { o.text(x + 18.0 * k, foot + 20.0 * k * i as f32, part, 0.75 * k, white); }
        o.text(x + 18.0 * k, foot + 46.0 * k, "Arrows change, Shift = faster, Backspace = default, Tab = next page", 0.7 * k, grey);

        let (px, py) = (x + wide + 14.0 * k, y);
        if page == Page::Drones {
            // the drone's card: what it is, and what it is like to fly
            let f = self.frame();
            let (cw, ch) = (330.0 * k, 250.0 * k);
            o.rect(px, py, cw, ch, [0.04, 0.05, 0.07, 0.88], 10.0 * k);
            o.text(px + 16.0 * k, py + 14.0 * k, &f.name.to_uppercase(), 1.1 * k, if f.bomb { [1.0, 0.45, 0.3, 1.0] } else { white });
            for (i, part) in wrap(f.about, 44).iter().enumerate() { o.text(px + 16.0 * k, py + 46.0 * k + 19.0 * k * i as f32, part, 0.75 * k, grey); }
            let weight = if f.grams >= 1000 { format!("{:.1} kg", f64::from(f.grams) / 1000.0) } else { format!("{} g", f.grams) };
            let facts = [
                ("Weight", weight), ("Props", f.props.to_owned()), ("Battery", format!("{}S", f.cells)),
                ("Thrust to weight", format!("{:.1} : 1", f.power * self.game.number(POWER))),
                ("Agility", format!("{:.0} %", f.rate_scale * 100.0)),
            ];
            for (i, (name, v)) in facts.iter().enumerate() {
                let top = py + 110.0 * k + 25.0 * k * i as f32;
                o.text(px + 16.0 * k, top, name, 0.85 * k, grey);
                let tw = o.measure(v, 0.85 * k).0;
                o.text(px + cw - 16.0 * k - tw, top, v, 0.85 * k, white);
            }
            return;
        }
        if page != Page::Rates { return; }
        let rates = self.rates();
        // the rate curves: stick from centre to full, against degrees per second
        let size = 260.0 * k;
        o.rect(px, py, size, size + 34.0 * k, [0.04, 0.05, 0.07, 0.88], 10.0 * k);
        let most = rates.iter().map(|r| r[1].max(r[0])).fold(100.0, f64::max);
        o.text(px + 14.0 * k, py + 10.0 * k, &format!("{most:.0} deg/s at full stick"), 0.75 * k, grey);
        let (gx, gy, g) = (px + 14.0 * k, py + 34.0 * k, size - 28.0 * k);
        o.line((gx, gy + g), (gx + g, gy + g), grey, k);
        o.line((gx, gy), (gx, gy + g), grey, k);
        for (r, colour) in rates.iter().zip(colours) {
            let point = |i: i32| {
                let s = f64::from(i) / 24.0;
                (gx + g * s as f32, gy + g * (1.0 - rate(s, r[0], r[1], r[2]).to_degrees() / most) as f32)
            };
            for i in 0..24 {
                let (a, b) = (point(i), point(i + 1));
                o.line((a.0, a.1), (b.0, b.1), colour, 2.5 * k);
            }
        }
    }
}
impl<G: Game> Fpv<G> {
    fn devices(&self) -> Vec<device::Device> { self.pads.devices.lock().unwrap_or_else(|e| e.into_inner()).clone() }
    fn load_controls(&self) -> Controls { Controls::load(&self.game.load("controls")) }
    fn keep_controls(&self, c: &Controls) {
        if !self.game.keep("controls", &c.save()) { self.log("the controls were not saved"); }
    }
    fn keep_osd(&self, osd: &Osd) {
        if !self.game.keep("osd", &osd.save()) { self.log("the display's layout was not saved"); }
    }
    fn keep_keys(&self, keys: &Keys) {
        if !self.game.keep("keys", &keys.save()) { self.log("the keys were not saved"); }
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

impl<G: Game> Fpv<G> {
    /// What one of the program's keys for the mod does, where it keeps them (PengVIn).
    #[cfg_attr(windows, allow(dead_code))]
    pub fn fly_pressed(&self) { self.lock().toggle = true; }
    #[cfg_attr(windows, allow(dead_code))]
    pub fn reset_pressed(&self) { self.lock().reset = true; }
    #[cfg_attr(windows, allow(dead_code))]
    pub fn menu_pressed(&self) {
        let mut s = self.lock();
        s.menu = if s.menu.is_some() { None } else { Some(s.row) };
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn menu_open(&self) -> bool { self.lock().menu.is_some() }

    /// A key going down (or repeating). True: it was for the mod, and the game should not have it.
    pub fn key(&self, vk: u8, down: bool, modifiers: u8) -> bool {
        if !down { return false; }
        let mut s = self.lock();
        let s = &mut *s;
        if G::OWN_KEYS {
            let keys = s.keys.get_or_insert_with(|| Keys::load(&self.game.load("keys")));
            let binding = s.menu.is_some() && s.page == Page::Keys && keys.listening();
            match keys.pressed(vk, modifiers) {
                Some(_) if binding => {}
                Some(keys::FLY) => { s.toggle = true; return true; }
                Some(keys::RESET) => { s.reset = true; return true; }
                Some(_) => { s.menu = if s.menu.is_some() { None } else { Some(s.row) }; return true; }
                None => {}
            }
        }
        let Some(row) = s.menu else { return false };
        let busy = s.osd.as_ref().is_some_and(Osd::moving) || s.controls.as_ref().is_some_and(Controls::listening)
            || s.keys.as_ref().is_some_and(Keys::listening);
        if vk == VK_TAB && modifiers == 0 && !busy {
            s.page = match s.page {
                Page::Drones => Page::Rates,
                Page::Rates => Page::Osd,
                Page::Osd => Page::Settings,
                Page::Settings => Page::Controls,
                Page::Controls if G::OWN_KEYS => Page::Keys,
                _ => Page::Drones,
            };
            s.menu = Some(0);
            s.row = 0;
            return true;
        }
        if s.page == Page::Keys {
            let Some(keys) = &mut s.keys else { return false };
            let leave = vk == VK_ESCAPE && !keys.listening();
            if keys.key(vk, modifiers) { self.keep_keys(keys); }
            if leave { s.menu = None; }
            return true;
        }
        if vk == VK_TAB { return true; }
        let Some(list) = s.page.rows() else {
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
        };
        let rows = list.len();
        let row = row.min(rows - 1);
        match vk {
            VK_UP => s.menu = Some((row + rows - 1) % rows),
            VK_DOWN => s.menu = Some((row + 1) % rows),
            VK_LEFT => self.change(list[row], -1.0, modifiers & MOD_SHIFT != 0),
            VK_RIGHT => self.change(list[row], 1.0, modifiers & MOD_SHIFT != 0),
            VK_BACK => match list[row] { Some(i) => self.game.set_number(i, NUMBERS[i].3), None => self.set_rates(PRESETS[1].1) },
            VK_ESCAPE => s.menu = None,
            _ => return false,
        }
        s.row = s.menu.unwrap_or(row);
        true
    }

    /// Once a frame, on the game's script thread.
    pub fn tick(&self, player_ready: bool) { self.step(player_ready); }

    /// Once a frame, after `tick`: what the mod shows over the picture.
    pub fn draw(&self, c: &dyn Canvas) {
        let mut s = self.lock();
        let s = &mut *s;
        let (w, h) = c.size();
        s.wide = w / h.max(1.0);
        let osd = s.osd.get_or_insert_with(|| Osd::load(&self.game.load("osd")));
        let controls = s.controls.get_or_insert_with(|| self.load_controls());
        if s.menu.is_none() { controls.settle(); }
        let devices = if s.menu.is_some() { self.devices() } else { Vec::new() };
        if s.menu.is_some() && controls.listen(&devices) { self.keep_controls(controls); }
        // closing the menu in the middle of a move keeps it where it is
        if s.menu.is_none() && osd.moving() {
            osd.settle();
            self.keep_osd(osd);
        }
        if s.flight.is_some() && let Some(cam) = s.cam { tags(c, &s.tags, cam, s.wide); }
        let editing = s.menu.is_some() && s.page == Page::Osd;
        if let Some(f) = &s.flight { osd.draw(c, &show(f, s.now.alive), editing); } else if editing { osd.draw(c, &Show::example(), true); }
        // the lists would cover what is being moved
        if s.menu.is_none() && let Some(keys) = &mut s.keys { keys.settle(); }
        if let (Some(row), false) = (s.menu, osd.moving()) {
            match s.page {
                Page::Controls => controls.panel(c, &devices, self.pads.denied.lock().unwrap_or_else(|e| e.into_inner()).as_deref()),
                Page::Keys => s.keys.get_or_insert_with(|| Keys::load(&self.game.load("keys"))).panel(c),
                page => self.draw_menu(c, page, row),
            }
            osd.panel(c, s.page == Page::Osd);
            let k = osd::scale(c);
            let all = [(Page::Drones, "DRONES"), (Page::Rates, "RATES"), (Page::Osd, "OSD"), (Page::Settings, "SETTINGS"), (Page::Controls, "CONTROLS"), (Page::Keys, "KEYS")];
            let pages = &all[..if G::OWN_KEYS { 6 } else { 5 }];
            for (i, &(page, name)) in pages.iter().enumerate() {
                let (x, on) = ((40.0 + 130.0 * i as f32) * k, s.page == page);
                c.rect(x, 50.0 * k, 122.0 * k, 32.0 * k, if on { [0.12, 0.33, 0.5, 0.95] } else { [0.04, 0.05, 0.07, 0.88] }, 6.0 * k);
                let tw = c.measure(name, 0.85 * k).0;
                c.text(x + (122.0 * k - tw) / 2.0, 57.0 * k, name, 0.85 * k, if on { osd::WHITE } else { osd::GREY });
            }
        }
    }
}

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
