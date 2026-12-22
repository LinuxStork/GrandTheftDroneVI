//! What the ViceHook plugin draws: a list of boxes, lines and text, recorded each frame and drawn
//! into the game's picture by `dx12.rs`, and the text measured the same way it is drawn.
//! (`Shared` is the same list in a file shared with a Vulkan layer, the way this was drawn before.)
//!
//! Text is Inter SemiBold at the sizes PengVIn's overlay gives it, so the menu looks the same.
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};

use ab_glyph::{Font, FontRef, ScaleFont};

pub const MAGIC: u32 = u32::from_le_bytes(*b"GTDV");
pub const VERSION: u32 = 1;
pub const FILE_NAME: &str = "gtdvi-osd";
pub const MAX_COMMANDS: usize = 8192;
pub const MAX_TEXT: usize = 128 * 1024;

pub const RECT: u32 = 1;
pub const LINE: u32 = 2;
pub const TEXT: u32 = 3;

/// The start of the file. The layer writes `layer_frames`, `width` and `height`; the plugin the rest.
#[repr(C)]
pub struct Header {
    pub magic: AtomicU32,
    pub version: AtomicU32,
    pub layer_frames: AtomicU64,
    pub width: AtomicU32,
    pub height: AtomicU32,
    /// Odd while the plugin is writing the list.
    pub seq: AtomicU32,
    pub count: AtomicU32,
    pub text_len: AtomicU32,
    pub reserved: AtomicU32,
    pub plugin_frames: AtomicU64,
}
/// RECT: x, y, w, h, rounding. LINE: x1, y1, x2, y2, thickness. TEXT: x, y (its top), size; `text` is
/// where its UTF-8 is, offset and length. Pixels of the picture; `rgba` is 0xRRGGBBAA.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Command {
    pub kind: u32,
    pub rgba: u32,
    pub v: [f32; 6],
    pub text: [u32; 2],
}
pub const SIZE: usize = size_of::<Header>() + MAX_COMMANDS * size_of::<Command>() + MAX_TEXT;

/// The file, mapped by one side.
pub struct Shared(pub *mut u8);
// SAFETY: the memory is shared on purpose; the header is atomics and the list is guarded by `seq`.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Shared {
    pub fn header(&self) -> &Header {
        // SAFETY: the mapping is SIZE bytes, page aligned, and Header is all atomics.
        unsafe { &*(self.0 as *const Header) }
    }
    fn commands(&self) -> *mut Command { self.0.wrapping_add(size_of::<Header>()).cast() }
    fn text(&self) -> *mut u8 { self.0.wrapping_add(size_of::<Header>() + MAX_COMMANDS * size_of::<Command>()) }

    /// The plugin: this frame's list.
    pub fn publish(&self, commands: &[Command], text: &[u8]) {
        let h = self.header();
        let (n, t) = (commands.len().min(MAX_COMMANDS), text.len().min(MAX_TEXT));
        h.magic.store(MAGIC, Ordering::Relaxed);
        h.version.store(VERSION, Ordering::Relaxed);
        let seq = h.seq.load(Ordering::Relaxed);
        let seq = if seq % 2 == 1 { seq + 1 } else { seq };
        h.seq.store(seq + 1, Ordering::Relaxed);
        fence(Ordering::Release);
        // SAFETY: inside the mapping, bounded above; the layer only reads while `seq` is even.
        unsafe {
            std::ptr::copy_nonoverlapping(commands.as_ptr(), self.commands(), n);
            std::ptr::copy_nonoverlapping(text.as_ptr(), self.text(), t);
        }
        h.count.store(n as u32, Ordering::Relaxed);
        h.text_len.store(t as u32, Ordering::Relaxed);
        h.seq.store(seq + 2, Ordering::Release);
        h.plugin_frames.fetch_add(1, Ordering::Release);
    }

    /// The layer: a copy of the last whole list. False: it was being written, keep the one before.
    pub fn take(&self, commands: &mut Vec<Command>, text: &mut Vec<u8>) -> bool {
        let h = self.header();
        if h.magic.load(Ordering::Acquire) != MAGIC || h.version.load(Ordering::Acquire) != VERSION { return false; }
        let before = h.seq.load(Ordering::Acquire);
        if before % 2 == 1 { return false; }
        let n = (h.count.load(Ordering::Acquire) as usize).min(MAX_COMMANDS);
        let t = (h.text_len.load(Ordering::Acquire) as usize).min(MAX_TEXT);
        commands.clear();
        text.clear();
        // SAFETY: inside the mapping; a torn copy is thrown away below.
        unsafe {
            commands.extend((0..n).map(|i| std::ptr::read_volatile(self.commands().add(i))));
            text.extend((0..t).map(|i| std::ptr::read_volatile(self.text().add(i))));
        }
        fence(Ordering::Acquire);
        h.seq.load(Ordering::Acquire) == before
    }
}

pub fn rgba(c: [f32; 4]) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    b(c[0]) << 24 | b(c[1]) << 16 | b(c[2]) << 8 | b(c[3])
}

pub static FONT: LazyLock<FontRef<'static>> =
    LazyLock::new(|| FontRef::try_from_slice(include_bytes!("../fonts/Inter-SemiBold.ttf")).expect("the bundled font"));

/// PengVIn's overlay: the sample line is this wide at size 1 on 1080 rows, and its type steps up
/// with the picture's height.
const SAMPLE: &str = "The quick brown fox jumps over the lazy dog";
const SAMPLE_PX: f32 = 283.9;
fn step(rows: f32) -> f32 {
    [1000.0, 1333.0, 2000.0].into_iter().rfind(|s| rows * 1000.0 + 999.0 >= s * 1080.0).unwrap_or(1000.0) / 1000.0
}
/// The font's em in pixels for text of `size` on a picture `rows` high.
pub fn em(size: f32, rows: f32) -> f32 {
    static PER_EM: LazyLock<f32> = LazyLock::new(|| {
        let f = FONT.as_scaled(1.0);
        SAMPLE_PX / SAMPLE.chars().map(|c| f.h_advance(f.glyph_id(c))).sum::<f32>()
    });
    *PER_EM * size.clamp(0.25, 16.0) * step(rows)
}
/// Capitals' height and the tail of a g, in pixels: the text's box, as PengVIn measures it.
pub fn ascent_descent(px: f32) -> (f32, f32) {
    let f = FONT.as_scaled(px);
    let bounds = |c: char| f.outline_glyph(f.glyph_id(c).with_scale(px)).map(|g| g.px_bounds());
    let cap = bounds('H').map_or(px * 0.73, |b| -b.min.y);
    let tail = bounds('g').map_or(px * 0.2, |b| b.max.y);
    (cap.round().max(1.0), tail.round().max(0.0))
}
/// How wide and tall text of `size` is on a picture `rows` high.
pub fn measure(text: &str, size: f32, rows: f32) -> (f32, f32) {
    let px = em(size, rows);
    let f = FONT.as_scaled(px);
    let width: f32 = text.chars().map(|c| f.h_advance(f.glyph_id(c)).round()).sum();
    let (a, d) = ascent_descent(px);
    (width, a + d)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_is_as_wide_as_on_pengvin() {
        for (rows, want) in [(1080.0, 283.9), (1440.0, 283.9 * 1.333), (2160.0, 567.8), (720.0, 283.9)] {
            let w = measure(SAMPLE, 1.0, rows).0;
            assert!((w - want).abs() < want * 0.03, "{rows}: {w} not {want}");
        }
        let (w, h) = measure("Rates", 0.95, 1080.0);
        assert!(w > 20.0 && w < 50.0 && (8.0..16.0).contains(&h), "{w} {h}");
        assert_eq!(measure("", 1.0, 1080.0).0, 0.0);
    }
    #[test]
    fn a_list_goes_across_whole() {
        let mut memory = vec![0u64; SIZE / 8 + 1];
        let s = Shared(memory.as_mut_ptr().cast());
        let (mut got, mut text) = (Vec::new(), Vec::new());
        assert!(!s.take(&mut got, &mut text), "nothing yet");
        let list = [Command { kind: TEXT, rgba: 0xffffffff, v: [1.0, 2.0, 0.9, 0.0, 0.0, 0.0], text: [0, 5] }, Command { kind: RECT, ..Command::default() }];
        s.publish(&list, b"Hello");
        assert!(s.take(&mut got, &mut text));
        assert_eq!((got.as_slice(), text.as_slice()), (&list[..], &b"Hello"[..]));
        assert_eq!(s.header().plugin_frames.load(Ordering::Relaxed), 1);
        s.header().seq.fetch_add(1, Ordering::Relaxed);
        assert!(!s.take(&mut got, &mut text), "being written");
        assert_eq!(rgba([1.0, 0.5, 0.0, 1.0]), 0xff8000ff);
    }
}
