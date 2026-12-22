//! One settings file for everything a player changes, where the program running the game keeps
//! nothing for the mod (ViceHook): the keys, the numbers of the menu, the display and the controls.
//! It is written so a person can read and change it.
use crate::NUMBERS;

const HEAD: &str = "\
; Grand Theft Drone VI settings.
; The menu changes these too and writes this file again, so change it here while the game is closed.
; A line starting with ; is a note. Delete the file to start again from the defaults.
";
const KEYS: &str = "\
; Keys: F1 to F24, A to Z, 0 to 9, Num0 to Num9, Space, Enter, Tab, Insert, Delete, Home, End, PageUp,
; PageDown, Up, Down, Left, Right, Pause and the like, with Shift+, Ctrl+ or Alt+ in front. none: no key.
; Vodka keeps F5 to F10 and ViceHook ` and Insert for themselves.
";
const OSD: &str = "\
; What the display over the picture shows: name, 1 shown or 0 hidden, then where, across and down (0 to 1).
";
const CONTROLS: &str = "\
; The radio or gamepad to use (\"use\", or none: the first radio found) and each one's sticks and switches.
; Easiest to set in the menu, on the Controls page.
";
pub const MUTE: (&str, &str) = ("mute_gta", "Mute GTA's drone: in races, switches the game's drone engine off while you fly, for its sound.");

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub numbers: [f64; NUMBERS.len()],
    pub mute: bool,
    pub keys: String,
    pub osd: String,
    pub controls: String,
}
impl Default for Settings {
    fn default() -> Self { Self { numbers: NUMBERS.map(|n| n.3), mute: true, keys: String::new(), osd: String::new(), controls: String::new() } }
}

fn number(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl Settings {
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        let mut section = String::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(';') { continue; }
            if let Some(name) = trimmed.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
                continue;
            }
            let raw = |into: &mut String| { into.push_str(line.trim_end_matches('\r')); into.push('\n'); };
            match section.as_str() {
                "keys" => raw(&mut s.keys),
                "osd" => raw(&mut s.osd),
                "controls" => raw(&mut s.controls),
                "settings" => {
                    let Some((key, value)) = trimmed.split_once('=') else { continue };
                    let (key, value) = (key.trim(), value.trim());
                    if key == MUTE.0 {
                        if let Ok(v) = value.parse::<f64>() { s.mute = v > 0.5; }
                    } else if let Some(i) = NUMBERS.iter().position(|n| n.0 == key)
                        && let Ok(v) = value.parse::<f64>() && v.is_finite() {
                        s.numbers[i] = v.clamp(NUMBERS[i].4, NUMBERS[i].5);
                    }
                }
                _ => {}
            }
        }
        s
    }

    /// `keys`: what the keys section holds when nothing is saved yet.
    pub fn write(&self, keys: &str) -> String {
        let mut out = format!("{HEAD}\n[keys]\n{KEYS}");
        out += if self.keys.is_empty() { keys } else { &self.keys };
        out += "\n[settings]\n";
        for ((key, name, about, _, lo, hi, _), v) in NUMBERS.iter().zip(self.numbers) {
            let range = if crate::SWITCHES.iter().any(|i| NUMBERS[*i].0 == *key) { "1 on, 0 off".to_owned() }
                else if NUMBERS[crate::DRONE].0 == *key {
                    crate::sim::FRAMES.iter().enumerate().map(|(i, f)| format!("{i} {}", f.name)).collect::<Vec<_>>().join(", ")
                }
                else { format!("{} to {}", number(*lo), number(*hi)) };
            out += &format!("; {name}: {about} ({range})\n{key} = {}\n", number(v));
        }
        out += &format!("; {} (1 on, 0 off)\n{} = {}\n", MUTE.1, MUTE.0, u8::from(self.mute));
        out += &format!("\n[osd]\n{OSD}{}", self.osd);
        out += &format!("\n[controls]\n{CONTROLS}{}", self.controls);
        out
    }

    pub fn text(&self, name: &str) -> &str {
        match name { "keys" => &self.keys, "osd" => &self.osd, "controls" => &self.controls, _ => "" }
    }
    pub fn set_text(&mut self, name: &str, text: &str) {
        let text = text.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('[')).map(|l| format!("{l}\n")).collect();
        match name { "keys" => self.keys = text, "osd" => self.osd = text, "controls" => self.controls = text, _ => {} }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{controls::Controls, keys::Keys, osd::Osd};
    /// Makes a first settings file from PengVIn's files when asked to: SEED_SETTINGS is the file to
    /// make (never one that is there), SEED_FROM the mod's data folder of PengVIn.
    #[test]
    fn seed() {
        let (Ok(to), Ok(from)) = (std::env::var("SEED_SETTINGS"), std::env::var("SEED_FROM")) else { return };
        if std::path::Path::new(&to).exists() { return; }
        let mut s = Settings::default();
        for name in ["osd", "controls"] { s.set_text(name, &std::fs::read_to_string(format!("{from}/{name}.txt")).unwrap_or_default()); }
        std::fs::write(&to, s.write(&Keys::load("").save())).expect("the seed file");
        println!("made {to}");
    }
    #[test]
    fn the_file_is_read_back_as_it_was_written() {
        let fresh = Settings::default();
        let text = fresh.write(&Keys::load("").save());
        println!("{text}");
        let back = Settings::parse(&text);
        assert_eq!(Keys::load(&back.keys).chords, Keys::load("").chords);
        assert_eq!((back.numbers, back.mute), (fresh.numbers, fresh.mute));
        assert!(text.contains("fly = F2\nreset = Shift+F2\nmenu = F11\n") && text.contains("roll_max = 670\n") && text.contains("drag_x = 1\n"));

        let mut s = Settings::parse("[settings]\nroll_max = 900\npower_x = 99\nmute_gta = 0\ngravity = banana\n[keys]\nfly = Ctrl+J\n");
        assert_eq!((s.numbers[1], s.numbers[crate::POWER], s.mute, s.numbers[crate::GRAVITY]), (900.0, 2.0, false, 1.0));
        let osd = Osd::load("");
        s.set_text("osd", &osd.save());
        let controls = "use\tEdgeTX Radiomaster Pocket Joystick 1209:4f54\nEdgeTX Radiomaster Pocket Joystick 1209:4f54\tsticks 0+ 1+ 2+ 3+ 0 1 a4:1.00 none none\n";
        s.set_text("controls", controls);
        let again = Settings::parse(&s.write(""));
        assert_eq!(again, s);
        assert_eq!(again.osd, osd.save());
        assert_eq!(Controls::load(again.text("controls")).save(), Controls::load(controls).save());
        assert_eq!(Keys::load(again.text("keys")).save(), "fly = Ctrl+J\nreset = Shift+F2\nmenu = F11\n");
    }
}
