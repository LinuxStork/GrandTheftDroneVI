//! The drone's flight, without the game. Body axes: x right, y forward, z up. Metres, seconds, radians.
pub type V = [f64; 3];
pub fn add(a: V, b: V) -> V { std::array::from_fn(|i| a[i] + b[i]) }
pub fn mul(a: V, k: f64) -> V { a.map(|v| v * k) }
pub fn dot(a: V, b: V) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
pub fn len(a: V) -> f64 { dot(a, a).sqrt() }

/// w, x, y, z
pub type Q = [f64; 4];
pub fn qmul(a: Q, b: Q) -> Q {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}
pub fn turn(v: V) -> Q {
    let a = len(v);
    if a < 1e-12 { return [1.0, 0.0, 0.0, 0.0]; }
    let k = (a / 2.0).sin() / a;
    [(a / 2.0).cos(), v[0] * k, v[1] * k, v[2] * k]
}
/// The body axes in the world: right, forward, up.
pub fn axes(q: Q) -> [V; 3] {
    let [w, x, y, z] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + w * z), 2.0 * (x * z - w * y)],
        [2.0 * (x * y - w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + w * x)],
        [2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y)],
    ]
}
/// The game's camera angles (pitch, roll, yaw; order 2: yaw, then pitch, then roll) of axes.
pub fn angles([r, f, u]: [V; 3]) -> V {
    let flat = (f[0] * f[0] + f[1] * f[1]).sqrt();
    let pitch = f[2].atan2(flat);
    if flat < 1e-6 { return [pitch, 0.0, r[1].atan2(r[0])]; }
    [pitch, (-r[2]).atan2(u[2]), (-f[0]).atan2(f[1])]
}
/// Betaflight's "actual" rates: stick -1..1 to rad/s.
pub fn rate(x: f64, centre: f64, max: f64, expo: f64) -> f64 {
    let curve = x.abs() * (x.powi(5) * expo + x * (1.0 - expo));
    (x * centre + (max - centre).max(0.0) * curve).to_radians()
}

#[derive(Clone, Copy)]
pub struct Tune {
    /// Roll, pitch, yaw: centre rate, max rate (degrees per second), expo.
    pub rates: [[f64; 3]; 3],
    pub power: f64,
    pub drag: f64,
    /// Compared with the real one.
    pub gravity: f64,
    /// How the air around it moves, and how hard gusts turn it (radians per second).
    pub wind: V,
    pub shake: V,
    /// Seconds for its turning and its motors to catch up with the sticks (props' inertia), and how
    /// much of the rates it can reach (a heavy one cannot flip as fast).
    pub spin_lag: f64,
    pub motor_lag: f64,
    pub rate_scale: f64,
}

/// A kind of drone, with numbers like a real one's.
pub struct Frame {
    pub name: &'static str,
    pub about: &'static str,
    /// For the menu: weight with battery, props, battery cells.
    pub grams: u32,
    pub props: &'static str,
    pub cells: u32,
    /// Thrust over weight, and drag for its size and weight (the wind pushes a light one more).
    pub power: f64,
    pub drag: f64,
    pub spin_lag: f64,
    pub motor_lag: f64,
    pub rate_scale: f64,
    /// Metres from its middle to its edge, and the hit (m/s) that wrecks it.
    pub radius: f64,
    pub crash: f64,
    /// Motor pitch compared with a 5 inch's.
    pub pitch: f64,
    /// It carries a bomb that goes off when it crashes.
    pub bomb: bool,
}
pub const FRAMES: [Frame; 3] = [
    Frame {
        name: "Micro whoop", about: "65 mm, 1S. Ducted, slow and floaty; bounces off walls. Wind throws it around.",
        grams: 25, props: "31 mm", cells: 1, power: 3.2, drag: 15.5, spin_lag: 0.02, motor_lag: 0.025, rate_scale: 1.0,
        radius: 0.045, crash: 14.0, pitch: 1.9, bomb: false,
    },
    Frame {
        name: "5 inch 6S", about: "Freestyle beast: 9.5 to 1 thrust, punchy, 170 km/h flat out.",
        grams: 650, props: "5.1 inch", cells: 6, power: 9.5, drag: 2.05, spin_lag: 0.025, motor_lag: 0.035, rate_scale: 1.0,
        radius: 0.12, crash: 7.0, pitch: 1.0, bomb: false,
    },
    Frame {
        name: "10 inch bomber", about: "Heavy lifter with a bomb: slow to turn, keeps its momentum. A crash sets it off.",
        grams: 3200, props: "10 inch", cells: 6, power: 3.0, drag: 1.95, spin_lag: 0.09, motor_lag: 0.11, rate_scale: 0.55,
        radius: 0.28, crash: 4.0, pitch: 0.38, bomb: true,
    },
];

/// The wind at `t` seconds for the weather's speed (m/s) and rain (0..1): it wanders around the
/// direction `from`, and gusts, more so in rain. Also how it shakes the drone.
pub fn wind(t: f64, from: f64, speed: f64, rain: f64) -> (V, V) {
    let rough = 0.35 + 0.35 * rain;
    let gust = 1.0 + rough * (0.5 * (0.9 * t).sin() + 0.3 * (2.3 * t + 1.0).sin() + 0.2 * (5.1 * t + 2.0).sin());
    let way = from + 0.35 * (0.05 * t).sin() + 0.15 * (0.21 * t).sin();
    let v = speed * gust;
    let k = 0.03 * speed * (1.0 + rain);
    (
        [v * way.cos(), v * way.sin(), speed * 0.25 * rough * (1.3 * t + 0.5).sin() - rain],
        [k * (11.0 * t).sin(), k * (13.0 * t + 1.0).sin(), 0.5 * k * (7.0 * t + 2.0).sin()],
    )
}
/// Right, forward (nose down), yaw right: -1..1. Throttle 0..1.
#[derive(Clone, Copy, Default)]
pub struct Input { pub roll: f64, pub pitch: f64, pub yaw: f64, pub throttle: f64 }

pub struct Drone { pub pos: V, pub vel: V, pub q: Q, pub spin: V, pub thrust: f64,
    /// How hard the motors are turning it, -1..1 on each body axis.
    pub effort: V }
impl Drone {
    pub fn at(pos: V, yaw: f64) -> Self {
        Self { pos, vel: [0.0; 3], q: turn([0.0, 0.0, yaw]), spin: [0.0; 3], thrust: 0.0, effort: [0.0; 3] }
    }
    pub fn yaw(&self) -> f64 { angles(axes(self.q))[2] }
    pub fn step(&mut self, i: Input, armed: bool, t: Tune, time: f64) {
        let g = 9.81 * t.gravity;
        let n = (time / 0.001).ceil().max(1.0) as u32;
        let dt = time / f64::from(n);
        let want = if armed {
            let r = |x: f64, k: usize| rate(x, t.rates[k][0], t.rates[k][1], t.rates[k][2]) * t.rate_scale;
            add([-r(i.pitch, 1), r(i.roll, 0), -r(i.yaw, 2)], t.shake)
        } else { [0.0; 3] };
        // idle thrust keeps full control at zero throttle, as air mode does
        let push = if armed { g * t.power * (0.005 + 0.995 * i.throttle.clamp(0.0, 1.0).powf(1.5)) } else { 0.0 };
        for _ in 0..n {
            let quick = (dt / if armed { t.spin_lag } else { 0.6 }).min(1.0);
            self.effort = std::array::from_fn(|k| if armed { ((want[k] - self.spin[k]) / 4.0).clamp(-1.0, 1.0) } else { 0.0 });
            self.spin = std::array::from_fn(|k| self.spin[k] + (want[k] - self.spin[k]) * quick);
            self.thrust += (push - self.thrust) * (dt / t.motor_lag).min(1.0);
            self.q = qmul(self.q, turn(mul(self.spin, dt)));
            let size = self.q.iter().map(|v| v * v).sum::<f64>().sqrt();
            self.q = self.q.map(|v| v / size);
            let ax = axes(self.q);
            let mut a = mul(ax[2], self.thrust);
            a[2] -= g;
            let through_air = add(self.vel, mul(t.wind, -1.0));
            for (axis, k) in ax.iter().zip([0.028, 0.028, 0.02]) {
                let v = dot(through_air, *axis);
                a = add(a, mul(*axis, -t.drag * (k * v * v.abs() + 0.03 * v)));
            }
            self.vel = add(self.vel, mul(a, dt));
            self.pos = add(self.pos, mul(self.vel, dt));
        }
    }
    /// Meets a surface: returns the speed it hit with, and slides or bounces off.
    pub fn hit(&mut self, at: V, normal: V, radius: f64) -> f64 {
        let into = -dot(self.vel, normal);
        self.pos = add(at, mul(normal, radius));
        if into > 0.0 {
            let along = add(self.vel, mul(normal, into));
            let back = if into > 1.0 { into * 0.3 } else { 0.0 };
            self.vel = add(mul(along, 0.8), mul(normal, back));
        }
        into.max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: Tune = Tune { rates: [[70.0, 670.0, 0.0]; 3], power: 7.0, drag: 1.0, gravity: 1.0, wind: [0.0; 3], shake: [0.0; 3],
        spin_lag: 0.025, motor_lag: 0.04, rate_scale: 1.0 };
    fn tune(f: &Frame) -> Tune { Tune { power: f.power, drag: f.drag, spin_lag: f.spin_lag, motor_lag: f.motor_lag, rate_scale: f.rate_scale, ..T } }
    /// Flat out level: the speed it settles at, tilted just enough to hold its height.
    fn top_speed(f: &Frame) -> f64 {
        let t = tune(f);
        let tilt = (1.0 / f.power).acos();
        let mut d = Drone::at([0.0; 3], 0.0);
        d.q = turn([-tilt, 0.0, 0.0]);
        for _ in 0..3000 {
            let mut i = Input { throttle: 1.0, ..Default::default() };
            i.pitch = 0.0;
            d.step(i, true, Tune { rates: [[0.0; 3]; 3], ..t }, 0.01);
            d.vel[2] = 0.0;
            d.pos[2] = 0.0;
        }
        len(d.vel)
    }
    #[test]
    fn the_drones_are_like_real_ones() {
        let speeds: Vec<f64> = FRAMES.iter().map(top_speed).collect();
        println!("top speeds, km/h: {:?}", speeds.iter().map(|v| (v * 3.6).round()).collect::<Vec<_>>());
        assert!((25.0..55.0).contains(&(speeds[0] * 3.6)), "whoop {speeds:?}");
        assert!((140.0..200.0).contains(&(speeds[1] * 3.6)), "5 inch {speeds:?}");
        assert!((70.0..130.0).contains(&(speeds[2] * 3.6)), "10 inch {speeds:?}");
        // the wind blows the light one along fastest
        let blown = |f: &Frame| {
            let mut d = Drone::at([0.0; 3], 0.0);
            for _ in 0..100 { d.step(Input::default(), true, Tune { wind: [10.0, 0.0, 0.0], ..tune(f) }, 0.01); }
            d.vel[0]
        };
        assert!(blown(&FRAMES[0]) > 2.0 * blown(&FRAMES[1]) && blown(&FRAMES[1]) > blown(&FRAMES[2]) * 0.9);
        // the heavy one turns slowest
        let roll = |f: &Frame| {
            let mut d = Drone::at([0.0; 3], 0.0);
            for _ in 0..10 { d.step(Input { roll: 1.0, throttle: 0.3, ..Default::default() }, true, tune(f), 0.01); }
            d.spin[1]
        };
        assert!(roll(&FRAMES[2]) < roll(&FRAMES[1]) * 0.5);
    }
    fn fly(i: Input, armed: bool, s: f64) -> Drone {
        let mut d = Drone::at([0.0; 3], 0.0);
        for _ in 0..(s * 100.0) as u32 { d.step(i, armed, T, 0.01); }
        d
    }
    #[test]
    fn sticks_turn_it_the_right_way() {
        let r = axes(fly(Input { roll: 0.3, ..Default::default() }, true, 0.5).q);
        assert!(r[2][0] > 0.1, "roll right leans the top right");
        let p = axes(fly(Input { pitch: 0.3, ..Default::default() }, true, 0.5).q);
        assert!(p[1][2] < -0.1 && p[2][1] > 0.1, "stick forward drops the nose");
        let y = axes(fly(Input { yaw: 0.3, ..Default::default() }, true, 0.5).q);
        assert!(y[1][0] > 0.1, "yaw right turns the nose right");
    }
    #[test]
    fn it_falls_climbs_and_has_a_top_speed() {
        let d = fly(Input::default(), false, 20.0);
        assert!((-23.0..-19.0).contains(&d.vel[2]), "{:?}", d.vel);
        assert!(fly(Input { throttle: 1.0, ..Default::default() }, true, 1.0).vel[2] > 15.0);
        let hover = (1.0f64 / 7.0 - 0.005).powf(1.0 / 1.5) / 0.995f64.powf(1.0 / 1.5);
        assert!(fly(Input { throttle: hover, ..Default::default() }, true, 3.0).vel[2].abs() < 0.5);
    }
    #[test]
    fn zero_throttle_falls_almost_freely_and_gravity_speeds_it_up() {
        let fall = |gravity| {
            let mut d = Drone::at([0.0; 3], 0.0);
            for _ in 0..100 { d.step(Input::default(), true, Tune { gravity, ..T }, 0.01); }
            d.vel[2]
        };
        assert!((-9.7..-8.0).contains(&fall(1.0)), "{}", fall(1.0));
        assert!(fall(1.5) < fall(1.0) - 2.5);
    }
    #[test]
    fn wind_carries_it_along_and_calm_air_does_nothing() {
        assert_eq!(wind(12.0, 1.0, 0.0, 0.0), ([0.0; 3], [0.0; 3]));
        let push = |x: f64| {
            let mut d = Drone::at([0.0; 3], 0.0);
            for _ in 0..200 { d.step(Input::default(), true, Tune { wind: [x, 0.0, 0.0], ..T }, 0.01); }
            d.vel[0]
        };
        assert!(push(12.0) > 2.0 && push(12.0) < 12.0 && push(4.0) < push(12.0), "{} {}", push(4.0), push(12.0));
        for t in 0..500 { assert!(len(wind(f64::from(t) * 0.37, 2.0, 12.0, 1.0).0) < 24.0); }
    }
    #[test]
    fn camera_angles_rebuild_the_same_view() {
        for (a, b, c) in [(0.3, -0.7, 2.0), (-1.2, 2.5, -2.9), (1.5, 0.1, 0.4), (0.0, 3.1, 0.0)] {
            let q = qmul(qmul(turn([0.0, 0.0, c]), turn([a, 0.0, 0.0])), turn([0.0, b, 0.0]));
            let [p, r, y] = angles(axes(q));
            let again = axes(qmul(qmul(turn([0.0, 0.0, y]), turn([p, 0.0, 0.0])), turn([0.0, r, 0.0])));
            for (v, w) in axes(q).iter().flatten().zip(again.iter().flatten()) {
                assert!((v - w).abs() < 1e-6, "{a} {b} {c}");
            }
        }
    }
    #[test]
    fn full_stick_is_the_max_rate_and_ground_stops_a_fall() {
        assert!((rate(1.0, 70.0, 670.0, 0.5).to_degrees() - 670.0).abs() < 1e-9);
        assert!((rate(-1.0, 70.0, 670.0, 0.5).to_degrees() + 670.0).abs() < 1e-9);
        let mut d = Drone::at([0.0, 0.0, 0.05], 0.0);
        d.vel = [2.0, 0.0, -0.5];
        assert_eq!(d.hit([0.0; 3], [0.0, 0.0, 1.0], 0.12), 0.5);
        assert!(d.vel[2] == 0.0 && d.vel[0] < 2.0 && d.pos[2] == 0.12);
    }
}
