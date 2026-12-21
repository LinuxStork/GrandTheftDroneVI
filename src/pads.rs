//! Radios and gamepads, read straight from Linux. This is the only file a port to another system has
//! to replace: it keeps `Shared::devices` up to date from its own thread.
use std::fs::{File, OpenOptions, read_dir, read_to_string};
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    /// The same each time this model is plugged in.
    pub id: String,
    pub name: String,
    /// A gamepad: sticks that spring back and buttons that do not stay down. Otherwise a radio.
    pub pad: bool,
    /// -1..1, up and right as the device has them.
    pub axes: Vec<f64>,
    pub buttons: Vec<bool>,
    /// Which axes are most likely roll, pitch, throttle and yaw, and whether they are reversed.
    pub usual: [(usize, bool); 4],
}
#[derive(Default)]
pub struct Shared {
    pub devices: Mutex<Vec<Device>>,
    /// The name of a controller this user may not read.
    pub denied: Mutex<Option<String>>,
    pub stop: AtomicBool,
}

const NONBLOCK: i32 = 0o4000;
unsafe extern "C" { fn ioctl(fd: i32, request: std::ffi::c_ulong, ...) -> i32; }

/// A kernel bitmap as sysfs prints it: words of hex, the highest first.
fn bits(text: &str) -> Vec<u16> {
    let mut on = Vec::new();
    for (i, word) in text.split_whitespace().rev().enumerate() {
        let word = u64::from_str_radix(word, 16).unwrap_or(0);
        on.extend((0..64).filter(|b| word >> b & 1 == 1).map(|b| (i * 64 + b) as u16));
    }
    on
}

/// The axes and buttons of a controller, by their Linux codes. `None` for everything else, so that
/// keyboards and mice are never opened.
fn controller(abs: &str, key: &str, properties: &str) -> Option<(Vec<u16>, Vec<u16>)> {
    let (abs, key) = (bits(abs), bits(key));
    let axes: Vec<u16> = abs.into_iter().filter(|c| *c < 0x20).collect();
    let buttons: Vec<u16> = key.iter().copied().filter(|c| (0x120..0x140).contains(c) || (0x220..0x224).contains(c) || (0x2c0..0x2e8).contains(c)).collect();
    let typing = key.iter().any(|c| (1..0x100).contains(c));
    let pointing = key.iter().any(|c| (0x110..0x118).contains(c) || (0x140..0x150).contains(c));
    let motion = bits(properties).contains(&6);
    (axes.len() >= 2 && axes.contains(&0) && !typing && !pointing && !motion && (!buttons.is_empty() || axes.len() >= 4)).then_some((axes, buttons))
}

/// Gamepads have two sticks and, unlike EdgeTX radios, a d-pad.
fn usual(axes: &[u16], pad: bool) -> [(usize, bool); 4] {
    let at = |code: u16| axes.iter().position(|c| *c == code).unwrap_or(0);
    if !pad { return [(0, false), (1, false), (2, false), (3, false)].map(|(i, r)| (i.min(axes.len() - 1), r)); }
    let right = if axes.contains(&3) && axes.contains(&4) { (3, 4) } else { (2, 5) };
    [(at(right.0), false), (at(right.1), true), (at(1), true), (at(0), false)]
}

#[derive(Clone, Copy)]
struct Range { low: i32, high: i32 }
impl Range {
    fn of(self, v: i32) -> f64 {
        let (low, high, v) = (f64::from(self.low), f64::from(self.high), f64::from(v));
        // the middle of 0..2047 is 1024, and of -32768..32767 it is 0
        let middle = ((low + high + 1.0) / 2.0).floor();
        let side = if v < middle { middle - low } else { high - middle };
        if side <= 0.0 { 0.0 } else { ((v - middle) / side).clamp(-1.0, 1.0) }
    }
}

struct Open { node: String, file: File, codes: (Vec<u16>, Vec<u16>), ranges: Vec<Range>, state: Device }

impl Open {
    /// Asks for everything as it is now.
    fn refresh(&mut self) -> bool {
        let fd = self.file.as_raw_fd();
        self.ranges.clear();
        for (i, code) in self.codes.0.iter().enumerate() {
            let mut info = [0i32; 6];
            // SAFETY: EVIOCGABS fills the six numbers of `input_absinfo`.
            if unsafe { ioctl(fd, 0x8018_4540 + std::ffi::c_ulong::from(*code), info.as_mut_ptr()) } < 0 { return false; }
            let range = Range { low: info[1], high: info[2] };
            self.state.axes[i] = range.of(info[0]);
            self.ranges.push(range);
        }
        let mut held = [0u8; 96];
        // SAFETY: EVIOCGKEY fills at most the 96 bytes its request says.
        if unsafe { ioctl(fd, 0x8060_4518, held.as_mut_ptr()) } < 0 { return false; }
        for (on, code) in self.state.buttons.iter_mut().zip(&self.codes.1) { *on = held[usize::from(*code) / 8] >> (code % 8) & 1 == 1; }
        true
    }

    /// Takes in what happened since. `None` once it is unplugged, otherwise whether anything changed.
    fn update(&mut self) -> Option<bool> {
        let (mut b, mut changed) = ([0u8; 24 * 64], false);
        loop {
            let n = match self.file.read(&mut b) {
                Ok(0) => return None,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Some(changed),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return None,
            };
            changed = true;
            for e in b[..n].as_chunks::<24>().0 {
                let (kind, code) = (u16::from_le_bytes([e[16], e[17]]), u16::from_le_bytes([e[18], e[19]]));
                let value = i32::from_le_bytes([e[20], e[21], e[22], e[23]]);
                match kind {
                    // some were lost
                    0 if code == 3 => { if !self.refresh() { return None; } }
                    1 => if let Some(i) = self.codes.1.iter().position(|c| *c == code) { self.state.buttons[i] = value != 0; },
                    3 => if let Some(i) = self.codes.0.iter().position(|c| *c == code) { self.state.axes[i] = self.ranges[i].of(value); },
                    _ => {}
                }
            }
        }
    }
}

/// Opens the controllers that are not open yet. Returns the name of one that may not be read.
fn scan(open: &mut Vec<Open>) -> Option<String> {
    let mut denied = None;
    for entry in read_dir("/sys/class/input").into_iter().flatten().flatten() {
        let node = entry.file_name().to_string_lossy().into_owned();
        if !node.starts_with("event") || open.iter().any(|o| o.node == node) { continue; }
        let about = |what: &str| read_to_string(entry.path().join("device").join(what)).unwrap_or_default().trim().to_owned();
        let Some(codes) = controller(&about("capabilities/abs"), &about("capabilities/key"), &about("properties")) else { continue };
        let name: String = about("name").chars().filter(|c| !c.is_control()).collect();
        let file = match OpenOptions::new().read(true).custom_flags(NONBLOCK).open(format!("/dev/input/{node}")) {
            Ok(f) => f,
            Err(e) => {
                if e.kind() == ErrorKind::PermissionDenied { denied = Some(name); }
                continue;
            }
        };
        let pad = codes.0.contains(&0x10) || codes.1.contains(&0x220);
        let state = Device {
            id: format!("{name} {}:{}", about("id/vendor"), about("id/product")), name, pad,
            axes: vec![0.0; codes.0.len()], buttons: vec![false; codes.1.len()], usual: usual(&codes.0, pad),
        };
        let mut new = Open { node, file, codes, ranges: Vec::new(), state };
        if new.refresh() { open.push(new); }
    }
    open.sort_by(|a, b| (a.node.len(), &a.node).cmp(&(b.node.len(), &b.node)));
    denied
}

/// Runs until `stop`. Controllers can come and go meanwhile.
pub fn run(shared: &Shared) {
    let (mut open, mut scanned): (Vec<Open>, Option<Instant>) = (Vec::new(), None);
    while !shared.stop.load(Ordering::Acquire) {
        let mut changed = false;
        if scanned.is_none_or(|t| t.elapsed().as_secs_f32() > 1.0) {
            let before = open.len();
            let denied = scan(&mut open);
            *shared.denied.lock().unwrap_or_else(|e| e.into_inner()) = denied;
            changed = open.len() != before;
            scanned = Some(Instant::now());
        }
        open.retain_mut(|o| {
            let news = o.update();
            changed |= news != Some(false);
            news.is_some()
        });
        if changed { *shared.devices.lock().unwrap_or_else(|e| e.into_inner()) = open.iter().map(|o| o.state.clone()).collect(); }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_controllers_are_opened() {
        // as Linux lists them: a radio, a mouse and a keyboard
        let (axes, buttons) = controller("ff", "ff 0 0 0 0 0 0 ffff000000000000 0 0 0 0", "0").expect("the radio");
        assert_eq!((axes, buttons.len(), buttons[0], buttons[16]), ((0..8).collect::<Vec<u16>>(), 24, 0x130, 0x2c0));
        let keys = "3f00733fff 0 0 483ffff17aff32d bfd4444600000000 ffff0001 130ff38b17d007 ffff7bfad9415fff ffbeffdfffefffff fffffffffffffffe";
        assert!(controller("100000000", keys, "0").is_none());
        assert!(controller("3003f", keys, "0").is_none(), "a keyboard that says it has sticks");
        assert!(controller("3", "e520 10000 0 0 0 0", "5").is_none(), "a touchpad");
        assert!(controller("3f", "0", "40").is_none(), "a gamepad's motion sensor");
        // an Xbox pad
        let (axes, _) = controller("3003f", "7cdb000000000000 0 0 0 0", "0").expect("the pad");
        assert_eq!(usual(&axes, true), [(3, false), (4, true), (1, true), (0, false)]);
    }
    #[test]
    fn ranges_have_their_middle_and_ends() {
        for (low, middle, high) in [(0, 1024, 2047), (0, 128, 255), (-32768, 0, 32767)] {
            let r = Range { low, high };
            assert_eq!((r.of(low), r.of(middle), r.of(high), r.of(high + 9)), (-1.0, 0.0, 1.0, 1.0));
        }
        assert_eq!(Range { low: 0, high: 0 }.of(5), 0.0);
    }
    /// Shows what is plugged in, when the sandbox lets controllers through.
    #[test]
    fn what_is_plugged_in() {
        let mut open = Vec::new();
        let denied = scan(&mut open);
        for o in &open { println!("{:?} from {}", o.state, o.node); }
        println!("{} controllers, not allowed: {denied:?}", open.len());
        assert!(open.iter_mut().all(|o| o.update().is_some()));
    }
}
