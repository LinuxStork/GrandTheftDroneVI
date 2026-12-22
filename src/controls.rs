//! Which controller flies, what its sticks and switches do, and the menu page to change that. Like the
//! display, it knows neither the mod loader nor the system.
use std::collections::BTreeMap;
use std::time::Instant;

use crate::osd::{BLUE, Canvas, Colour, GREEN, GREY, Key, PANEL, RED, WHITE, scale};
use crate::device::Device;
use crate::sim::Input;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Switch { Button(usize), Axis(usize, f64) }
impl Switch {
    fn on(self, d: &Device) -> bool {
        match self {
            Self::Button(n) => d.buttons.get(n) == Some(&true),
            // one position of a switch with two or three
            Self::Axis(n, at) => d.axes.get(n).is_some_and(|v| (v - at).abs() < 0.3),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Setup {
    /// Roll, pitch, throttle, yaw: the axis, and whether it is reversed.
    sticks: [(usize, bool); 4],
    /// The throttle starts in the middle of its stick, for sticks that spring back.
    half: bool,
    /// Per cent of the stick around its middle that does nothing.
    dead: u32,
    /// Arm, start or stop, back to the start.
    switches: [Option<Switch>; 3],
}
impl Setup {
    fn of(d: &Device) -> Self { Self { sticks: d.usual, half: d.pad, dead: if d.pad { 8 } else { 1 }, switches: [None; 3] } }

    /// The four sticks -1..1, before the throttle becomes 0..1.
    fn stick(&self, d: &Device, i: usize) -> f64 {
        let (axis, back) = self.sticks[i];
        let v = d.axes.get(axis).copied().unwrap_or(0.0);
        if back { -v } else { v }
    }
    fn input(&self, d: &Device) -> Input {
        let dead = f64::from(self.dead) / 100.0;
        let calm = |v: f64| if v.abs() <= dead { 0.0 } else { (v.abs() - dead) / (1.0 - dead) * v.signum() };
        let up = self.stick(d, 2);
        Input {
            roll: calm(self.stick(d, 0)), pitch: calm(self.stick(d, 1)), yaw: calm(self.stick(d, 3)),
            throttle: if self.half { calm(up).max(0.0) } else { (up + 1.0) / 2.0 },
        }
    }

    fn save(&self) -> String {
        let mut out = String::from("sticks");
        for (axis, back) in self.sticks { out += &format!(" {axis}{}", if back { '-' } else { '+' }); }
        out += &format!(" {} {}", u8::from(self.half), self.dead);
        for s in self.switches {
            out += &match s { None => " none".to_owned(), Some(Switch::Button(n)) => format!(" b{n}"), Some(Switch::Axis(n, at)) => format!(" a{n}:{at:.2}") };
        }
        out
    }
    fn load(text: &str) -> Option<Self> {
        let w: Vec<&str> = text.split_whitespace().collect();
        let ["sticks", a, b, c, d, half, dead, arm, start, reset] = w[..] else { return None };
        let stick = |t: &str| Some((t.get(..t.len() - 1)?.parse().ok()?, t.ends_with('-')));
        let switch = |t: &str| Some(match t.split_at_checked(1)? {
            ("b", n) => Some(Switch::Button(n.parse().ok()?)),
            ("a", v) => {
                let (n, at) = v.split_once(':')?;
                Some(Switch::Axis(n.parse().ok()?, at.parse::<f64>().ok().filter(|v| v.is_finite())?))
            }
            _ => None,
        });
        Some(Self {
            sticks: [stick(a)?, stick(b)?, stick(c)?, stick(d)?], half: half == "1", dead: dead.parse::<u32>().ok()?.min(MOST_DEAD),
            switches: [switch(arm)?, switch(start)?, switch(reset)?],
        })
    }
}
const MOST_DEAD: u32 = 30;

const ROWS: [(&str, &str); 11] = [
    ("Controller", "Left and right choose the radio or gamepad that flies."),
    ("Roll", "Enter, then move the stick to set it. Space reverses it."),
    ("Pitch", "Enter, then move the stick to set it. Space reverses it."),
    ("Throttle", "Enter, then move the stick to set it. Space reverses it."),
    ("Yaw", "Enter, then move the stick to set it. Space reverses it."),
    ("Throttle starts", "At the bottom for radios, in the middle for sticks that spring back."),
    ("Dead zone", "How much of the stick's middle does nothing."),
    ("Arm", "Enter, then flip your switch. Without one, throttle down arms."),
    ("Start / stop", "Enter, then press what should do the same as the start key."),
    ("Back to start", "Enter, then press what should put the drone back."),
    ("Reset this controller", "Enter puts all of the above back to the default."),
];
const HOW: [&str; 4] = ["Push the stick to the RIGHT", "Push the stick FORWARD (up)", "Push the throttle all the way UP", "Push the stick to the RIGHT"];

/// Waiting for something to be moved: since when, how it was before, and an axis that is on its way.
struct Listen { since: Instant, was: Device, going: Option<(usize, f64, Instant)> }

#[derive(Default)]
pub struct Controls {
    pick: Option<String>,
    setups: BTreeMap<String, Setup>,
    row: usize,
    listen: Option<Listen>,
    /// The switches as last seen, so that only a new press counts.
    held: [bool; 3],
    /// A gamepad's arm button switches between the two.
    armed: bool,
}

/// What the controller says now.
#[derive(Clone, Copy, Default)]
pub struct Reading {
    pub alive: bool,
    pub input: Input,
    /// Whether the arm switch, if there is one, allows it.
    pub arm: bool,
    pub start: bool,
    pub reset: bool,
}

impl Controls {
    pub fn load(text: &str) -> Self {
        let mut c = Self::default();
        for line in text.lines() {
            match line.split_once('\t') {
                Some(("use", id)) => c.pick = Some(id.to_owned()),
                Some((id, setup)) => if let Some(s) = Setup::load(setup) { c.setups.insert(id.to_owned(), s); },
                None => {}
            }
        }
        c
    }
    pub fn save(&self) -> String {
        let mut out = self.pick.iter().map(|id| format!("use\t{id}\n")).collect::<String>();
        for (id, s) in &self.setups { out += &format!("{id}\t{}\n", s.save()); }
        out
    }

    /// The chosen controller; without a choice a radio before a gamepad.
    fn device<'a>(&self, all: &'a [Device]) -> Option<&'a Device> {
        match &self.pick {
            Some(id) => all.iter().find(|d| d.id == *id).or_else(|| all.iter().find(|d| same_model(&d.id, id))),
            None => all.iter().find(|d| !d.pad).or(all.first()),
        }
    }
    fn setup(&self, d: &Device) -> Setup {
        let kept = self.setups.get(&d.id).or_else(|| self.setups.iter().find(|(id, _)| same_model(id, &d.id)).map(|(_, s)| s));
        kept.cloned().unwrap_or_else(|| Setup::of(d))
    }
    pub fn listening(&self) -> bool { self.listen.is_some() }
    pub fn settle(&mut self) { self.listen = None; }
    /// A new flight starts with a gamepad's arm button off.
    pub fn disarm(&mut self) { self.armed = false; }

    pub fn read(&mut self, all: &[Device]) -> Reading {
        let Some(d) = self.device(all) else {
            // whatever is held when it comes back is not a new press
            (self.held, self.armed) = ([true; 3], false);
            return Reading::default();
        };
        let s = self.setup(d);
        let now = s.switches.map(|w| w.is_some_and(|w| w.on(d)));
        let new: [bool; 3] = std::array::from_fn(|i| now[i] && !self.held[i] && self.listen.is_none());
        self.held = now;
        if new[0] { self.armed = !self.armed; }
        let arm = match s.switches[0] { None => true, Some(Switch::Button(_)) if d.pad => self.armed, Some(_) => now[0] };
        Reading { alive: true, input: s.input(d), arm, start: new[1], reset: new[2] }
    }

    /// Looks for what is being moved, while waiting for that. True: something was set.
    pub fn listen(&mut self, all: &[Device]) -> bool {
        let Some(d) = self.device(all).cloned() else { self.listen = None; return false };
        let Some(l) = &mut self.listen else { return false };
        if l.since.elapsed().as_secs() >= 10 || l.was.id != d.id { self.listen = None; return false; }
        let moved = |i: usize| d.axes[i] - l.was.axes[i];
        let most = (0..d.axes.len()).max_by(|a, b| moved(*a).abs().total_cmp(&moved(*b).abs()));
        if (1..5).contains(&self.row) {
            let Some(axis) = most.filter(|i| moved(*i).abs() > 0.6) else { return false };
            let back = moved(axis) < 0.0;
            let (mut s, i) = (self.setup(&d), self.row - 1);
            // whichever had it before gets this one's
            if let Some(other) = (0..4).find(|o| *o != i && s.sticks[*o].0 == axis) { s.sticks[other] = s.sticks[i]; }
            s.sticks[i] = (axis, back);
            self.setups.insert(d.id.clone(), s);
            self.listen = None;
            return true;
        }
        let mut found = (0..d.buttons.len()).find(|i| d.buttons[*i] && !l.was.buttons[*i]).map(Switch::Button);
        // a button that was down and is let go can be pressed again
        for (was, now) in l.was.buttons.iter_mut().zip(&d.buttons) { *was &= *now; }
        if found.is_none() {
            // switches on an axis: once it has stopped somewhere else
            l.going = match (most.filter(|i| moved(*i).abs() > 0.4), l.going) {
                (Some(i), Some((g, at, since))) if g == i && (d.axes[i] - at).abs() < 0.05 => {
                    if since.elapsed().as_millis() > 250 { found = Some(Switch::Axis(i, d.axes[i])); }
                    Some((g, at, since))
                }
                (Some(i), _) => Some((i, d.axes[i], Instant::now())),
                (None, _) => None,
            };
        }
        if found.is_none() { return false; }
        let mut s = self.setup(&d);
        s.switches[self.row - 7] = found;
        self.setups.insert(d.id.clone(), s);
        // setting it is not pressing it
        self.held[self.row - 7] = true;
        self.listen = None;
        true
    }

    /// True: something changed that is worth saving.
    pub fn key(&mut self, key: Key, all: &[Device]) -> bool {
        if self.listen.is_some() {
            if key == Key::Leave { self.listen = None; }
            return false;
        }
        let row = self.row;
        match key {
            Key::Up => { self.row = (row + ROWS.len() - 1) % ROWS.len(); return false; }
            Key::Down => { self.row = (row + 1) % ROWS.len(); return false; }
            Key::Leave => return false,
            _ => {}
        }
        if row == 0 {
            // automatic, then each model once
            let mut ids: Vec<Option<String>> = vec![None];
            for d in all { if !ids.contains(&Some(d.id.clone())) { ids.push(Some(d.id.clone())); } }
            let (at, n) = (ids.iter().position(|i| *i == self.pick).unwrap_or(0), ids.len());
            self.pick = match key { Key::Left => ids.swap_remove((at + n - 1) % n), Key::Default => None, _ => ids.swap_remove((at + 1) % n) };
            (self.held, self.armed) = ([true; 3], false);
            return true;
        }
        let Some(d) = self.device(all) else { return false };
        let (mut s, start) = (self.setup(d), Setup::of(d));
        match (row, key) {
            (1..5 | 7..10, Key::Select) => {
                self.listen = Some(Listen { since: Instant::now(), was: d.clone(), going: None });
                return false;
            }
            (1..5, Key::Default) => s.sticks[row - 1] = start.sticks[row - 1],
            (1..5, _) => s.sticks[row - 1].1 = !s.sticks[row - 1].1,
            (5, Key::Default) => s.half = start.half,
            (5, _) => s.half = !s.half,
            (6, Key::Left) => s.dead = s.dead.saturating_sub(1),
            (6, Key::Right) => s.dead = (s.dead + 1).min(MOST_DEAD),
            (6, Key::Default) => s.dead = start.dead,
            (7..10, Key::Default) => s.switches[row - 7] = None,
            (10, Key::Select | Key::Default) => { self.setups.remove(&d.id); return true; }
            _ => return false,
        }
        self.setups.insert(d.id.clone(), s);
        true
    }

    /// The page, on the left. `denied`: a controller that is there but may not be read.
    pub fn panel(&self, c: &dyn Canvas, all: &[Device], denied: Option<&str>) {
        let k = scale(c);
        let (x, y, wide, line) = (40.0 * k, 90.0 * k, 600.0 * k, 34.0 * k);
        let foot = 62.0 * k + line * ROWS.len() as f32;
        c.rect(x, y, wide, foot + 92.0 * k, PANEL, 10.0 * k);
        c.text(x + 18.0 * k, y + 14.0 * k, "CONTROLS", 1.2 * k, WHITE);
        let device = self.device(all);
        let setup = device.map(|d| self.setup(d));
        let bar = |top: f32, from: f64, to: f64, colour: Colour| {
            let (l, w) = (x + 360.0 * k, 222.0 * k);
            let at = |v: f64| l + w * ((v.clamp(-1.0, 1.0) + 1.0) / 2.0) as f32;
            c.rect(l, top + 5.0 * k, w, 10.0 * k, [0.25, 0.28, 0.33, 1.0], 4.0 * k);
            c.rect(at(from.min(to)), top + 5.0 * k, at(from.max(to)) - at(from.min(to)), 10.0 * k, colour, 3.0 * k);
            c.rect(at(to) - 2.5 * k, top + 1.0 * k, 5.0 * k, 18.0 * k, WHITE, 2.0 * k);
        };
        for (r, (name, _)) in ROWS.iter().enumerate() {
            let top = y + 54.0 * k + line * r as f32;
            let chosen = r == self.row;
            if chosen { c.rect(x + 8.0 * k, top - 5.0 * k, wide - 16.0 * k, line - 3.0 * k, [0.35, 0.72, 1.0, 0.22], 5.0 * k); }
            c.text(x + 18.0 * k, top, name, 0.95 * k, if chosen { WHITE } else { GREY });
            let value = match (r, device, &setup) {
                (0, Some(d), _) => shorten(&if self.pick.is_none() { format!("Automatic: {}", d.name) } else { d.name.clone() }, 38),
                (0, None, _) => if self.pick.is_some() { "Not connected".to_owned() } else { "None found".to_owned() },
                (1..5, Some(d), Some(s)) => {
                    let (axis, back) = s.sticks[r - 1];
                    let v = [s.input(d).roll, s.input(d).pitch, s.input(d).throttle * 2.0 - 1.0, s.input(d).yaw][r - 1];
                    bar(top, if r == 3 { -1.0 } else { 0.0 }, v, GREEN);
                    format!("{} {}{}", if d.pad { "Axis" } else { "Channel" }, axis + 1, if back { ", reversed" } else { "" })
                }
                (5, _, Some(s)) => if s.half { "In the middle" } else { "At the bottom" }.to_owned(),
                (6, _, Some(s)) => format!("{} %", s.dead),
                (7..10, Some(d), Some(s)) => match s.switches[r - 7] {
                    None => if r == 7 { "Throttle down" } else { "Not set" }.to_owned(),
                    Some(w) => {
                        let on = w.on(d);
                        c.rect(x + 360.0 * k, top + 3.0 * k, 14.0 * k, 14.0 * k, if on { GREEN } else { [0.25, 0.28, 0.33, 1.0] }, 7.0 * k);
                        match w { Switch::Button(n) => format!("Button {}", n + 1), Switch::Axis(n, _) => format!("{} {}", if d.pad { "Axis" } else { "Channel" }, n + 1) }
                    }
                },
                _ => String::new(),
            };
            c.text(x + 190.0 * k, top, &value, 0.95 * k, if chosen { BLUE } else { WHITE });
        }
        let (tell, colour) = if let Some(l) = &self.listen {
            let what = if self.row < 5 { HOW[self.row - 1] } else if self.row == 7 { "Flip your arm switch to ON" } else { "Press the button or flip the switch" };
            (format!("{what}   ({} s, Esc = cancel)", 10u64.saturating_sub(l.since.elapsed().as_secs())), GREEN)
        } else if let (None, Some(name)) = (device, denied) {
            (format!("{} is there, but Linux does not let you read it.", shorten(name, 32)), RED)
        } else if device.is_none() {
            ("Plug in a gamepad, or a radio set to USB Joystick.".to_owned(), RED)
        } else { (ROWS[self.row].1.to_owned(), WHITE) };
        c.text(x + 18.0 * k, y + foot + 8.0 * k, &tell, 0.85 * k, colour);
        c.text(x + 18.0 * k, y + foot + 44.0 * k, "Enter = set,  Space = reverse,  Backspace = default,  Tab = rates", 0.75 * k, GREY);
    }
}
fn shorten(text: &str, most: usize) -> String {
    if text.chars().count() <= most { text.to_owned() } else { text.chars().take(most - 2).chain("..".chars()).collect() }
}

/// Two ids of the same model, by the USB numbers at their end: Linux and Windows name a device
/// a little differently.
fn same_model(a: &str, b: &str) -> bool {
    let usb = |id: &str| id.rsplit_once(' ').map(|(_, n)| n.to_ascii_lowercase()).filter(|n| n.len() == 9 && n.as_bytes()[4] == b':');
    usb(a).is_some() && usb(a) == usb(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn radio() -> Device {
        Device { id: "R 1:2".into(), name: "R".into(), pad: false, axes: vec![0.0, 0.0, -1.0, 0.0, -1.0, 0.0], buttons: vec![false; 4], usual: [(0, false), (1, false), (2, false), (3, false)] }
    }
    fn gamepad() -> Device {
        Device { id: "G 3:4".into(), name: "G".into(), pad: true, axes: vec![0.0; 6], buttons: vec![false; 4], usual: [(3, false), (4, true), (1, true), (0, false)] }
    }
    fn go(c: &mut Controls, row: usize) { while c.row != row { c.key(Key::Down, &[]); } }

    #[test]
    fn a_radio_flies_as_it_is() {
        let (mut c, mut d) = (Controls::default(), radio());
        d.axes[..4].copy_from_slice(&[1.0, -1.0, 0.0, 0.005]);
        let r = c.read(&[gamepad(), d]);
        assert!(r.alive && r.arm && !r.start);
        assert_eq!((r.input.roll, r.input.pitch, r.input.throttle, r.input.yaw), (1.0, -1.0, 0.5, 0.0));
        assert!(!c.read(&[]).alive);
    }
    #[test]
    fn a_gamepad_has_no_throttle_in_the_middle_and_its_button_arms_and_disarms() {
        let (mut c, mut d) = (Controls::default(), gamepad());
        c.read(&[d.clone()]);
        assert_eq!(c.read(&[d.clone()]).input.throttle, 0.0);
        d.axes[1] = -1.0;
        assert_eq!(c.read(&[d.clone()]).input.throttle, 1.0);
        c.setups.insert(d.id.clone(), Setup { switches: [Some(Switch::Button(2)), None, None], ..Setup::of(&d) });
        c.read(&[d.clone()]);
        let mut press = |on: bool| { d.buttons[2] = on; c.read(&[d.clone()]).arm };
        assert_eq!([press(false), press(true), press(false), press(true), press(false)], [false, true, true, false, false]);
    }
    #[test]
    fn sticks_are_set_by_moving_them() {
        let (mut c, mut d) = (Controls::default(), radio());
        go(&mut c, 1);
        c.key(Key::Select, &[d.clone()]);
        assert!(c.listening() && !c.listen(&[d.clone()]));
        d.axes[3] = -0.9;
        assert!(c.listen(&[d.clone()]) && !c.listening());
        let s = c.setup(&d);
        assert_eq!((s.sticks[0], s.sticks[3]), ((3, true), (0, false)), "yaw gets roll's old one");
        assert!(c.read(&[d.clone()]).input.roll > 0.85);
        assert!(c.key(Key::Toggle, &[d.clone()]) && c.read(&[d]).input.roll < -0.85);
    }
    #[test]
    fn switches_are_set_without_pressing_them() {
        let (mut c, mut d) = (Controls::default(), radio());
        go(&mut c, 8);
        c.key(Key::Select, &[d.clone()]);
        d.buttons[1] = true;
        assert!(c.listen(&[d.clone()]) && !c.read(&[d.clone()]).start);
        d.buttons[1] = false;
        assert!(!c.read(&[d.clone()]).start);
        d.buttons[1] = true;
        assert!(c.read(&[d.clone()]).start && !c.read(&[d.clone()]).start, "once for each press");
        // a switch with three positions, on a channel
        go(&mut c, 7);
        c.key(Key::Select, &[d.clone()]);
        d.axes[4] = 0.0;
        assert!(!c.listen(&[d.clone()]), "it may still be moving");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(c.listen(&[d.clone()]) && c.read(&[d.clone()]).arm);
        d.axes[4] = 1.0;
        assert!(!c.read(&[d.clone()]).arm);
        let again = Controls::load(&c.save());
        assert_eq!((again.setups, again.pick), (c.setups, None));
    }
    #[test]
    fn the_choice_is_kept_and_broken_files_are_not_a_problem() {
        let (mut c, all) = (Controls::default(), [radio(), gamepad()]);
        c.key(Key::Left, &all);
        assert_eq!(c.device(&all).unwrap().id, "G 3:4");
        let again = Controls::load(&c.save());
        assert_eq!(again.device(&all).unwrap().id, "G 3:4");
        assert!(again.device(&all[..1]).is_none(), "another one does not take over");
        assert!(Controls::load("R 1:2\tsticks 0+ 1+\nnonsense\nX\tsticks é + + + 0 1 é b aa\nY\tsticks 0+ 1+ 2+ 3+ 0 1 a1:NaN none none\n").setups.is_empty());
    }
    #[test]
    fn the_same_model_under_another_name_keeps_its_setup() {
        let mut linux = radio();
        linux.id = "EdgeTX Radiomaster Pocket Joystick 1209:4f54".into();
        let mut windows = linux.clone();
        windows.id = "EdgeTX Radiomaster Pocket 1209:4F54".into();
        let c = Controls::load(&format!("use\t{}\n{}\tsticks 0+ 1+ 2+ 3+ 0 1 a4:1.00 none none\n", linux.id, linux.id));
        assert_eq!(c.device(&[gamepad(), windows.clone()]).map(|d| &d.id), Some(&windows.id));
        assert_eq!(c.setup(&windows).switches[0], Some(Switch::Axis(4, 1.0)));
        assert!(!same_model("R 1:2", "G 1:2") && !same_model("a", "a"), "the test devices' short ids are not USB numbers");
    }
    #[test]
    fn picture() {
        let mut d = radio();
        d.name = "EdgeTX Radiomaster Pocket Joystick".into();
        (d.axes[0], d.axes[1], d.axes[2], d.axes[4]) = (0.4, -0.7, 0.1, 1.0);
        let mut c = Controls { row: 7, ..Controls::default() };
        c.setups.insert(d.id.clone(), Setup { switches: [Some(Switch::Axis(4, 1.0)), Some(Switch::Button(2)), None], ..Setup::of(&d) });
        c.key(Key::Select, &[d.clone()]);
        crate::osd::tests::picture("CONTROLS_PICTURE", |paper| c.panel(paper, &[d], None));
    }
}
