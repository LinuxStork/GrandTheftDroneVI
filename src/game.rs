//! What the mod needs from the program that runs the game. One of these is written for each such
//! program (PengVIn, ViceHook); everything else is shared.

/// Windows virtual-key codes, which both use.
pub const VK_BACK: u8 = 0x08;
pub const VK_TAB: u8 = 0x09;
pub const VK_RETURN: u8 = 0x0D;
pub const VK_ESCAPE: u8 = 0x1B;
pub const VK_SPACE: u8 = 0x20;
pub const VK_LEFT: u8 = 0x25;
pub const VK_UP: u8 = 0x26;
pub const VK_RIGHT: u8 = 0x27;
pub const VK_DOWN: u8 = 0x28;
pub const VK_DELETE: u8 = 0x2E;
pub const VK_A: u8 = b'A';
pub const VK_D: u8 = b'D';
pub const VK_S: u8 = b'S';
pub const VK_W: u8 = b'W';
pub const MOD_CTRL: u8 = 1;
pub const MOD_SHIFT: u8 = 2;
pub const MOD_ALT: u8 = 4;

pub trait Game: Send + Sync + 'static {
    /// The mod's keys are its own, with a page for them in the menu, rather than the program's.
    const OWN_KEYS: bool;
    /// Calls a native with its argument cells and puts its result cells in `out`. False: no such native.
    fn native(&self, hash: u64, args: &[u64], out: &mut [u64]) -> bool;
    fn log(&self, text: &str);
    fn toast(&self, text: &str);
    /// Keeps input from the game for this frame: `all` while flying our own drone, else what
    /// flying the game's drone needs.
    fn block(&self, all: bool);
    /// The game image's memory, counted from its start. False where it cannot be reached.
    fn read(&self, at: usize, to: &mut [u8]) -> bool;
    /// Reads the game's memory at an address (not an offset), checked: false when it is not readable.
    fn peek(&self, at: usize, to: &mut [u8]) -> bool;
    fn write(&self, at: usize, bytes: &[u8]) -> bool;
    /// The settings that are numbers (`NUMBERS`), and whether the game's drone is muted.
    fn number(&self, i: usize) -> f64;
    fn set_number(&self, i: usize, v: f64);
    fn mute(&self) -> bool;
    /// Text the mod keeps between runs, by name ("osd", "controls", "keys").
    fn load(&self, name: &str) -> String;
    fn keep(&self, name: &str, text: &str) -> bool;
    /// The key that starts flying, for messages, when the keys are the program's.
    fn fly_key(&self) -> String { "F10".to_owned() }
}
