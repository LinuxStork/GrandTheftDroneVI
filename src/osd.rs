//! The on-screen display and its editor. Nothing here knows the mod loader: whoever uses it draws
//! through `Canvas`, passes `Key`s, fills in `Show` once a frame and keeps `save`'s text somewhere.
pub type Colour = [f32; 4];
pub const WHITE: Colour = [0.95, 0.96, 0.98, 0.95];
pub const GREY: Colour = [0.65, 0.69, 0.75, 1.0];
pub const BLUE: Colour = [0.35, 0.72, 1.0, 1.0];
pub const RED: Colour = [1.0, 0.35, 0.3, 1.0];
pub const GREEN: Colour = [0.4, 0.95, 0.55, 1.0];
pub const PANEL: Colour = [0.04, 0.05, 0.07, 0.88];

/// Pixels, from the top left. Text starts at its top left corner.
pub trait Canvas {
    fn size(&self) -> (f32, f32);
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, colour: Colour, round: f32);
    fn line(&self, a: (f32, f32), b: (f32, f32), colour: Colour, thick: f32);
    fn text(&self, x: f32, y: f32, text: &str, size: f32, colour: Colour);
    fn measure(&self, text: &str, size: f32) -> (f32, f32);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key { Up, Down, Left, Right, Select, Toggle, Default, Leave }

/// What there is to show. Angles in radians, the rest in metres and seconds.
#[derive(Clone, Copy, Default)]
pub struct Show {
    pub speed: f64,
    pub height: f64,
    pub climb: f64,
    /// 0..1, then yaw, roll and pitch sticks, -1..1.
    pub throttle: f64,
    pub yaw_stick: f64,
    pub roll_stick: f64,
    pub pitch_stick: f64,
    pub status: Status,
    pub game_drone: bool,
    /// Nose up, right side down, and turned left from north.
    pub pitch: f64,
    pub roll: f64,
    pub yaw: f64,
    /// To the right and ahead of the nose: where the wind blows to, and the launch spot.
    pub wind: (f64, f64),
    pub home: (f64, f64),
    pub time: f64,
    pub trip: f64,
    pub top_speed: f64,
    pub g: f64,
}
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Status { NoRadio, Crashed, Armed, #[default] Disarmed }

impl Show {
    /// Something to look at while arranging it on the ground.
    pub fn example() -> Self {
        Self {
            speed: 23.0, height: 42.0, climb: 3.2, throttle: 0.45, yaw_stick: -0.2, roll_stick: 0.3, pitch_stick: 0.5,
            status: Status::Armed, game_drone: false, pitch: -0.15, roll: 0.25, yaw: -0.8, wind: (4.0, 3.0), home: (-90.0, 120.0),
            time: 83.0, trip: 1240.0, top_speed: 38.0, g: 1.6,
        }
    }
}

/// Key in the file, name, where its middle goes (parts of the screen), and whether it starts on.
const ITEMS: [(&str, &str, f32, f32, bool); 17] = [
    ("crosshair", "Crosshair", 0.5, 0.5, true),
    ("horizon", "Artificial horizon", 0.5, 0.5, false),
    ("status", "Armed / disarmed", 0.5, 0.835, true),
    ("throttle", "Throttle", 0.5, 0.80, true),
    ("sticks", "Stick positions", 0.5, 0.926, true),
    ("speed", "Speed", 0.344, 0.87, true),
    ("height", "Height", 0.656, 0.87, true),
    ("climb", "Climb rate", 0.72, 0.87, false),
    ("home", "Home arrow", 0.5, 0.11, true),
    ("home_distance", "Home distance", 0.5, 0.155, true),
    ("heading", "Heading", 0.5, 0.05, false),
    ("time", "Flight time", 0.40, 0.155, true),
    ("trip", "Distance flown", 0.40, 0.11, false),
    ("top_speed", "Top speed", 0.60, 0.11, false),
    ("g", "G-force", 0.60, 0.155, false),
    ("angles", "Pitch and roll", 0.28, 0.87, false),
    ("wind", "Wind", 0.656, 0.80, true),
];
/// One press moves an element by this part of the screen's height; fast presses by more.
const STEP: f32 = 0.005;
const FAST: f32 = 0.035;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Place { on: bool, x: f32, y: f32 }

pub struct Osd { places: [Place; ITEMS.len()], row: usize, moving: Option<Place> }

impl Default for Osd {
    fn default() -> Self { Self { places: std::array::from_fn(Self::start), row: 0, moving: None } }
}

impl Osd {
    fn start(i: usize) -> Place { Place { on: ITEMS[i].4, x: ITEMS[i].2, y: ITEMS[i].3 } }

    /// Lines of "key on x y". Unknown or broken ones are passed over.
    pub fn load(text: &str) -> Self {
        let mut osd = Self::default();
        for line in text.lines() {
            let w: Vec<&str> = line.split_whitespace().collect();
            let [key, on, x, y] = w[..] else { continue };
            let (Some(i), Ok(x), Ok(y)) = (ITEMS.iter().position(|t| t.0 == key), x.parse::<f32>(), y.parse::<f32>()) else { continue };
            if x.is_finite() && y.is_finite() { osd.places[i] = Place { on: on == "1", x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 1.0) }; }
        }
        osd
    }
    pub fn save(&self) -> String {
        ITEMS.iter().zip(&self.places).map(|(t, p)| format!("{} {} {:.4} {:.4}\n", t.0, u8::from(p.on), p.x, p.y)).collect()
    }
    pub fn moving(&self) -> bool { self.moving.is_some() }
    /// Ends a move where it is, for when the menu closes.
    pub fn settle(&mut self) { self.moving = None; }

    /// `wide`: the screen's width over its height. True: something changed that is worth saving.
    pub fn key(&mut self, key: Key, fast: bool, wide: f32) -> bool {
        let rows = ITEMS.len() + 1;
        let Some(p) = self.places.get_mut(self.row) else {
            // the last row: everything back to the start
            match key {
                Key::Up => self.row -= 1,
                Key::Down => self.row = 0,
                Key::Select | Key::Default => { self.places = Self::default().places; return true; }
                _ => {}
            }
            return false;
        };
        if let Some(before) = self.moving {
            let step = if fast { FAST } else { STEP };
            // whole steps from the middle, so that the middle is always one of them
            let go = |v: f32, by: f32, step: f32| (((v - 0.5) / step).round() * step + by * step + 0.5).clamp(0.0, 1.0);
            match key {
                Key::Up => p.y = go(p.y, -1.0, step),
                Key::Down => p.y = go(p.y, 1.0, step),
                Key::Left => p.x = go(p.x, -1.0, step / wide),
                Key::Right => p.x = go(p.x, 1.0, step / wide),
                Key::Default => (p.x, p.y) = (ITEMS[self.row].2, ITEMS[self.row].3),
                Key::Toggle => {}
                Key::Select => { self.moving = None; return true; }
                Key::Leave => { *p = before; self.moving = None; }
            }
            return false;
        }
        match key {
            Key::Up => self.row = (self.row + rows - 1) % rows,
            Key::Down => self.row += 1,
            Key::Left | Key::Right | Key::Toggle => { p.on = !p.on; return true; }
            Key::Select => { self.moving = Some(*p); p.on = true; }
            Key::Default => { *p = Self::start(self.row); return true; }
            Key::Leave => {}
        }
        false
    }

    /// The elements themselves. `edit`: the menu is open on this side, so the chosen one is marked.
    pub fn draw(&self, c: &dyn Canvas, s: &Show, edit: bool) {
        let (w, h) = c.size();
        for (i, p) in self.places.iter().enumerate() {
            if !p.on { continue; }
            let (x, y) = (p.x * w, p.y * h);
            let (hw, hh) = element(c, i, x, y, s);
            if edit && i == self.row {
                let k = scale(c);
                let (hw, hh) = (hw + 8.0 * k, hh + 6.0 * k);
                let (l, r, t, b) = (x - hw, x + hw, y - hh, y + hh);
                for (a, e) in [((l, t), (r, t)), ((r, t), (r, b)), ((r, b), (l, b)), ((l, b), (l, t))] { c.line(a, e, BLUE, 2.0 * k); }
            }
        }
        if !self.moving() { return; }
        let (k, p) = (scale(c), self.places[self.row]);
        // the middle lines light up when it is on them
        if (p.x - 0.5).abs() < 0.0005 { c.line((w / 2.0, 0.0), (w / 2.0, h), [0.35, 0.72, 1.0, 0.5], k); }
        if (p.y - 0.5).abs() < 0.0005 { c.line((0.0, h / 2.0), (w, h / 2.0), [0.35, 0.72, 1.0, 0.5], k); }
        let help = format!("Moving {}:  arrows or WASD, Shift = faster, Enter = done, Esc = cancel", ITEMS[self.row].1);
        let (tw, th) = c.measure(&help, 0.9 * k);
        // out of the way of what is being moved
        let y = if p.y > 0.5 { h * 0.25 } else { h * 0.70 };
        c.rect((w - tw) / 2.0 - 16.0 * k, y - 8.0 * k, tw + 32.0 * k, th + 16.0 * k, PANEL, 8.0 * k);
        c.text((w - tw) / 2.0, y, &help, 0.9 * k, WHITE);
    }

    /// The list with its check boxes, on the right. `active`: the keys go here.
    pub fn panel(&self, c: &dyn Canvas, active: bool) {
        let ((w, _), k) = (c.size(), scale(c));
        let (wide, line) = (340.0 * k, 29.0 * k);
        let (x, y) = (w - wide - 40.0 * k, 90.0 * k);
        let foot = 60.0 * k + line * (ITEMS.len() + 1) as f32;
        c.rect(x, y, wide, foot + 66.0 * k, PANEL, 10.0 * k);
        c.text(x + 18.0 * k, y + 14.0 * k, "OSD", 1.2 * k, if active { WHITE } else { GREY });
        for r in 0..=ITEMS.len() {
            let top = y + 52.0 * k + line * r as f32;
            let chosen = active && r == self.row;
            if chosen { c.rect(x + 8.0 * k, top - 3.0 * k, wide - 16.0 * k, line - 2.0 * k, [0.35, 0.72, 1.0, 0.22], 5.0 * k); }
            let Some(p) = self.places.get(r) else {
                c.text(x + 18.0 * k, top, "Reset everything", 0.95 * k, if chosen { WHITE } else { GREY });
                continue;
            };
            let (bx, by, b) = (x + 18.0 * k, top + 1.0 * k, 17.0 * k);
            c.rect(bx, by, b, b, if p.on { BLUE } else { [0.35, 0.38, 0.43, 1.0] }, 4.0 * k);
            if p.on {
                let at = |u: f32, v: f32| (bx + b * u, by + b * v);
                c.line(at(0.22, 0.52), at(0.42, 0.74), WHITE, 2.5 * k);
                c.line(at(0.42, 0.74), at(0.80, 0.26), WHITE, 2.5 * k);
            } else {
                c.rect(bx + 2.0 * k, by + 2.0 * k, b - 4.0 * k, b - 4.0 * k, [0.04, 0.05, 0.07, 1.0], 3.0 * k);
            }
            c.text(bx + b + 12.0 * k, top, ITEMS[r].1, 0.95 * k, if chosen || p.on { WHITE } else { GREY });
        }
        let lines = if active { ["Space = on / off,  Enter = move it", "Backspace = default,  Tab = controls"] } else { ["Tab = edit these", ""] };
        for (i, t) in lines.iter().enumerate() { c.text(x + 18.0 * k, y + foot + (4.0 + 22.0 * i as f32) * k, t, 0.75 * k, GREY); }
    }
}

pub fn scale(c: &dyn Canvas) -> f32 { (c.size().1 / 1080.0).max(0.75) }

/// How wide text is in ViceHook's font (Segoe UI Semibold), in its em, for an older ViceHook that
/// cannot measure: near enough to right-align and centre with.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn segoe_em(text: &str) -> f32 {
    text.chars().map(|c| match c {
        ' ' => 0.274,
        'i' | 'j' | 'l' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | 'I' => 0.25,
        'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '-' | '/' | '`' => 0.36,
        'm' => 0.86,
        'w' => 0.75,
        'M' | 'W' | '%' => 0.95,
        'a'..='z' => 0.566,
        'A'..='Z' => 0.66,
        '0'..='9' => 0.57,
        '<' | '>' | '+' | '=' | '*' | '#' | '?' | '"' | '_' => 0.55,
        _ => 0.6,
    }).sum()
}

/// Text with a shadow around its middle; returns half its size.
fn label(c: &dyn Canvas, x: f32, y: f32, text: &str, size: f32, colour: Colour) -> (f32, f32) {
    let k = scale(c);
    let (w, h) = c.measure(text, size * k);
    let (l, t) = (x - w / 2.0, y - h / 2.0);
    c.text(l + 1.5 * k, t + 1.5 * k, text, size * k, [0.0, 0.0, 0.0, 0.8]);
    c.text(l, t, text, size * k, colour);
    (w / 2.0, h / 2.0)
}
/// An arrow around its middle; up on the screen is ahead.
fn arrow(c: &dyn Canvas, x: f32, y: f32, (side, ahead): (f64, f64), reach: f32, thick: f32) {
    let flat = side.hypot(ahead).max(0.01);
    let (dx, dy) = ((side / flat) as f32 * reach, (-ahead / flat) as f32 * reach);
    c.line((x - dx, y - dy), (x + dx, y + dy), WHITE, thick);
    for t in [-0.5, 0.5] { c.line((x + dx, y + dy), (x + dx * 0.3 - dy * t, y + dy * 0.3 + dx * t), WHITE, thick); }
}
fn distance(m: f64) -> String { if m < 1000.0 { format!("{m:.0} m") } else { format!("{:.2} km", m / 1000.0) } }
/// Degrees from north, clockwise, and its name.
fn heading(yaw: f64) -> (u32, &'static str) {
    let d = (-yaw.to_degrees()).rem_euclid(360.0);
    (d.round() as u32 % 360, ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][((d + 22.5) / 45.0) as usize % 8])
}

/// Draws one element with its middle at `x`, `y`; returns half its size.
fn element(c: &dyn Canvas, i: usize, x: f32, y: f32, s: &Show) -> (f32, f32) {
    let k = scale(c);
    let say = |text: &str, size: f32| label(c, x, y, text, size, WHITE);
    match ITEMS[i].0 {
        "crosshair" => {
            c.line((x - 14.0 * k, y), (x - 5.0 * k, y), WHITE, 2.0 * k);
            c.line((x + 5.0 * k, y), (x + 14.0 * k, y), WHITE, 2.0 * k);
            (14.0 * k, 4.0 * k)
        }
        "horizon" => {
            let (far, high) = (130.0 * k, 110.0 * k);
            let (sin, cos) = (s.roll.sin() as f32, s.roll.cos() as f32);
            let drop = (s.pitch as f32 * 170.0 * k).clamp(-high, high);
            // rolled right, the world leans left; nose up, it sinks
            let at = |u: f32, v: f32| (x + u * cos + v * sin, y - u * sin + v * cos);
            for side in [-1.0, 1.0] { c.line(at(side * far, drop), at(side * 35.0 * k, drop), WHITE, 2.0 * k); }
            for side in [-1.0, 1.0] { c.line((x + side * (far + 18.0 * k), y), (x + side * (far + 4.0 * k), y), GREEN, 2.5 * k); }
            (far + 18.0 * k, high)
        }
        "status" => {
            let (text, colour) = match s.status {
                Status::NoRadio => ("NO RADIO", RED),
                Status::Crashed => ("CRASHED - throttle down", RED),
                Status::Armed if s.game_drone => ("ARMED - GTA DRONE", GREEN),
                Status::Armed => ("ARMED", GREEN),
                Status::Disarmed => ("DISARMED - throttle down, arm switch on", RED),
            };
            label(c, x, y, text, 1.1, colour)
        }
        "throttle" => say(&format!("THR {:.0}%", s.throttle * 100.0), 1.1),
        "speed" => say(&format!("{:.0} km/h", s.speed * 3.6), 1.4),
        "height" => say(&format!("{:.0} m", s.height), 1.4),
        "climb" => say(&format!("{:+.1} m/s", s.climb), 1.1),
        "home" => {
            arrow(c, x, y, s.home, 20.0 * k, 3.5 * k);
            (22.0 * k, 22.0 * k)
        }
        "home_distance" => say(&format!("HOME {}", distance(s.home.0.hypot(s.home.1))), 0.95),
        "heading" => {
            let (d, name) = heading(s.yaw);
            say(&format!("{name} {d:03}"), 1.1)
        }
        "time" => say(&format!("{:02}:{:02}", s.time as u64 / 60, s.time as u64 % 60), 1.1),
        "trip" => say(&format!("TRIP {}", distance(s.trip)), 0.95),
        "top_speed" => say(&format!("TOP {:.0} km/h", s.top_speed * 3.6), 0.95),
        "g" => say(&format!("{:.1} G", s.g), 1.1),
        "angles" => say(&format!("P {:.0}  R {:.0}", s.pitch.to_degrees(), s.roll.to_degrees()), 0.95),
        "wind" => {
            arrow(c, x, y - 14.0 * k, s.wind, 15.0 * k, 2.5 * k);
            let (w, _) = label(c, x, y + 18.0 * k, &format!("WIND {:.0} m/s", s.wind.0.hypot(s.wind.1)), 0.9, WHITE);
            (w, 32.0 * k)
        }
        _ => {
            // the sticks as on a mode 2 radio: throttle and yaw left, pitch and roll right
            let size = 110.0 * k;
            let faint = [0.95, 0.96, 0.98, 0.35];
            for (mx, u, v) in [(x - size / 2.0 - 12.0 * k, s.yaw_stick, s.throttle * 2.0 - 1.0), (x + size / 2.0 + 12.0 * k, s.roll_stick, s.pitch_stick)] {
                let (reach, dot) = (size / 2.0 - 9.0 * k, 7.0 * k);
                c.rect(mx - size / 2.0, y - size / 2.0, size, size, [0.04, 0.05, 0.07, 0.6], 10.0 * k);
                c.line((mx, y - reach), (mx, y + reach), faint, k);
                c.line((mx - reach, y), (mx + reach, y), faint, k);
                c.rect(mx + u as f32 * reach - dot, y - v as f32 * reach - dot, dot * 2.0, dot * 2.0, GREEN, dot);
            }
            (size + 12.0 * k, size / 2.0)
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    #[test]
    fn vicehook_text_is_about_as_wide_as_its_font() {
        let em = segoe_em("The quick brown fox jumps over the lazy dog");
        assert!((em - 20.764).abs() < 0.2, "{em}");
    }
    use std::cell::RefCell;
    const WIDE: f32 = 16.0 / 9.0;
    #[test]
    fn an_element_is_picked_moved_and_kept() {
        let mut o = Osd::default();
        for _ in 0..5 { o.key(Key::Down, false, WIDE); }
        assert_eq!(ITEMS[o.row].0, "speed");
        assert!(!o.key(Key::Select, false, WIDE) && o.moving());
        for _ in 0..500 { o.key(Key::Right, false, WIDE); o.key(Key::Up, true, WIDE); }
        assert_eq!((o.places[5].x, o.places[5].y), (1.0, 0.0), "it stays on the screen");
        assert!(o.key(Key::Select, false, WIDE) && !o.moving());
        let again = Osd::load(&o.save());
        assert_eq!(again.places, o.places);
        o.key(Key::Select, false, WIDE);
        o.key(Key::Down, true, WIDE);
        o.key(Key::Leave, false, WIDE);
        assert_eq!(again.places, o.places, "cancelled");
    }
    #[test]
    fn the_middle_can_always_be_reached() {
        let mut o = Osd::default();
        (o.row, o.places[5].x) = (5, 0.3441);
        o.key(Key::Select, false, WIDE);
        assert!((0..200).any(|_| { o.key(Key::Right, false, WIDE); (o.places[5].x - 0.5).abs() < 1e-5 }));
    }
    #[test]
    fn boxes_and_the_reset_row_work_and_rows_wrap() {
        let mut o = Osd::default();
        assert!(o.key(Key::Toggle, false, WIDE) && !o.places[0].on);
        o.key(Key::Up, false, WIDE);
        assert_eq!(o.row, ITEMS.len());
        assert!(o.key(Key::Select, false, WIDE) && o.places == Osd::default().places && !o.moving());
        o.key(Key::Down, false, WIDE);
        assert_eq!(o.row, 0);
        o.key(Key::Up, false, WIDE);
        o.key(Key::Up, false, WIDE);
        assert_eq!(o.row, ITEMS.len() - 1);
        assert_eq!(Osd::load("speed 1 NaN 0
nonsense
other 1 0 0
sticks 0 9 0.2
").places[4], Place { on: false, x: 1.0, y: 0.2 });
    }
    #[test]
    fn headings_have_their_names() {
        assert_eq!(heading(0.0), (0, "N"));
        assert_eq!(heading(-std::f64::consts::FRAC_PI_2), (90, "E"));
        assert_eq!(heading(std::f64::consts::FRAC_PI_4), (315, "NW"));
        assert_eq!(heading(0.001).0, 0);
    }
    /// Writes what is drawn as an SVG picture, and checks the starting layout.
    pub struct Paper(RefCell<String>);
    impl Canvas for Paper {
        fn size(&self) -> (f32, f32) { (1920.0, 1080.0) }
        fn rect(&self, x: f32, y: f32, w: f32, h: f32, c: Colour, r: f32) {
            assert!(w >= 0.0 && h >= 0.0);
            *self.0.borrow_mut() += &format!("<rect x='{x}' y='{y}' width='{w}' height='{h}' rx='{r}' {}/>\n", ink("fill", c));
        }
        fn line(&self, a: (f32, f32), b: (f32, f32), c: Colour, t: f32) {
            *self.0.borrow_mut() += &format!("<line x1='{}' y1='{}' x2='{}' y2='{}' stroke-width='{t}' {}/>\n", a.0, a.1, b.0, b.1, ink("stroke", c));
        }
        fn text(&self, x: f32, y: f32, t: &str, s: f32, c: Colour) {
            *self.0.borrow_mut() += &format!("<text x='{x}' y='{}' font-family='sans-serif' font-size='{}' {}>{t}</text>\n", y + 15.0 * s, 18.0 * s, ink("fill", c));
        }
        fn measure(&self, t: &str, s: f32) -> (f32, f32) { (t.len() as f32 * 9.5 * s, 20.0 * s) }
    }
    fn ink(what: &str, c: Colour) -> String {
        let [r, g, b] = [c[0], c[1], c[2]].map(|v| (v * 255.0) as u8);
        format!("{what}='rgb({r},{g},{b})' {what}-opacity='{}'", c[3])
    }
    #[test]
    fn everything_draws_on_the_screen_without_covering_the_rest() {
        let (paper, s) = (Paper(RefCell::default()), Show::example());
        let mut boxes = Vec::new();
        for (i, t) in ITEMS.iter().enumerate() {
            let (x, y) = (t.2 * 1920.0, t.3 * 1080.0);
            let (w, h) = element(&paper, i, x, y, &s);
            assert!(x - w > 0.0 && x + w < 1920.0 && y - h > 0.0 && y + h < 1080.0, "{}", t.0);
            if i > 1 { boxes.push((t.0, x - w, x + w, y - h, y + h)); }
        }
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] { assert!(a.2 < b.1 || b.2 < a.1 || a.4 < b.3 || b.4 < a.3, "{} covers {}", a.0, b.0); }
        }
        let mut o = Osd::default();
        for p in &mut o.places { p.on = true; }
        o.row = 5;
        picture("OSD_PICTURE", |paper| {
            o.draw(paper, &s, true);
            o.panel(paper, true);
        });
    }
    /// Draws to the file named by that variable, when there is one.
    pub fn picture(name: &str, draw: impl FnOnce(&Paper)) {
        let paper = Paper(RefCell::new("<svg xmlns='http://www.w3.org/2000/svg' width='1920' height='1080'><rect width='1920' height='1080' fill='#4a6b80'/>\n".into()));
        draw(&paper);
        if let Ok(to) = std::env::var(name) { std::fs::write(to, paper.0.into_inner() + "</svg>").unwrap(); }
    }
}
