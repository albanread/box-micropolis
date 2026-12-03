// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// sprite -- RISC OS sprite files (&FF9), from the format as the
// Programmer's Reference Manual describes it (PRM 1, Sprites; the new
// sprite format of RISC OS 3.5).
//
// Read: a sprite, whatever it is -- an old one made in a screen mode (1, 2,
// 4 or 8 bits a pixel, its pixels perhaps twice as tall as they are wide)
// or a new-format one (1 to 32 bits a pixel), with its own palette, the
// desktop's, or one given (an ArtWorks file keeps its sprites' palettes
// apart), and its mask: the same depth as the picture in an old sprite,
// one bit a pixel in a new one, or an alpha byte a pixel where RISC OS 5's
// mode word says so.
//
// Written: 32 bits a pixel at a given number of dots an inch (for the
// shell to print through PDriver, and for export), one sprite or several,
// with or without a one-bit mask; or 256 colours with the palette made for
// the picture (dithered, so that shading stays smooth), for programs older
// than RISC OS 3.5.

/// What an old screen mode is: its bits a pixel (as a power of two) and
/// its eigen factors, which give its dots an inch (90 for 1, 45 for 2)
fn old_mode(m: u32) -> Option<(u32, u32, u32)> {
    const T: [(u32, u32, u32); 50] = [
        (0, 1, 2), (1, 2, 2), (2, 3, 2), (0, 1, 2), (0, 2, 2), (1, 3, 2), (0, 2, 2), (2, 2, 2), (1, 1, 2), (2, 2, 2),
        (3, 3, 2), (1, 1, 2), (2, 1, 2), (3, 2, 2), (2, 1, 2), (3, 1, 2), (2, 1, 2), (2, 1, 2), (0, 1, 1), (1, 1, 1),
        (2, 1, 1), (3, 1, 1), (2, 0, 1), (0, 1, 1), (3, 1, 2), (0, 1, 1), (1, 1, 1), (2, 1, 1), (3, 1, 1), (0, 1, 1),
        (1, 1, 1), (2, 1, 1), (3, 1, 1), (0, 1, 2), (1, 1, 2), (2, 1, 2), (3, 1, 2), (0, 1, 1), (1, 1, 1), (2, 1, 1),
        (3, 1, 1), (0, 1, 2), (1, 1, 2), (2, 1, 2), (0, 1, 2), (1, 1, 2), (2, 1, 2), (3, 2, 2), (2, 2, 1), (3, 2, 1),
    ];
    T.get(m as usize).copied()
}

/// The desktop's colours for a depth, when a sprite has none of its own
fn default_palette(bpp: u32) -> Vec<[u8; 3]> {
    let hex = |v: u32| [(v >> 16) as u8, (v >> 8) as u8, v as u8];
    match bpp {
        1 => vec![hex(0xFFFFFF), hex(0x000000)],
        2 => vec![hex(0xFFFFFF), hex(0xBBBBBB), hex(0x777777), hex(0x000000)],
        4 => [
            0xFFFFFF, 0xDDDDDD, 0xBBBBBB, 0x999999, 0x777777, 0x555555, 0x333333, 0x000000, 0x004499, 0xEEEE00, 0x00CC00, 0xDD0000,
            0xEEEEBB, 0x558800, 0xFFBB00, 0x00BBFF,
        ]
        .iter()
        .map(|v| hex(*v))
        .collect(),
        // 256 colours: tint in bits 0-1, then R2 B2 R3 G2 G3 B3
        _ => (0..256u32)
            .map(|i| {
                let t = i & 3;
                let r = ((i >> 2) & 1) << 2 | ((i >> 4) & 1) << 3 | t;
                let g = ((i >> 5) & 1) << 2 | ((i >> 6) & 1) << 3 | t;
                let b = ((i >> 3) & 1) << 2 | ((i >> 7) & 1) << 3 | t;
                [(r * 17) as u8, (g * 17) as u8, (b * 17) as u8]
            })
            .collect(),
    }
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
}

/// A picture read from a sprite: straight R G B A, its size, and its name
pub struct Read {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub name: String,
    /// how many sprites the file holds (only the first is read)
    pub count: u32,
    /// its size in points, from its dots to the inch
    pub size_pt: (f64, f64),
}

/// The first sprite of a sprite file, its pixels made square as Paint
/// shows them
pub fn read(f: &[u8]) -> Result<Read, String> {
    let count = word(f, 0).ok_or_else(bad)?;
    let first = word(f, 4).ok_or_else(bad)? as usize;
    if count == 0 {
        return Err("The sprite file has no sprites in it.".into());
    }
    // offsets in a file are from the area's start, four bytes before it
    let s = first.checked_sub(4).ok_or_else(bad)?;
    let mut r = read_sprite(f.get(s..).ok_or_else(bad)?, None, true)?;
    r.count = count;
    Ok(r)
}

fn bad() -> String {
    "This is not a sprite file, or a kind of sprite this cannot read.".to_string()
}

/// One sprite, from its header on (in an area, a file, or a Draw or
/// ArtWorks object): `palette` (&BBGGRR words) in place of its own when
/// given; `square`, an old mode's tall pixels doubled to square ones
pub fn read_sprite(f: &[u8], palette: Option<&[u32]>, square: bool) -> Result<Read, String> {
    let s = 0;
    let w = |o: usize| word(f, s + o).ok_or_else(bad);
    let n = f.get(s + 4..s + 16).ok_or_else(bad)?;
    let name = rosapps_engine::text::from_latin1(&n[..n.iter().position(|c| *c == 0).unwrap_or(12)]);
    let (width_words, rows, lbit, rbit, image, mask, mode) = (w(16)?.checked_add(1).ok_or_else(bad)?, w(20)?.checked_add(1).ok_or_else(bad)?, w(24)?, w(28)?, w(32)? as usize, w(36)? as usize, w(40)?);
    // a damaged header can ask for more than any file holds
    if width_words > 0x10_0000 || rows > 32768 || (width_words as u64 * 4 * rows as u64) > f.len() as u64 {
        return Err(bad());
    }
    // the depth and the dots an inch, from the mode word
    let (log2bpp, xdpi, ydpi, new) = if mode < 256 {
        let (l, xe, ye) = old_mode(mode).ok_or_else(bad)?;
        (l, 180 >> xe, 180 >> ye, false)
    } else {
        let t = (mode >> 27) & 15;
        let l = match t {
            1 => 0,
            2 => 1,
            3 => 2,
            4 => 3,
            5 | 10 => 4,
            6 => 5,
            _ => return Err(format!("Sprites of type {t} cannot be read yet.")),
        };
        (l, ((mode >> 1) & 0x1FFF).max(1), ((mode >> 14) & 0x1FFF).max(1), true)
    };
    let alpha_mask = new && mode & (1 << 31) != 0;
    let bpp = 1u32 << log2bpp;
    let px_w = width_words.checked_mul(32).and_then(|b| b.checked_sub(lbit)).and_then(|b| b.checked_sub(31u32.checked_sub(rbit)?)).ok_or_else(bad)? / bpp;
    let x0 = lbit / bpp;
    let row_bytes = (width_words * 4) as usize;
    if px_w == 0 || rows == 0 || px_w > 32768 || rows > 32768 {
        return Err(bad());
    }
    // its own palette, if it has one (between the header and the picture)
    let mut pal: Vec<[u8; 3]> = Vec::new();
    let pal_end = image.min(if mask > 44 { mask } else { image });
    let mut at = 44;
    while at + 8 <= pal_end {
        let c = w(at)?;
        pal.push([(c >> 8) as u8, (c >> 16) as u8, (c >> 24) as u8]);
        at += 8;
    }
    if let Some(p) = palette.filter(|p| !p.is_empty()) {
        pal = p.iter().map(|c| [*c as u8, (*c >> 8) as u8, (*c >> 16) as u8]).collect();
    } else if bpp <= 8 && pal.len() < (1 << bpp) {
        pal = default_palette(bpp);
    }
    let pixel = |base: usize, x: u32, y: u32, bpp: u32| -> u32 {
        let bit = (x0 + x) * bpp;
        let o = s + base + y as usize * row_bytes + (bit / 8) as usize;
        match bpp {
            32 => word(f, o).unwrap_or(0),
            16 => f.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as u32).unwrap_or(0),
            8 => f.get(o).copied().unwrap_or(0) as u32,
            _ => (f.get(o).copied().unwrap_or(0) as u32 >> (bit % 8)) & ((1 << bpp) - 1),
        }
    };
    let has_mask = mask != image && mask != 0;
    // a new sprite's mask: one bit a pixel (or a byte, alpha), its rows words
    let (mask_bpp, mask_row) = if !new {
        (bpp, row_bytes)
    } else if alpha_mask {
        (8, (px_w as usize + 3) / 4 * 4)
    } else {
        (1, (px_w as usize + 31) / 32 * 4)
    };
    let mut rgba = Vec::with_capacity((px_w * rows * 4) as usize);
    for y in 0..rows {
        for x in 0..px_w {
            let v = pixel(image, x, y, bpp);
            let [r, g, b] = match bpp {
                32 => [v as u8, (v >> 8) as u8, (v >> 16) as u8],
                16 if (mode >> 27) & 15 == 10 => {
                    let e = |v: u32, n: u32| ((v * 255 + (1 << n) / 2) / ((1 << n) - 1)) as u8;
                    [e(v & 31, 5), e((v >> 5) & 63, 6), e((v >> 11) & 31, 5)]
                }
                16 => {
                    let e = |v: u32| ((v & 31) * 255 / 31) as u8;
                    [e(v), e(v >> 5), e(v >> 10)]
                }
                _ => pal.get(v as usize).copied().unwrap_or([0, 0, 0]),
            };
            let a = if !has_mask {
                255
            } else if !new {
                if pixel(mask, x, y, bpp) == 0 { 0 } else { 255 }
            } else {
                let bit = x * mask_bpp;
                let o = s + mask + y as usize * mask_row + (bit / 8) as usize;
                let byte = f.get(o).copied().unwrap_or(255) as u32;
                if mask_bpp == 8 { byte as u8 } else if (byte >> (bit % 8)) & 1 == 1 { 255 } else { 0 }
            };
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    // pixels twice as tall as wide (an old mode's 45 dots an inch down) are
    // made square, as Paint shows them
    let (mut out_h, mut out) = (rows, rgba);
    if square && ydpi > 0 && xdpi > ydpi && xdpi % ydpi == 0 {
        let k = (xdpi / ydpi) as usize;
        let row = (px_w * 4) as usize;
        let mut tall = Vec::with_capacity(out.len() * k);
        for r in out.chunks_exact(row) {
            for _ in 0..k {
                tall.extend_from_slice(r);
            }
        }
        out = tall;
        out_h = rows * k as u32;
    }
    let size_pt = (px_w as f64 * 72.0 / xdpi.max(1) as f64, rows as f64 * 72.0 / ydpi.max(1) as f64);
    Ok(Read { w: px_w, h: out_h, rgba: out, name, count: 1, size_pt })
}

/// A sprite (from its header on) as straight R G B A: its width, height
/// and pixels, `palette` in place of its own when given; its pixels as
/// they are, not made square
pub fn decode(s: &[u8], palette: Option<&[u32]>) -> Option<(u32, u32, Vec<u8>)> {
    read_sprite(s, palette, false).ok().map(|r| (r.w, r.h, r.rgba))
}

/// One sprite of a file: its name, its size and its premultiplied R G B A rows
pub struct Sprite<'a> {
    pub name: &'a str,
    pub w: u32,
    pub h: u32,
    pub rgba: &'a [u8],
}

/// A sprite file of these sprites, at `dpi`, from premultiplied R G B A rows
/// over white
pub fn files(sprites: &[Sprite], dpi: u32) -> Vec<u8> {
    let mut f = Vec::new();
    let word = |f: &mut Vec<u8>, v: u32| f.extend_from_slice(&v.to_le_bytes());
    let total: usize = sprites.iter().map(|s| 44 + (s.w * s.h * 4) as usize).sum();
    // the area, as a file: count, first sprite, free space
    word(&mut f, sprites.len() as u32);
    word(&mut f, 16);
    word(&mut f, (16 + total) as u32);
    for s in sprites {
        let sprite = 44 + (s.w * s.h * 4) as usize;
        word(&mut f, sprite as u32);
        let mut n = [0u8; 12];
        // Latin-1 as a sprite area has them, cut at 12 characters
        for (i, c) in rosapps_engine::text::latin1(&s.name).into_iter().take(12).enumerate() {
            n[i] = c;
        }
        f.extend_from_slice(&n);
        word(&mut f, s.w - 1); // width in words, less one: a word a pixel
        word(&mut f, s.h - 1);
        word(&mut f, 0);
        word(&mut f, 31);
        word(&mut f, 44);
        word(&mut f, 44); // no mask
        word(&mut f, (6 << 27) | (dpi << 14) | (dpi << 1) | 1); // 32 bpp at dpi
        for p in s.rgba.chunks_exact(4).take((s.w * s.h) as usize) {
            // over white: premultiplied, so c + 255 (1 - a)
            let inv = 255 - p[3] as u32;
            let c = |v: u8| (v as u32 + inv).min(255) as u8;
            f.extend_from_slice(&[c(p[0]), c(p[1]), c(p[2]), 0]);
        }
    }
    f
}

/// A sprite file of one sprite, `name`, from premultiplied R G B A rows
/// over white, at `dpi`
pub fn file(name: &str, w: u32, h: u32, rgba: &[u8], dpi: u32) -> Vec<u8> {
    make(name, w, h, rgba, dpi, false)
}

/// The same, with a mask (one bit a pixel, set where it is more than half
/// opaque) if any of it is see-through: for a picture in a Draw file,
/// which shows what is under it there
pub fn file_masked(name: &str, w: u32, h: u32, rgba: &[u8], dpi: u32) -> Vec<u8> {
    let clear = rgba.chunks_exact(4).any(|p| p[3] < 128);
    make(name, w, h, rgba, dpi, clear)
}

fn make(name: &str, w: u32, h: u32, rgba: &[u8], dpi: u32, masked: bool) -> Vec<u8> {
    let image = (w * h * 4) as usize;
    let mask_row = w.div_ceil(32) as usize * 4;
    let mask = if masked { mask_row * h as usize } else { 0 };
    let sprite = 44 + image + mask;
    let mut f = Vec::with_capacity(12 + sprite);
    let word = |f: &mut Vec<u8>, v: u32| f.extend_from_slice(&v.to_le_bytes());
    // the area, as a file: count, first sprite, free space
    word(&mut f, 1);
    word(&mut f, 16);
    word(&mut f, (16 + sprite) as u32);
    word(&mut f, sprite as u32);
    let mut n = [0u8; 12];
    for (i, c) in rosapps_engine::text::latin1(name).into_iter().take(12).enumerate() {
        n[i] = c.to_ascii_lowercase();
    }
    f.extend_from_slice(&n);
    word(&mut f, w - 1); // width in words, less one: a word a pixel
    word(&mut f, h - 1);
    word(&mut f, 0);
    word(&mut f, 31);
    word(&mut f, 44);
    word(&mut f, if masked { 44 + image as u32 } else { 44 }); // the mask, or none
    word(&mut f, (6 << 27) | (dpi << 14) | (dpi << 1) | 1); // 32 bpp at dpi
    for p in rgba.chunks_exact(4).take((w * h) as usize) {
        // over white: premultiplied, so c + 255 (1 - a)
        let inv = 255 - p[3] as u32;
        let c = |v: u8| (v as u32 + inv).min(255) as u8;
        f.extend_from_slice(&[c(p[0]), c(p[1]), c(p[2]), 0]);
    }
    if masked {
        // each row a whole number of words, the leftmost pixel bit 0
        for y in 0..h as usize {
            let mut row = vec![0u8; mask_row];
            for x in 0..w as usize {
                if rgba[(y * w as usize + x) * 4 + 3] >= 128 {
                    row[x / 8] |= 1 << (x % 8);
                }
            }
            f.extend_from_slice(&row);
        }
    }
    f
}

/// A sprite file of one sprite from straight R G B A: 32 bits a pixel, or
/// (`colours256`) 256 colours with a palette made for it; a one-bit mask
/// when anything is clear
pub fn write(name: &str, w: u32, h: u32, rgba: &[u8], colours256: bool) -> Vec<u8> {
    let n = (w * h) as usize;
    let rgba = &rgba[..n * 4];
    let masked = rgba.chunks_exact(4).any(|p| p[3] < 128);
    // the palette, and each pixel's place in it
    let (palette, index): (Vec<[u8; 3]>, Vec<u8>) = if colours256 {
        // 256 colours or fewer: those, exactly; more: a palette learnt from
        // what shows (NeuQuant, every pixel looked at in a small picture)
        let mut seen: std::collections::HashMap<[u8; 3], u8> = std::collections::HashMap::new();
        for p in rgba.chunks_exact(4).filter(|p| p[3] >= 128) {
            let c = [p[0], p[1], p[2]];
            if !seen.contains_key(&c) {
                if seen.len() == 256 {
                    break;
                }
                let n = seen.len() as u8;
                seen.insert(c, n);
            }
        }
        let few = rgba.chunks_exact(4).filter(|p| p[3] >= 128).all(|p| seen.contains_key(&[p[0], p[1], p[2]]));
        if few {
            let mut pal = vec![[0u8; 3]; seen.len().max(1)];
            for (c, i) in &seen {
                pal[*i as usize] = *c;
            }
            let idx = rgba.chunks_exact(4).map(|p| seen.get(&[p[0], p[1], p[2]]).copied().unwrap_or(0)).collect();
            (pal, idx)
        } else {
            let shown: Vec<u8> = rgba.chunks_exact(4).filter(|p| p[3] >= 128).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            let q = color_quant::NeuQuant::new(if shown.len() < 400_000 { 1 } else { 10 }, 256, &shown);
            let map = q.color_map_rgb();
            let pal: Vec<[u8; 3]> = map.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
            // Floyd-Steinberg: each pixel's error carried on to those after
            // it, so smooth shading stays smooth rather than in contours
            let (wu, hu) = (w as usize, h as usize);
            let mut err = vec![[0f32; 3]; wu * 2];
            let mut idx = vec![0u8; wu * hu];
            for y in 0..hu {
                let (cur, next) = err.split_at_mut(wu);
                let (cur, next) = if y % 2 == 0 { (cur, next) } else { (next, cur) };
                next.iter_mut().for_each(|e| *e = [0.0; 3]);
                for x in 0..wu {
                    let p = &rgba[(y * wu + x) * 4..(y * wu + x) * 4 + 4];
                    if p[3] < 128 {
                        continue;
                    }
                    let want: [f32; 3] = std::array::from_fn(|k| (p[k] as f32 + cur[x][k]).clamp(0.0, 255.0));
                    let i = q.index_of(&[want[0] as u8, want[1] as u8, want[2] as u8, 255]);
                    idx[y * wu + x] = i as u8;
                    let got = pal[i];
                    for k in 0..3 {
                        let e = want[k] - got[k] as f32;
                        if x + 1 < wu {
                            cur[x + 1][k] += e * 7.0 / 16.0;
                        }
                        if x > 0 {
                            next[x - 1][k] += e * 3.0 / 16.0;
                        }
                        next[x][k] += e * 5.0 / 16.0;
                        if x + 1 < wu {
                            next[x + 1][k] += e / 16.0;
                        }
                    }
                }
            }
            (pal, idx)
        }
    } else {
        (Vec::new(), Vec::new())
    };
    let (row, bpp_type) = if colours256 { ((w as usize + 3) / 4 * 4, 4u32) } else { (w as usize * 4, 6u32) };
    let mask_row = (w as usize + 31) / 32 * 4;
    // a full 256 entries, as programs before RISC OS 3.5 expect of 256 colours
    let mut palette = palette;
    if colours256 {
        palette.resize(256, [0, 0, 0]);
    }
    let pal_bytes = palette.len() * 8;
    let image_at = 44 + pal_bytes;
    let mask_at = image_at + row * h as usize;
    let size = mask_at + if masked { mask_row * h as usize } else { 0 };
    let mut f = Vec::with_capacity(12 + size);
    let put = |f: &mut Vec<u8>, v: u32| f.extend_from_slice(&v.to_le_bytes());
    // the area, as a file: count, first sprite, free space
    put(&mut f, 1);
    put(&mut f, 16);
    put(&mut f, (16 + size) as u32);
    // the sprite
    put(&mut f, size as u32);
    let mut nm = [0u8; 12];
    for (i, c) in name.bytes().filter(|c| c.is_ascii_graphic()).take(12).enumerate() {
        nm[i] = c.to_ascii_lowercase();
    }
    f.extend_from_slice(&nm);
    put(&mut f, (row / 4) as u32 - 1);
    put(&mut f, h - 1);
    put(&mut f, 0);
    // the last bit used in the last word of a row
    let last = if colours256 { ((w as usize - 1) % 4) as u32 * 8 + 7 } else { 31 };
    put(&mut f, last);
    put(&mut f, image_at as u32);
    put(&mut f, if masked { mask_at as u32 } else { image_at as u32 });
    put(&mut f, (bpp_type << 27) | (90 << 14) | (90 << 1) | 1);
    for c in &palette {
        let v = (c[2] as u32) << 24 | (c[1] as u32) << 16 | (c[0] as u32) << 8;
        put(&mut f, v);
        put(&mut f, v);
    }
    for y in 0..h as usize {
        let start = f.len();
        for x in 0..w as usize {
            let i = y * w as usize + x;
            if colours256 {
                f.push(index[i]);
            } else {
                let p = &rgba[i * 4..i * 4 + 4];
                f.extend_from_slice(&[p[0], p[1], p[2], 0]);
            }
        }
        f.resize(start + row, 0);
    }
    if masked {
        for y in 0..h as usize {
            let mut bits = vec![0u8; mask_row];
            for x in 0..w as usize {
                if rgba[(y * w as usize + x) * 4 + 3] >= 128 {
                    bits[x / 8] |= 1 << (x % 8);
                }
            }
            f.extend_from_slice(&bits);
        }
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;


    fn picture() -> (u32, u32, Vec<u8>) {
        let (w, h) = (37u32, 5u32);
        let mut p = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let a = if x < 3 { 0 } else { 255 };
                p.extend_from_slice(&[(x * 6) as u8, (y * 50) as u8, 200, a]);
            }
        }
        (w, h, p)
    }

    #[test]
    fn a_32_bit_sprite_comes_back_as_it_went() {
        let (w, h, p) = picture();
        let f = write("test", w, h, &p, false);
        let r = read(&f).unwrap();
        assert_eq!((r.w, r.h, r.name.as_str()), (w, h, "test"));
        assert_eq!(r.rgba, p);
    }

    #[test]
    fn a_256_colour_sprite_keeps_its_mask_and_near_its_colours() {
        let (w, h, p) = picture();
        let f = write("test", w, h, &p, true);
        let r = read(&f).unwrap();
        assert_eq!((r.w, r.h), (w, h));
        for (a, b) in r.rgba.chunks_exact(4).zip(p.chunks_exact(4)) {
            assert_eq!(a[3], b[3]);
            if b[3] == 0 {
                continue; // a clear pixel's colour is nothing
            }
            for k in 0..3 {
                assert!((a[k] as i32 - b[k] as i32).abs() <= 24, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn written_and_read_back() {
        // two pixels: red opaque, and clear (premultiplied, so over white)
        let rgba = [255, 0, 0, 255, 0, 0, 0, 0];
        let f = file("Page", 2, 1, &rgba, 90);
        assert_eq!(f.len(), 12 + 44 + 8);
        assert_eq!(&f[16..20], b"page");
        let (w, h, px) = decode(&f[12..], None).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(px, vec![255, 0, 0, 255, 255, 255, 255, 255]);
        let m = file_masked("p", 2, 1, &rgba, 90);
        let (_, _, px) = decode(&m[12..], None).unwrap();
        assert_eq!(px[7], 0, "the clear pixel is masked out");
        let two = files(&[Sprite { name: "a", w: 2, h: 1, rgba: &rgba }, Sprite { name: "b", w: 2, h: 1, rgba: &rgba }], 90);
        assert_eq!(u32::from_le_bytes([two[0], two[1], two[2], two[3]]), 2);
    }
}

/// A page for the printer: a picture `w` by `h`, premultiplied R G B A,
/// whose pixels are `natural_dpi` to the inch (the desktop's 90), on a page
/// of A4 at `dpi`, white, with 15 mm margins: at its own size if that fits,
/// smaller if not, centred across the page and at the top.  The sprite
/// file a ROSAPPS engine answers "printpage" with.
pub fn page(rgba: &[u8], w: u32, h: u32, natural_dpi: u32, dpi: u32) -> Vec<u8> {
    let dpi = dpi.clamp(72, 600);
    let mm = |v: f64| (v / 25.4 * dpi as f64).round() as u32;
    let (pw, ph, margin) = (mm(210.0), mm(297.0), mm(15.0));
    let mut out = vec![0u8; (pw * ph * 4) as usize];   // premultiplied: clear is white over white
    if w > 0 && h > 0 && rgba.len() >= (w * h * 4) as usize {
        let room_w = (pw - 2 * margin) as f64;
        let room_h = (ph - 2 * margin) as f64;
        let mut s = dpi as f64 / natural_dpi.max(1) as f64;
        s = s.min(room_w / w as f64).min(room_h / h as f64);
        let (dw, dh) = ((w as f64 * s).floor() as u32, (h as f64 * s).floor() as u32);
        let x0 = (pw - dw) / 2;
        let y0 = margin;
        for y in 0..dh {
            let sy = ((y as f64 / s) as u32).min(h - 1);
            for x in 0..dw {
                let sx = ((x as f64 / s) as u32).min(w - 1);
                let si = ((sy * w + sx) * 4) as usize;
                let di = (((y0 + y) * pw + x0 + x) * 4) as usize;
                out[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
            }
        }
    }
    file("page", pw, ph, &out, dpi)
}
