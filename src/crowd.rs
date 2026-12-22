//! People and the drone: who notices it, and what they do about it. Each person has a temper of their
//! own (from their handle, so it stays the same while they are around): calm ones mostly ignore it,
//! curious ones film it or cheer, grumpy ones fold their arms, timid ones cower. Their attention
//! grows while the drone is near and in sight, and fades when it goes. Pressure grows only while it
//! is close (a few metres): a drone that keeps following someone, or comes right at them, makes
//! them run; one watching from a distance does not.
//!
//! No game calls here: `lib.rs` finds the people, says where the drone is, and does what comes back.
use std::collections::HashMap;

/// A person's handle, as the game gives it.
pub type Id = [u64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Temper { Calm, Curious, Grumpy, Timid }

/// What a person is to do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Stop and turn to the drone.
    Face,
    /// One of the game's scenarios, for this many seconds: filming, a photo, cheering, arms folded...
    Scenario(u32, u32),
    Cower(u32),
    /// Run away; true: at full speed, not the walk-away most do.
    Flee(bool),
}

/// The game's scenarios (Kerosene's list, from the game's own files), by what they look like.
pub const FILM: u32 = 0xF735_6024; // Stand Cellphone Camera
pub const FILM_HIGH: u32 = 0x8DCC_66AD; // Stand Cellphone Camera Overhead
pub const PHOTO: u32 = 0x7A36_875A; // Stand Camera Take Photo (male)
pub const BINOCULARS: u32 = 0x9DFF_1839; // Binoculars (male)
pub const CHEER: u32 = 0x739E_C644;
pub const ARMS_CROSSED: [u32; 3] = [0x03F4_C5C7, 0x2409_64F6, 0xD80F_2705];
pub const STRESSED: u32 = 0x151C_CB19;

pub fn scenario_name(h: u32) -> &'static str {
    match h {
        FILM => "filming",
        FILM_HIGH => "filming overhead",
        PHOTO => "photo",
        BINOCULARS => "binoculars",
        CHEER => "cheering",
        STRESSED => "stressed",
        _ if ARMS_CROSSED.contains(&h) => "arms crossed",
        _ => "scenario",
    }
}

/// Further than this the drone is not seen or heard at all.
pub const RANGE: f64 = 25.0;
/// Closer than this anyone runs: it nearly hit them.
const PANIC: f64 = 1.8;
/// How many may be busy with the drone at once.
pub const MOST_BUSY: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Idle,
    Facing { since: f64 },
    Acting { until: f64 },
    Rest { until: f64 },
    Fled { at: f64 },
}

#[derive(Clone, Debug)]
pub struct Person {
    pub temper: Temper,
    pub male: bool,
    pub attention: f64,
    pub pressure: f64,
    /// What the game says they are doing now (fleeing, in a scenario), for the labels.
    pub doing: &'static str,
    /// The last thing they were told, for the labels.
    pub told: Option<Act>,
    stage: Stage,
    roll: u64,
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// The same person always gets the same temper.
pub fn temper(id: Id) -> Temper {
    match mix(id[0] ^ id[1].rotate_left(17)) % 100 {
        0..35 => Temper::Calm,
        35..65 => Temper::Curious,
        65..85 => Temper::Grumpy,
        _ => Temper::Timid,
    }
}

impl Temper {
    /// Attention to notice the drone, and pressure to run from it.
    fn limits(self) -> (f64, f64) {
        match self {
            Temper::Calm => (2.5, 12.0),
            Temper::Curious => (0.8, 9.0),
            Temper::Grumpy => (1.2, 6.0),
            Temper::Timid => (0.6, 3.0),
        }
    }
}

impl Person {
    pub fn new(id: Id, male: bool) -> Self {
        Self { temper: temper(id), male, attention: 0.0, pressure: 0.0, doing: "", told: None, stage: Stage::Idle, roll: mix(id[0].wrapping_add(id[1])) | 1 }
    }
    fn chance(&mut self) -> u64 {
        self.roll ^= self.roll << 13;
        self.roll ^= self.roll >> 7;
        self.roll ^= self.roll << 17;
        self.roll % 100
    }
    /// For the label over their head: temper, how much they noticed and how close they are to
    /// running (0..100 % each), and what they were told.
    pub fn label(&self) -> String {
        let (notice, run) = self.temper.limits();
        let seen = (self.attention / notice * 100.0).min(100.0);
        let fear = (self.pressure / run * 100.0).min(100.0);
        let told = match (self.stage, self.told) {
            (Stage::Fled { .. }, Some(Act::Flee(true))) => "SPRINTING away",
            (Stage::Fled { .. }, _) => "walked away",
            (Stage::Facing { .. }, _) => "looking",
            (Stage::Acting { .. }, Some(Act::Cower(_))) => "cowering",
            (Stage::Acting { .. }, Some(Act::Scenario(h, _))) => scenario_name(h),
            (Stage::Acting { .. }, _) => "looked",
            (Stage::Rest { .. }, _) => "done",
            (Stage::Idle, _) => "",
        };
        let mut s = format!("{:?}  seen {seen:.0}%  fear {fear:.0}%", self.temper);
        if !told.is_empty() { s += "  "; s += told; }
        if !self.doing.is_empty() { s += "  ["; s += self.doing; s += "]"; }
        s
    }
    /// The label's colour: grey calm, white noticed, yellow scared, red ran.
    pub fn colour(&self) -> [f32; 4] {
        let (notice, run) = self.temper.limits();
        if matches!(self.stage, Stage::Fled { .. }) { [1.0, 0.35, 0.3, 1.0] }
        else if self.pressure > run * 0.5 { [1.0, 0.8, 0.25, 1.0] }
        else if self.attention >= notice || self.busy() { [0.95, 0.96, 0.98, 1.0] }
        else { [0.65, 0.69, 0.75, 0.85] }
    }

    /// Busy with the drone: looking at it or reacting.
    pub fn busy(&self) -> bool { matches!(self.stage, Stage::Facing { .. } | Stage::Acting { .. }) }

    /// Another look at the drone, `away` metres off, `seen` when nothing is in between, going `speed`
    /// m/s; `now` and `dt` in seconds, `keen` the setting (0 never, 1 normal, 2 a lot). `start`: may begin
    /// to react (not too many at once).
    pub fn update(&mut self, now: f64, dt: f64, away: f64, seen: bool, speed: f64, keen: f64, start: bool) -> Option<Act> {
        if keen <= 0.0 { return None; }
        let heard = away < 6.0;
        let near = (seen || heard) && away < RANGE;
        let gain = if near { (1.0 - away / RANGE).powf(1.5) * 3.0 * keen } else { 0.0 };
        self.attention = (self.attention + (gain - 0.5) * dt).clamp(0.0, 6.0);
        const CLOSE: f64 = 7.0;
        let push = if near && away < CLOSE {
            let rushing = if speed > 10.0 { 1.5 } else { 0.0 };
            ((CLOSE - away) / CLOSE * 2.5 + rushing) * keen
        } else {
            0.0
        };
        self.pressure = (self.pressure + (push - 0.6) * dt).clamp(0.0, 20.0);
        let (notice, run) = self.temper.limits();
        let panic = seen && away < PANIC;

        match self.stage {
            Stage::Fled { at } => {
                // still being followed: run again
                if (self.pressure >= run || panic) && now - at > 8.0 {
                    self.pressure = 0.0;
                    self.stage = Stage::Fled { at: now };
                    return Some(self.flee(panic, true));
                }
                if now - at > 40.0 && self.attention < notice { self.stage = Stage::Rest { until: now + 20.0 }; }
                None
            }
            _ if panic || self.pressure >= run => {
                self.pressure = 0.0;
                self.stage = Stage::Fled { at: now };
                Some(self.flee(panic, false))
            }
            Stage::Idle => {
                if start && self.attention >= notice && away < RANGE {
                    self.stage = Stage::Facing { since: now };
                    return Some(Act::Face);
                }
                None
            }
            Stage::Facing { since } => {
                if now - since < 1.6 { return None; }
                let act = self.pick();
                let length = match act { Some(Act::Scenario(_, s) | Act::Cower(s)) => f64::from(s), _ => 4.0 };
                self.stage = Stage::Acting { until: now + length };
                act
            }
            Stage::Acting { until } => {
                if now > until { self.stage = Stage::Rest { until: now + 15.0 }; }
                None
            }
            Stage::Rest { until } => {
                if now > until {
                    self.stage = Stage::Idle;
                    self.attention *= 0.5;
                }
                None
            }
        }
    }

    /// Whether they sprint away or only walk off: most walk; the timid, ones nearly hit, and ones
    /// chased again are likelier to sprint.
    fn flee(&mut self, panic: bool, again: bool) -> Act {
        let mut odds = match self.temper { Temper::Calm => 15, Temper::Curious => 25, Temper::Grumpy => 20, Temper::Timid => 65 };
        if panic { odds += 40; }
        if again { odds += 30; }
        Act::Flee(self.chance() < odds.min(95))
    }

    /// What this one does on seeing it; None: only looked.
    fn pick(&mut self) -> Option<Act> {
        let r = self.chance();
        let male = self.male;
        Some(match self.temper {
            Temper::Calm => match r {
                0..60 => return None,
                60..85 => Act::Scenario(ARMS_CROSSED[(r % 3) as usize], 8),
                _ => Act::Scenario(FILM, 8),
            },
            Temper::Curious => match r {
                0..35 => Act::Scenario(FILM, 12),
                35..55 => Act::Scenario(FILM_HIGH, 10),
                55..70 => Act::Scenario(if male { PHOTO } else { FILM }, 8),
                70..80 => Act::Scenario(if male { BINOCULARS } else { FILM_HIGH }, 10),
                _ => Act::Scenario(CHEER, 6),
            },
            Temper::Grumpy => match r {
                0..60 => Act::Scenario(ARMS_CROSSED[(r % 3) as usize], 9),
                _ => Act::Scenario(STRESSED, 8),
            },
            Temper::Timid => match r {
                0..70 => Act::Cower(5),
                _ => Act::Scenario(STRESSED, 6),
            },
        })
    }
}

/// Everyone the drone has been near lately.
#[derive(Default)]
pub struct Crowd {
    pub people: HashMap<Id, Person>,
    /// Ones found not to be for us (players, mission characters, animals), not asked again.
    pub not: HashMap<Id, f64>,
    pub scanned: f64,
    pub said: f64,
    /// Whether fleeing from a place works in this game, once seen; else they flee from the player.
    pub flee_from_place: Option<bool>,
    /// People told to flee from a place, to see if they did.
    pub check_flee: Vec<(Id, f64)>,
    /// Commands sent, to log once whether the game went along: who, what, when.
    pub check: Vec<(Id, Act, f64)>,
    /// Told the game obeyed / did not, per kind of command (flee, scenario, cower, sprint), for the log.
    pub obeyed: [(u32, u32); 4],
    /// Told to sprint away: who, since when, how far along (see `sprint` in lib.rs).
    pub sprint: Vec<(Id, f64, u8)>,
}
impl Crowd {
    pub fn busy(&self) -> usize { self.people.values().filter(|p| p.busy()).count() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(p: &mut Person, seconds: f64, away: f64, seen: bool) -> Vec<Act> {
        let mut acts = Vec::new();
        let _ = p.label();
        let mut t = 0.0;
        while t < seconds {
            t += 0.25;
            if let Some(a) = p.update(t, 0.25, away, seen, 3.0, 1.0, true) { acts.push(a); }
        }
        acts
    }
    fn one(t: Temper) -> Person {
        (0..1000u64).map(|i| Person::new([i, 7], i % 2 == 0)).find(|p| p.temper == t).expect("every temper is given out")
    }

    #[test]
    fn tempers_are_spread_and_stay_the_same() {
        let mut n = [0; 4];
        for i in 0..2000u64 {
            let t = temper([i * 977, i]);
            assert_eq!(t, temper([i * 977, i]));
            n[t as usize] += 1;
        }
        assert!(n.iter().all(|&c| c > 150), "{n:?}");
    }
    #[test]
    fn a_drone_far_away_or_out_of_sight_goes_unnoticed() {
        for t in [Temper::Calm, Temper::Curious, Temper::Grumpy, Temper::Timid] {
            assert!(run(&mut one(t), 30.0, 30.0, true).is_empty(), "{t:?} far");
            assert!(run(&mut one(t), 30.0, 15.0, false).is_empty(), "{t:?} behind a wall");
        }
    }
    #[test]
    fn the_curious_look_then_do_something_and_do_not_run_from_a_drone_at_a_distance() {
        let acts = run(&mut one(Temper::Curious), 20.0, 10.0, true);
        assert_eq!(acts.first(), Some(&Act::Face));
        assert!(acts.iter().all(|a| !matches!(a, Act::Flee(_))), "{acts:?}");
    }
    #[test]
    fn following_someone_makes_them_run_the_timid_first() {
        let timid = run(&mut one(Temper::Timid), 30.0, 3.0, true);
        let calm = run(&mut one(Temper::Calm), 30.0, 3.0, true);
        let when = |acts: &[Act]| acts.iter().position(|a| matches!(a, Act::Flee(_)));
        assert!(when(&timid).is_some() && when(&calm).is_some(), "{timid:?} {calm:?}");
        let mut t = one(Temper::Timid);
        let mut c = one(Temper::Calm);
        let first = |p: &mut Person| (1..200).find(|i| p.update(f64::from(*i) * 0.25, 0.25, 3.0, true, 3.0, 1.0, true) .is_some_and(|a| matches!(a, Act::Flee(_))));
        assert!(first(&mut t) < first(&mut c));
    }
    #[test]
    fn anyone_runs_from_a_drone_right_at_them_and_none_react_when_it_is_off() {
        let mut p = one(Temper::Calm);
        assert!(matches!(p.update(0.25, 0.25, 1.0, true, 2.0, 1.0, true), Some(Act::Flee(_))));
        let mut q = one(Temper::Timid);
        assert!((1..100).all(|i| q.update(f64::from(i), 0.25, 1.0, true, 2.0, 0.0, true).is_none()), "the setting at 0");
    }
    #[test]
    fn some_sprint_away_and_most_walk() {
        let mut fast = [0; 2];
        for i in 0..400u64 {
            let mut p = Person::new([i * 31, 9], true);
            let t = p.temper;
            if let Act::Flee(sprint) = p.flee(false, false) && sprint { fast[usize::from(t == Temper::Timid)] += 1; }
        }
        assert!(fast[0] > 10 && fast[1] > 10, "{fast:?}");
        let mut p = one(Temper::Calm);
        let n = (0..100).filter(|_| p.flee(false, false) == Act::Flee(true)).count();
        assert!((5..40).contains(&n), "{n}");
    }
    #[test]
    fn no_new_reactions_when_too_many_are_busy() {
        let mut p = one(Temper::Curious);
        for i in 1..80 { assert_eq!(p.update(f64::from(i) * 0.25, 0.25, 10.0, true, 2.0, 1.0, false), None); }
    }
}
