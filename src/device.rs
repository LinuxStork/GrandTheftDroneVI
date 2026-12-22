//! A radio or gamepad as the rest of the mod sees it, whatever the system reads it with.
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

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
    /// The ViceHook plugin's threads stop by the frames stopping instead.
    #[cfg_attr(windows, allow(dead_code))]
    pub stop: AtomicBool,
}

#[derive(Clone, Copy)]
pub struct Range { pub low: i32, pub high: i32 }
impl Range {
    pub fn of(self, v: i32) -> f64 {
        let (low, high, v) = (f64::from(self.low), f64::from(self.high), f64::from(v));
        // the middle of 0..2047 is 1024, and of -32768..32767 it is 0
        let middle = ((low + high + 1.0) / 2.0).floor();
        let side = if v < middle { middle - low } else { high - middle };
        if side <= 0.0 { 0.0 } else { ((v - middle) / side).clamp(-1.0, 1.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_have_their_middle_and_ends() {
        for (low, middle, high) in [(0, 1024, 2047), (0, 128, 255), (-32768, 0, 32767), (0, 32768, 65535)] {
            let r = Range { low, high };
            assert_eq!((r.of(low), r.of(middle), r.of(high), r.of(high + 9)), (-1.0, 0.0, 1.0, 1.0));
        }
        assert_eq!(Range { low: 0, high: 0 }.of(5), 0.0);
    }
}
