//! The shapes of a frame's list as triangles, with smooth edges, and the letters' atlas. No GPU here:
//! the Direct3D 12 drawing (`dx12.rs`) and the old Vulkan layer both send these to the GPU.
use std::collections::HashMap;

use ab_glyph::{Font, GlyphId, ScaleFont, point};

use crate::draw::{self, Command, FONT};

pub const ATLAS: u32 = 2048;
/// The middle of the white texels at the atlas's corner, for shapes.
const WHITE: [f32; 2] = [1.0 / ATLAS as f32, 1.0 / ATLAS as f32];

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    /// R, G, B, A bytes in this order.
    pub colour: [u8; 4],
}

#[derive(Clone, Copy, Debug)]
struct Slot { x: u32, y: u32, w: u32, h: u32, left: f32, top: f32 }

/// How much of each texel the letters cover, filled as letters are first needed.
pub struct Atlas {
    pub pixels: Vec<u8>,
    glyphs: HashMap<(u16, u32), Option<Slot>>,
    x: u32,
    y: u32,
    row: u32,
    /// Changed since it was last sent to the GPU.
    pub dirty: bool,
}
impl Default for Atlas {
    fn default() -> Self {
        let mut a = Self { pixels: vec![0; (ATLAS * ATLAS) as usize], glyphs: HashMap::new(), x: 0, y: 0, row: 0, dirty: true };
        a.clear();
        a
    }
}
impl Atlas {
    fn clear(&mut self) {
        self.pixels.fill(0);
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] { self.pixels[y * ATLAS as usize + x] = 255; }
        self.glyphs.clear();
        (self.x, self.y, self.row, self.dirty) = (4, 0, 4, true);
    }
    /// A letter at `px` pixels per em, put in the atlas the first time.
    fn glyph(&mut self, id: GlyphId, px: f32) -> Option<Slot> {
        let key = (id.0, (px * 4.0).round() as u32);
        if let Some(s) = self.glyphs.get(&key) { return *s; }
        let Some(outline) = FONT.outline_glyph(id.with_scale_and_position(px, point(0.0, 0.0))) else {
            self.glyphs.insert(key, None);
            return None;
        };
        let b = outline.px_bounds();
        let (w, h) = (b.width().ceil() as u32, b.height().ceil() as u32);
        if w == 0 || h == 0 || w + 2 > ATLAS || h + 2 > ATLAS { self.glyphs.insert(key, None); return None; }
        if self.x + w + 1 > ATLAS { (self.x, self.y, self.row) = (0, self.y + self.row + 1, 0); }
        if self.y + h + 1 > ATLAS {
            // full: start again; what this frame already placed is drawn wrong once
            self.clear();
            return self.glyph(id, px);
        }
        let (sx, sy) = (self.x, self.y);
        outline.draw(|x, y, c| {
            if x < w && y < h { self.pixels[((sy + y) * ATLAS + sx + x) as usize] = (c.clamp(0.0, 1.0) * 255.0).round() as u8; }
        });
        self.x += w + 1;
        self.row = self.row.max(h);
        self.dirty = true;
        let slot = Some(Slot { x: sx, y: sy, w, h, left: b.min.x, top: b.min.y });
        self.glyphs.insert(key, slot);
        slot
    }
}

fn colour(rgba: u32) -> [u8; 4] { rgba.to_be_bytes() }

fn tri(out: &mut Vec<Vertex>, a: Vertex, b: Vertex, c: Vertex) { out.extend([a, b, c]); }
fn solid(pos: [f32; 2], colour: [u8; 4]) -> Vertex { Vertex { pos, uv: WHITE, colour } }

/// A filled convex shape, its edge faded over one pixel so it is smooth at any angle.
fn convex(out: &mut Vec<Vertex>, points: &[[f32; 2]], c: [u8; 4]) {
    let n = points.len();
    if n < 3 || c[3] == 0 { return; }
    let area: f32 = (0..n).map(|i| { let (a, b) = (points[i], points[(i + 1) % n]); a[0] * b[1] - b[0] * a[1] }).sum();
    let flip = if area < 0.0 { -1.0 } else { 1.0 };
    let normal = |i: usize| {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        [dy / l * flip, -dx / l * flip]
    };
    let mut inner = Vec::with_capacity(n);
    let mut outer = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (normal((i + n - 1) % n), normal(i));
        let mut d = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let l2 = d[0] * d[0] + d[1] * d[1];
        if l2 > 1e-6 { let k = (1.0 / l2).min(100.0); d = [d[0] * k, d[1] * k]; }
        let p = points[i];
        inner.push([p[0] - d[0] * 0.5, p[1] - d[1] * 0.5]);
        outer.push([p[0] + d[0] * 0.5, p[1] + d[1] * 0.5]);
    }
    let clear = [c[0], c[1], c[2], 0];
    for i in 1..n - 1 { tri(out, solid(inner[0], c), solid(inner[i], c), solid(inner[i + 1], c)); }
    for i in 0..n {
        let j = (i + 1) % n;
        tri(out, solid(inner[i], c), solid(outer[i], clear), solid(outer[j], clear));
        tri(out, solid(inner[i], c), solid(outer[j], clear), solid(inner[j], c));
    }
}

fn rect(out: &mut Vec<Vertex>, v: [f32; 6], c: [u8; 4]) {
    let (x, y) = (v[0].round(), v[1].round());
    let (w, h) = ((v[0] + v[2]).round() - x, (v[1] + v[3]).round() - y);
    if w <= 0.0 || h <= 0.0 { return; }
    let r = v[4].min(w / 2.0).min(h / 2.0).max(0.0);
    if r < 0.5 { return convex(out, &[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], c); }
    let steps = ((r * 0.6) as usize).clamp(2, 12);
    let mut points = Vec::with_capacity(4 * (steps + 1));
    for (cx, cy, from) in [(x + w - r, y + r, -0.5f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 0.5), (x + r, y + r, 1.0)] {
        for s in 0..=steps {
            let a = (from + 0.5 * s as f32 / steps as f32) * std::f32::consts::PI;
            points.push([cx + r * a.cos(), cy + r * a.sin()]);
        }
    }
    convex(out, &points, c);
}

fn line(out: &mut Vec<Vertex>, v: [f32; 6], mut c: [u8; 4]) {
    let (a, b) = ([v[0], v[1]], [v[2], v[3]]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = (dx * dx + dy * dy).sqrt();
    if l < 1e-3 { return; }
    let thick = if v[4] < 1.0 { c[3] = (f32::from(c[3]) * v[4].max(0.0)) as u8; 1.0 } else { v[4] };
    let (nx, ny) = (-dy / l * thick / 2.0, dx / l * thick / 2.0);
    convex(out, &[[a[0] + nx, a[1] + ny], [b[0] + nx, b[1] + ny], [b[0] - nx, b[1] - ny], [a[0] - nx, a[1] - ny]], c);
}

fn text(out: &mut Vec<Vertex>, atlas: &mut Atlas, v: [f32; 6], s: &str, c: [u8; 4], rows: f32) {
    let px = draw::em(v[2], rows);
    let font = FONT.as_scaled(px);
    let baseline = v[1].round() + draw::ascent_descent(px).0;
    let mut pen = v[0].round();
    let k = 1.0 / ATLAS as f32;
    for ch in s.chars() {
        let id = font.glyph_id(ch);
        if let Some(g) = atlas.glyph(id, px) {
            let (x0, y0) = ((pen + g.left).round(), (baseline + g.top).round());
            let (x1, y1) = (x0 + g.w as f32, y0 + g.h as f32);
            let (u0, v0, u1, v1) = (g.x as f32 * k, g.y as f32 * k, (g.x + g.w) as f32 * k, (g.y + g.h) as f32 * k);
            let q = |pos, uv| Vertex { pos, uv, colour: c };
            tri(out, q([x0, y0], [u0, v0]), q([x1, y0], [u1, v0]), q([x1, y1], [u1, v1]));
            tri(out, q([x0, y0], [u0, v0]), q([x1, y1], [u1, v1]), q([x0, y1], [u0, v1]));
        }
        pen += font.h_advance(id).round();
    }
}

/// The triangles for a list made for a picture `size` big, drawn on one `to` big.
pub fn build(commands: &[Command], strings: &[u8], size: [f32; 2], to: [f32; 2], atlas: &mut Atlas, out: &mut Vec<Vertex>) {
    out.clear();
    let (sx, sy) = (to[0] / size[0].max(1.0), to[1] / size[1].max(1.0));
    for cmd in commands {
        let c = colour(cmd.rgba);
        let mut v = cmd.v;
        match cmd.kind {
            draw::RECT => { (v[0], v[1], v[2], v[3], v[4]) = (v[0] * sx, v[1] * sy, v[2] * sx, v[3] * sy, v[4] * sy); rect(out, v, c); }
            draw::LINE => { (v[0], v[1], v[2], v[3], v[4]) = (v[0] * sx, v[1] * sy, v[2] * sx, v[3] * sy, v[4] * sy); line(out, v, c); }
            draw::TEXT => {
                let (at, len) = (cmd.text[0] as usize, cmd.text[1] as usize);
                let Some(s) = strings.get(at..at.saturating_add(len)).and_then(|b| std::str::from_utf8(b).ok()) else { continue };
                (v[0], v[1]) = (v[0] * sx, v[1] * sy);
                text(out, atlas, v, s, c, to[1]);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cmd(kind: u32, v: [f32; 6], text: [u32; 2]) -> Command { Command { kind, rgba: 0x336699ff, v, text } }
    #[test]
    fn shapes_become_triangles_inside_their_place() {
        let mut atlas = Atlas::default();
        let mut out = Vec::new();
        let list = [
            cmd(draw::RECT, [10.0, 20.0, 100.0, 50.0, 0.0, 0.0], [0; 2]),
            cmd(draw::RECT, [10.0, 20.0, 100.0, 50.0, 10.0, 0.0], [0; 2]),
            cmd(draw::LINE, [0.0, 0.0, 30.0, 40.0, 2.0, 0.0], [0; 2]),
            cmd(draw::TEXT, [200.0, 300.0, 1.0, 0.0, 0.0, 0.0], [0, 5]),
            cmd(draw::TEXT, [0.0, 0.0, 1.0, 0.0, 0.0, 0.0], [3, 99]),
        ];
        build(&list, b"Rates", [1920.0, 1080.0], [1920.0, 1080.0], &mut atlas, &mut out);
        assert_eq!(out.len() % 3, 0);
        assert!(atlas.dirty && atlas.glyphs.len() >= 4);
        let inside = |x0: f32, y0: f32, x1: f32, y1: f32| out.iter().filter(|v| v.pos[0] >= x0 && v.pos[0] <= x1 && v.pos[1] >= y0 && v.pos[1] <= y1).count();
        assert!(inside(9.0, 19.0, 111.0, 71.0) >= 24, "the two boxes");
        let (w, h) = draw::measure("Rates", 1.0, 1080.0);
        let letters: Vec<&Vertex> = out.iter().filter(|v| v.uv != WHITE).collect();
        assert_eq!(letters.len(), 5 * 6);
        assert!(letters.iter().all(|v| v.pos[0] >= 199.0 && v.pos[0] <= 201.0 + w && v.pos[1] >= 299.0 && v.pos[1] <= 301.0 + h), "letters in their box");
        let before = out.len();
        build(&list[..1], b"", [960.0, 540.0], [1920.0, 1080.0], &mut atlas, &mut out);
        assert!(out.len() < before && out.iter().any(|v| (v.pos[0] - 220.0).abs() < 1.0), "drawn twice as big on a picture twice as big");
    }
    #[test]
    fn a_full_atlas_starts_again() {
        let mut atlas = Atlas::default();
        for size in 0..400 {
            for ch in 'A'..='Z' { atlas.glyph(FONT.glyph_id(ch), 8.0 + size as f32 * 0.25); }
        }
        assert!(atlas.glyph(FONT.glyph_id('W'), 30.0).is_some());
        assert_eq!(&atlas.pixels[..2], &[255, 255]);
    }
}
