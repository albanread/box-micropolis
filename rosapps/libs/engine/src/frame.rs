// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// frame -- a picture of the engine's own, one &AABBGGRR word a pixel, top
// row first: what the engines draw their desk, pages, overlays and
// handles into before it goes over to the broker.  Everything is clipped
// to the frame, and to `clip` (the whole frame unless an engine narrows
// it, as !Ledger does for its panes).

pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
    /// x0, y0, x1, y1: what fill, tint and glyph may touch
    pub clip: (i64, i64, i64, i64),
}

/// How a line is drawn: solid, dashed (four pixels on, four off), or dashed
/// with its gaps in a colour of their own
#[derive(Clone, Copy, PartialEq)]
pub enum Dash {
    Solid,
    Dashed,
    DashedOn([u8; 3]),
}

/// A colour's R G B as an opaque &AABBGGRR word
pub fn word(c: [u8; 3]) -> u32 {
    0xFF00_0000 | (c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32
}

impl Frame {
    /// A frame `w` x `h`, every pixel `c`
    pub fn new(w: usize, h: usize, c: u32) -> Frame {
        Frame { w, h, px: vec![c; w * h], clip: (0, 0, w as i64, h as i64) }
    }

    /// The frame's pixels as bytes, R G B A
    pub fn bytes(&self) -> &[u8] {
        crate::buffer::words_as_bytes(&self.px)
    }

    fn clipped(&self, x0: i64, y0: i64, x1: i64, y1: i64) -> (usize, usize, usize, usize) {
        let x1 = (x1.min(self.clip.2).max(0) as usize).min(self.w);
        let y1 = (y1.min(self.clip.3).max(0) as usize).min(self.h);
        ((x0.max(self.clip.0).max(0) as usize).min(x1), (y0.max(self.clip.1).max(0) as usize).min(y1), x1, y1)
    }

    /// A box, x0..x1 by y0..y1, filled with `c`
    pub fn fill(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: u32) {
        let (x0, y0, x1, y1) = self.clipped(x0, y0, x1, y1);
        for y in y0..y1 {
            self.px[y * self.w + x0..y * self.w + x1].fill(c);
        }
    }

    /// A box's outline, `w` pixels thick, outside the box
    pub fn outline(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, w: i64, c: u32) {
        self.fill(x0 - w, y0 - w, x1 + w, y0, c);
        self.fill(x0 - w, y1, x1 + w, y1 + w, c);
        self.fill(x0 - w, y0, x0, y1, c);
        self.fill(x1, y0, x1 + w, y1, c);
    }

    /// One pixel
    pub fn put(&mut self, x: i64, y: i64, c: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = word(c);
        }
    }

    /// A line from a to b a pixel wide; dashed, four on and four off
    pub fn line(&mut self, a: (f64, f64), b: (f64, f64), c: [u8; 3], dashed: bool) {
        self.line_dash(a, b, c, if dashed { Dash::Dashed } else { Dash::Solid });
    }

    /// A line, solid or dashed as `dash` says
    pub fn line_dash(&mut self, a: (f64, f64), b: (f64, f64), c: [u8; 3], dash: Dash) {
        let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil() as i64).max(1);
        for i in 0..=n {
            let ink = match dash {
                Dash::Dashed if (i / 4) % 2 == 1 => continue,
                Dash::DashedOn(gap) if (i / 4) % 2 == 1 => gap,
                _ => c,
            };
            let t = i as f64 / n as f64;
            self.put((a.0 + (b.0 - a.0) * t).round() as i64, (a.1 + (b.1 - a.1) * t).round() as i64, ink);
        }
    }

    /// The box from corner a to corner b in lines a pixel wide
    pub fn box_lines(&mut self, a: (f64, f64), b: (f64, f64), c: [u8; 3], dash: Dash) {
        self.line_dash(a, (b.0, a.1), c, dash);
        self.line_dash((b.0, a.1), b, c, dash);
        self.line_dash(b, (a.0, b.1), c, dash);
        self.line_dash((a.0, b.1), a, c, dash);
    }

    /// A box's pixels mixed a/255 of the way to a colour
    pub fn tint(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: [u8; 3], a: u32) {
        let (x0, y0, x1, y1) = self.clipped(x0, y0, x1, y1);
        let mix = |s: u8, d: u32| (s as u32 * a + d * (255 - a) + 127) / 255;
        for y in y0..y1 {
            for x in x0..x1 {
                let d = self.px[y * self.w + x];
                self.px[y * self.w + x] = 0xFF00_0000 | mix(c[2], (d >> 16) & 255) << 16 | mix(c[1], (d >> 8) & 255) << 8 | mix(c[0], d & 255);
            }
        }
    }

    /// A box's pixels mixed a quarter of the way to a colour
    pub fn shade(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: [u8; 3]) {
        let (x0, y0, x1, y1) = self.clipped(x0, y0, x1, y1);
        let mix = |v: u32, t: u8| (v * 3 + t as u32) / 4;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = &mut self.px[y * self.w + x];
                let (r, g, b) = (*p & 0xFF, (*p >> 8) & 0xFF, (*p >> 16) & 0xFF);
                *p = 0xFF00_0000 | mix(b, c[2]) << 16 | mix(g, c[1]) << 8 | mix(r, c[0]);
            }
        }
    }

    /// A rendered picture, `w` x `h` premultiplied R G B A bytes, over the
    /// frame with its top left at x, y
    pub fn blit(&mut self, x: i64, y: i64, w: u32, h: u32, rgba: &[u8]) {
        for r in 0..h as i64 {
            let fy = y + r;
            if fy < 0 || fy >= self.h as i64 {
                continue;
            }
            for c in 0..w as i64 {
                let fx = x + c;
                if fx < 0 || fx >= self.w as i64 {
                    continue;
                }
                let i = ((r * w as i64 + c) * 4) as usize;
                let (pr, pg, pb, pa) = (rgba[i] as u32, rgba[i + 1] as u32, rgba[i + 2] as u32, rgba[i + 3] as u32);
                // premultiplied, so c + under (1 - a)
                let d = self.px[fy as usize * self.w + fx as usize];
                let inv = 255 - pa;
                let mix = |s: u32, dc: u32| (s + (dc * inv + 127) / 255).min(255);
                let (dr, dg, db) = (d & 255, (d >> 8) & 255, (d >> 16) & 255);
                self.px[fy as usize * self.w + fx as usize] = 0xFF00_0000 | (mix(pb, db) << 16) | (mix(pg, dg) << 8) | mix(pr, dr);
            }
        }
    }

    /// A glyph's coverage (`w` x `h`, a byte a pixel) in a colour, its top
    /// left at x, y
    pub fn glyph(&mut self, x: i64, y: i64, w: usize, h: usize, cover: &[u8], c: [u8; 3]) {
        for gy in 0..h {
            let py = y + gy as i64;
            if py < self.clip.1.max(0) || py >= self.clip.3.min(self.h as i64) {
                continue;
            }
            for gx in 0..w {
                let px = x + gx as i64;
                if px < self.clip.0.max(0) || px >= self.clip.2.min(self.w as i64) {
                    continue;
                }
                let a = cover[gy * w + gx] as u32;
                if a == 0 {
                    continue;
                }
                let i = py as usize * self.w + px as usize;
                let d = self.px[i];
                let mix = |s: u8, d: u32| (s as u32 * a + d * (255 - a) + 127) / 255;
                self.px[i] = 0xFF00_0000 | mix(c[2], (d >> 16) & 255) << 16 | mix(c[1], (d >> 8) & 255) << 8 | mix(c[0], d & 255);
            }
        }
    }
}
