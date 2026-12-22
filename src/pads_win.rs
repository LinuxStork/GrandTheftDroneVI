//! Radios and gamepads on Windows (and Wine, Proton), read with winmm's joystick calls: on its own
//! thread, as Wine looks for new devices inside them now and then, which takes a while.
use std::time::{Duration, Instant};

use crate::device::{Device, Range, Shared};

#[repr(C)]
struct Caps {
    mid: u16,
    pid: u16,
    name: [u16; 32],
    /// x, y and z, each lowest and highest
    xyz: [u32; 6],
    buttons: u32,
    period: [u32; 2],
    /// r, u and v, each lowest and highest
    ruv: [u32; 6],
    caps: u32,
    max_axes: u32,
    axes: u32,
    max_buttons: u32,
    reg_key: [u16; 32],
    oem: [u16; 260],
}
#[repr(C)]
#[derive(Default)]
struct Info { size: u32, flags: u32, pos: [u32; 6], buttons: u32, button_number: u32, pov: u32, reserved: [u32; 2] }

#[link(name = "winmm", kind = "raw-dylib")]
unsafe extern "system" {
    fn joyGetNumDevs() -> u32;
    fn joyGetDevCapsW(id: usize, caps: *mut Caps, size: u32) -> u32;
    fn joyGetPosEx(id: u32, info: *mut Info) -> u32;
}
const RETURN_ALL: u32 = 0xFF;
const HAS: [u32; 4] = [1, 2, 4, 8]; // z, r, u, v
const HAS_POV: u32 = 0x10;

/// winmm's axes as Linux has them, the channels of a radio in order: x, y, z, then u, v, r
/// (Wine puts the rotations x, y and z in u, v and r).
const ORDER: [usize; 6] = [0, 1, 2, 4, 5, 3];

struct Open { id: u32, axes: Vec<(usize, Range)>, buttons: usize, state: Device }

fn connect(id: u32) -> Option<Open> {
    // SAFETY: plain calls with our own buffers of the sizes winmm expects.
    let mut caps: Caps = unsafe { std::mem::zeroed() };
    if unsafe { joyGetDevCapsW(id as usize, &mut caps, size_of::<Caps>() as u32) } != 0 { return None; }
    let mut info = Info { size: size_of::<Info>() as u32, flags: RETURN_ALL, ..Info::default() };
    if unsafe { joyGetPosEx(id, &mut info) } != 0 { return None; }
    let end = caps.name.iter().position(|c| *c == 0).unwrap_or(caps.name.len());
    let name = String::from_utf16_lossy(&caps.name[..end]).trim().to_owned();
    let range = |i: usize| {
        let (low, high) = if i < 3 { (caps.xyz[i * 2], caps.xyz[i * 2 + 1]) } else { (caps.ruv[(i - 3) * 2], caps.ruv[(i - 3) * 2 + 1]) };
        Range { low: low.min(i32::MAX as u32) as i32, high: high.min(i32::MAX as u32) as i32 }
    };
    let axes: Vec<(usize, Range)> = ORDER.iter().filter(|&&i| i < 2 || caps.caps & HAS[i - 2] != 0).map(|&i| (i, range(i))).collect();
    let lower = name.to_ascii_lowercase();
    let pad = caps.caps & HAS_POV != 0 || ["xbox", "controller", "gamepad", "pad", "dualsense", "dualshock", "gamesir"].iter().any(|w| lower.contains(w));
    let at = |i: usize| axes.iter().position(|a| a.0 == i);
    // gamepads: the right stick is u and v, else z and r; the left one x and y
    let usual = if pad {
        let (rx, ry) = at(4).zip(at(5)).or(at(2).zip(at(3))).unwrap_or((0, 1));
        [(rx, false), (ry, true), (1, true), (0, false)]
    } else {
        [0, 1, 2, 3].map(|i| (i.min(axes.len() - 1), false))
    };
    let buttons = (caps.buttons as usize).min(32);
    let state = Device {
        id: format!("{} {:04x}:{:04x}", if name.is_empty() { "Joystick" } else { &name }, caps.mid, caps.pid),
        name: if name.is_empty() { format!("Joystick {}", id + 1) } else { name },
        pad, axes: vec![0.0; axes.len()], buttons: vec![false; buttons], usual,
    };
    Some(Open { id, axes, buttons, state })
}

fn read(o: &mut Open) -> bool {
    let mut info = Info { size: size_of::<Info>() as u32, flags: RETURN_ALL, ..Info::default() };
    // SAFETY: as in `connect`.
    if unsafe { joyGetPosEx(o.id, &mut info) } != 0 { return false; }
    for (v, (i, r)) in o.state.axes.iter_mut().zip(&o.axes) { *v = r.of(info.pos[*i].min(i32::MAX as u32) as i32); }
    for (b, on) in o.state.buttons.iter_mut().enumerate().take(o.buttons) { *on = info.buttons >> b & 1 == 1; }
    true
}

/// Keeps `shared.devices` up to date until `alive` says the mod is gone.
pub fn run(shared: &Shared, alive: &dyn Fn() -> bool) {
    let mut open: Vec<Open> = Vec::new();
    let mut scanned: Option<Instant> = None;
    while alive() {
        let mut changed = false;
        if scanned.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            scanned = Some(Instant::now());
            // SAFETY: a plain call.
            let slots = unsafe { joyGetNumDevs() }.min(16);
            for id in 0..slots {
                if open.iter().any(|o| o.id == id) { continue; }
                if let Some(o) = connect(id) { open.push(o); changed = true; }
            }
        }
        let before = open.len();
        open.retain_mut(read);
        changed |= open.len() != before;
        let now: Vec<Device> = open.iter().map(|o| o.state.clone()).collect();
        let mut devices = shared.devices.lock().unwrap_or_else(|e| e.into_inner());
        if changed || *devices != now { *devices = now; }
        drop(devices);
        std::thread::sleep(Duration::from_millis(2));
    }
    shared.devices.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
