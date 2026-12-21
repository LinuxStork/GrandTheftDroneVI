//! The game's own look for its drones' camera: a colour cycle and a screen effect, as its script
//! switched them on in a Top Fun race (seen there on 2026-12-21, build 1.0.2.1).
use pengvin_mod::Host;

const CYCLE: u32 = 0x03AB_85B6;
/// What the game calls that cycle once it is set.
const CYCLE_INDEX: i32 = 3282;
const EFFECT: u32 = 0xF810_C956;
/// Where the game keeps the cycle in use and its strength.
const INDEX_SLOT: usize = 0xab4_bb04;
const STRENGTH_SLOT: usize = 0xab4_bb08;

const SET: u64 = 0xDF6B_189F_EBC2_F881;
const STRENGTH: u64 = 0x3AB3_C0C8_0248_B363;
const INDEX: u64 = 0x6C1D_4C2C_58FA_C6BD;
const CLEAR: u64 = 0x29CB_6E04_F1C0_B50D;
const PLAY: u64 = 0x4750_A74C_6472_A2B3;
const PLAYING: u64 = 0x651F_95D8_1107_C58A;
const STOP: u64 = 0x0A91_EC79_125A_3413;

/// Runs on the script thread, from `tick`.
#[derive(Default)]
pub struct Look {
    shown: bool,
    /// The cycle we set, and the one that was there before with its strength.
    cycle: Option<(i32, i32, f32)>,
    effect: bool,
}
impl Look {
    fn call(host: Host, hash: u64, args: &[u64]) -> u64 {
        let n = host.natives();
        // SAFETY: on the script thread, with that native's cells.
        let r = if n.exists(hash) { unsafe { n.call::<1>(hash, args) } } else { None };
        r.map_or(0, |r| r[0])
    }
    fn index(host: Host) -> i32 { Self::call(host, INDEX, &[]) as i32 }
    fn plays(host: Host) -> bool { Self::call(host, PLAYING, &[u64::from(EFFECT)]) & 0xFF != 0 }

    /// Switches on what the game is not showing already.
    pub fn show(&mut self, host: Host) {
        if std::mem::replace(&mut self.shown, true) { return; }
        let before = Self::index(host);
        if before != CYCLE_INDEX {
            let mut b = [0u8; 4];
            let read = host.memory().read(host.title_base() + STRENGTH_SLOT, &mut b);
            let strength = Some(f32::from_le_bytes(b)).filter(|v| read && v.is_finite()).map_or(1.0, |v| v.clamp(0.0, 1.0));
            Self::call(host, SET, &[u64::from(CYCLE)]);
            Self::call(host, STRENGTH, &[u64::from(1.0f32.to_bits())]);
            self.cycle = Some((Self::index(host), before, strength));
        }
        if !Self::plays(host) {
            Self::call(host, PLAY, &[u64::from(EFFECT)]);
            self.effect = true;
        }
    }

    /// Puts back what was there, unless the game changed it meanwhile.
    pub fn hide(&mut self, host: Host) {
        if !std::mem::take(&mut self.shown) { return; }
        if std::mem::take(&mut self.effect) && Self::plays(host) { Self::call(host, STOP, &[u64::from(EFFECT)]); }
        let Some((ours, before, strength)) = self.cycle.take() else { return };
        if ours == before || Self::index(host) != ours { return; }
        Self::call(host, CLEAR, &[]);
        if before >= 0 && Self::index(host) == -1 {
            // SAFETY: the slot was just emptied by the game's own native, and gets back the value it had.
            if unsafe { host.memory().write(host.title_base() + INDEX_SLOT, &before.to_le_bytes()) } {
                Self::call(host, STRENGTH, &[u64::from(strength.to_bits())]);
            }
        }
    }
}
