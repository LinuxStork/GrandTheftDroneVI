//! The mod's own keys, for programs that do not keep a mod's keys for it (ViceHook): what they are,
//! how they are written in the settings file, and their page in the menu.
use crate::game::{MOD_ALT, MOD_CTRL, MOD_SHIFT, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use crate::osd::{BLUE, Canvas, GREY, PANEL, RED, WHITE, scale};

pub const FLY: usize = 0;
pub const RESET: usize = 1;
pub const MENU: usize = 2;
const F2: u8 = 0x71;
const F11: u8 = 0x7A;

/// A key and the modifiers held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord { pub vk: u8, pub mods: u8 }

/// Setting name, what it does, and its key unless changed. Not F10: Vodka's menu has it.
pub const ACTIONS: [(&str, &str, Chord); 3] = [
    ("fly", "Start or stop the drone", Chord { vk: F2, mods: 0 }),
    ("reset", "Back to the launch spot", Chord { vk: F2, mods: MOD_SHIFT }),
    ("menu", "This menu", Chord { vk: F11, mods: 0 }),
];

/// Keys a program running the game keeps for itself (Vodka, LARP, ViceHook): bound anyway, with a warning.
fn taken(c: Chord) -> Option<&'static str> {
    match (c.vk, c.mods) {
        (0x74..=0x79, 0) => Some("Vodka and LARP use F5 to F10"),
        (0xC0 | 0x2D, _) => Some("ViceHook keeps ` and Insert"),
        _ => None,
    }
}

const NAMES: [(u8, &str); 30] = [
    (0x08, "Backspace"), (0x09, "Tab"), (0x0D, "Enter"), (0x13, "Pause"), (0x14, "CapsLock"), (0x1B, "Escape"),
    (0x20, "Space"), (0x21, "PageUp"), (0x22, "PageDown"), (0x23, "End"), (0x24, "Home"), (0x25, "Left"), (0x26, "Up"),
    (0x27, "Right"), (0x28, "Down"), (0x2D, "Insert"), (0x2E, "Delete"), (0x6A, "Num*"), (0x6B, "Num+"), (0x6D, "Num-"),
    (0x6E, "Num."), (0x6F, "Num/"), (0x91, "ScrollLock"), (0xBA, ";"), (0xBB, "="), (0xBC, ","), (0xBD, "-"), (0xBE, "."),
    (0xBF, "/"), (0xC0, "`"),
];
const MORE: [(u8, &str); 3] = [(0xDB, "["), (0xDC, "\\"), (0xDD, "]")];

pub fn key_name(vk: u8) -> String {
    match vk {
        b'0'..=b'9' | b'A'..=b'Z' => char::from(vk).to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => NAMES.iter().chain(&MORE).find(|n| n.0 == vk).map_or_else(|| format!("0x{vk:02X}"), |n| n.1.to_owned()),
    }
}
fn key_code(name: &str) -> Option<u8> {
    let upper = name.to_ascii_uppercase();
    if let [b] = upper.as_bytes() && b.is_ascii_alphanumeric() { return Some(*b); }
    if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()) && (1..=24).contains(&n) { return Some(0x6F + n); }
    if let Some(n) = upper.strip_prefix("NUM").and_then(|n| n.parse::<u8>().ok()) && n <= 9 { return Some(0x60 + n); }
    if let Some(hex) = upper.strip_prefix("0X") { return u8::from_str_radix(hex, 16).ok().filter(|v| *v != 0); }
    NAMES.iter().chain(&MORE).find(|n| n.1.eq_ignore_ascii_case(name)).map(|n| n.0)
}
pub fn chord_name(c: Option<Chord>) -> String {
    let Some(c) = c else { return "none".to_owned() };
    let mut s = String::new();
    for (bit, name) in [(MOD_CTRL, "Ctrl+"), (MOD_SHIFT, "Shift+"), (MOD_ALT, "Alt+")] { if c.mods & bit != 0 { s.push_str(name); } }
    s + &key_name(c.vk)
}
/// `None` inside: no key. `None` outside: not a key at all.
fn parse(text: &str) -> Option<Option<Chord>> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("none") || text.is_empty() { return Some(None); }
    let (mut mods, mut rest) = (0, text);
    loop {
        let Some((first, after)) = rest.split_once('+').filter(|(f, a)| !f.is_empty() && !a.is_empty()) else { break };
        mods |= match first.trim().to_ascii_lowercase().as_str() { "ctrl" | "control" => MOD_CTRL, "shift" => MOD_SHIFT, "alt" => MOD_ALT, _ => return None };
        rest = after;
    }
    key_code(rest.trim()).map(|vk| Some(Chord { vk, mods }))
}
/// Shift, Ctrl and Alt on their own, left, right or either: they are held with a key, never a key.
fn modifier(vk: u8) -> bool { matches!(vk, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) }

pub struct Keys {
    pub chords: [Option<Chord>; 3],
    row: usize,
    listen: bool,
    /// Why the last key was not taken, or what else uses it.
    note: Option<String>,
}
impl Keys {
    pub fn load(text: &str) -> Self {
        let mut k = Self { chords: ACTIONS.map(|a| Some(a.2)), row: 0, listen: false, note: None };
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else { continue };
            let Some(i) = ACTIONS.iter().position(|a| a.0 == name.trim()) else { continue };
            if let Some(c) = parse(value) { k.chords[i] = c; }
        }
        k
    }
    pub fn save(&self) -> String {
        ACTIONS.iter().zip(&self.chords).map(|(a, c)| format!("{} = {}\n", a.0, chord_name(*c))).collect()
    }
    pub fn listening(&self) -> bool { self.listen }
    /// Ends waiting for a key, for when the menu closes.
    pub fn settle(&mut self) { self.listen = false; }
    /// Which action this key does.
    pub fn pressed(&self, vk: u8, mods: u8) -> Option<usize> { self.chords.iter().position(|c| *c == Some(Chord { vk, mods })) }

    /// A key on this page. True: the keys changed, worth saving.
    pub fn key(&mut self, vk: u8, mods: u8) -> bool {
        let n = ACTIONS.len();
        if self.listen {
            if modifier(vk) { return false; }
            self.listen = false;
            if vk == VK_ESCAPE && mods == 0 { self.note = None; return false; }
            let c = Chord { vk, mods };
            if let Some(other) = self.pressed(vk, mods).filter(|o| *o != self.row) {
                self.note = Some(format!("{} is already \"{}\"", chord_name(Some(c)), ACTIONS[other].1));
                return false;
            }
            self.note = taken(c).map(|why| format!("{why}: both will react to {}", chord_name(Some(c))));
            self.chords[self.row] = Some(c);
            return true;
        }
        self.note = None;
        match (vk, mods) {
            (VK_UP, _) => self.row = (self.row + n - 1) % n,
            (VK_DOWN, _) => self.row = (self.row + 1) % n,
            (VK_RETURN, _) => self.listen = true,
            (VK_BACK, _) => { self.chords[self.row] = Some(ACTIONS[self.row].2); return true; }
            // the menu's own key is never taken away: it would lock you out of this page
            (VK_DELETE, _) if self.row != MENU => { self.chords[self.row] = None; return true; }
            _ => {}
        }
        false
    }

    pub fn panel(&self, c: &dyn Canvas) {
        let k = scale(c);
        let (x, y, wide, line) = (40.0 * k, 90.0 * k, 520.0 * k, 34.0 * k);
        let foot = 62.0 * k + line * ACTIONS.len() as f32;
        c.rect(x, y, wide, foot + 112.0 * k, PANEL, 10.0 * k);
        c.text(x + 18.0 * k, y + 14.0 * k, "KEYS", 1.2 * k, WHITE);
        for (r, (a, chord)) in ACTIONS.iter().zip(&self.chords).enumerate() {
            let top = y + 54.0 * k + line * r as f32;
            let chosen = r == self.row;
            if chosen { c.rect(x + 8.0 * k, top - 5.0 * k, wide - 16.0 * k, line - 3.0 * k, [0.35, 0.72, 1.0, 0.22], 5.0 * k); }
            c.text(x + 18.0 * k, top, a.1, 0.95 * k, if chosen { WHITE } else { GREY });
            let value = if chosen && self.listen { "press a key...".to_owned() } else { chord_name(*chord) };
            let tw = c.measure(&value, 0.95 * k).0;
            c.text(x + wide - 18.0 * k - tw, top, &value, 0.95 * k, if chosen { BLUE } else { WHITE });
        }
        let mut at = y + foot;
        if let Some(note) = &self.note {
            c.text(x + 18.0 * k, at, note, 0.75 * k, RED);
            at += 22.0 * k;
        }
        let help = if self.listen { "Press the new key, with Shift, Ctrl or Alt if you like. Escape = keep it." }
            else { "Enter = change, Backspace = default, Delete = no key, Tab = rates" };
        c.text(x + 18.0 * k, at, help, 0.7 * k, GREY);
        c.text(x + 18.0 * k, at + 22.0 * k, "Also in the settings file beside the mod, [keys].", 0.7 * k, GREY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_are_written_and_read_back() {
        for text in ["F2", "Shift+F2", "Ctrl+Alt+K", "Num5", "`", "PageDown", "0x9A", "none", "F24", "/", "]"] {
            let c = parse(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(chord_name(c), text, "{text}");
        }
        assert_eq!(parse(" shift + f11 "), Some(Some(Chord { vk: F11, mods: MOD_SHIFT })));
        for bad in ["Hyper+F2", "F25", "Banana", "+"] { assert_eq!(parse(bad), None, "{bad}"); }
        let k = Keys::load("fly = Ctrl+F3\nmenu = nonsense\n; a note\nreset = none\n");
        assert_eq!(k.chords, [Some(Chord { vk: 0x72, mods: MOD_CTRL }), None, Some(ACTIONS[MENU].2)]);
        assert_eq!(Keys::load(&k.save()).chords, k.chords);
        let fresh = Keys::load("");
        assert_eq!((fresh.pressed(F2, 0), fresh.pressed(F2, MOD_SHIFT), fresh.pressed(F11, 0), fresh.pressed(0x79, 0)), (Some(FLY), Some(RESET), Some(MENU), None));
    }
    #[test]
    fn rebinding_on_the_page() {
        let mut k = Keys::load("");
        assert!(!k.key(VK_RETURN, 0) && k.listening());
        assert!(!k.key(0x10, MOD_SHIFT) && k.listening(), "Shift alone is no key");
        assert!(k.key(b'J', MOD_SHIFT) && !k.listening());
        assert_eq!(k.chords[FLY], Some(Chord { vk: b'J', mods: MOD_SHIFT }));
        k.key(VK_DOWN, 0);
        k.key(VK_RETURN, 0);
        assert!(!k.key(b'J', MOD_SHIFT), "taken by fly");
        assert_eq!(k.chords[RESET], ACTIONS[RESET].2.into());
        k.key(VK_RETURN, 0);
        assert!(!k.key(VK_ESCAPE, 0) && k.chords[RESET] == Some(ACTIONS[RESET].2));
        assert!(k.key(VK_DELETE, 0) && k.chords[RESET].is_none());
        k.key(VK_DOWN, 0);
        assert!(!k.key(VK_DELETE, 0) && k.chords[MENU].is_some(), "the menu always has a key");
        k.key(VK_RETURN, 0);
        assert!(k.key(0x79, 0) && k.note.as_deref().is_some_and(|n| n.contains("F10")));
        assert!(k.key(VK_BACK, 0) && k.chords[MENU] == Some(ACTIONS[MENU].2));
    }
}
