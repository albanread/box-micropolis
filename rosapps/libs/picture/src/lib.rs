// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// rosapps-picture -- pictures for ROSAPPS' engines.
//
// sprite   RISC OS sprite files (&FF9): read, whatever kind of sprite, and
//          written, 32 bits a pixel or 256 colours
// drawing  a drawing (SVG) in a program that shows only pictures: drawn
//          into a PNG, with the SVG itself kept in the PNG (an iTXt chunk),
//          so that it goes wherever the picture goes and can be edited again
// png      a picture handed to another program to edit (over OLE) as PNG,
//          and a blank one to paint on
// load     any picture file (PNG, JPEG, GIF, BMP or WebP, whatever its
//          name says: HostFS gives a file a type as ",c85" rather than
//          ".jpg") as premultiplied R G B A, and drawn into a page

pub mod drawing;
pub mod sprite;

use std::path::Path;

/// A picture as an engine keeps it
pub struct Picture {
    /// Its own size, in its own pixels: what a layout sets it at
    pub natural: (u32, u32),
    /// The pixels kept (at most `keep_max` a side), premultiplied R G B A,
    /// top row first
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// A picture file, whatever kind it is (its contents say, not its name),
/// made no bigger than `keep_max` a side
pub fn load(path: &Path, keep_max: u32) -> Option<Picture> {
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    Some(from_image(img, keep_max))
}

/// The same, from the file's bytes
pub fn from_bytes(bytes: &[u8], keep_max: u32) -> Option<Picture> {
    Some(from_image(image::load_from_memory(bytes).ok()?, keep_max))
}

fn from_image(img: image::DynamicImage, keep_max: u32) -> Picture {
    let natural = (img.width(), img.height());
    let img = if natural.0 > keep_max || natural.1 > keep_max { img.thumbnail(keep_max, keep_max) } else { img };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut px = rgba.into_raw();
    premultiply(&mut px);
    Picture { natural, w, h, px }
}

/// Straight R G B A made premultiplied, in place
pub fn premultiply(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
}

/// A picture as PNG: a PNG as it is, anything else this reads converted
/// (a photograph's JPEG grows, but nothing is lost from it on the way)
pub fn png_of(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(bytes.to_vec());
    }
    let img = image::load_from_memory(bytes).ok()?;
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some(out)
}

/// A sprite file's first sprite as PNG
pub fn png_of_sprite(file: &[u8]) -> Option<Vec<u8>> {
    let r = sprite::read(file).ok()?;
    let img = image::RgbaImage::from_raw(r.w, r.h, r.rgba)?;
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some(out)
}

/// A white picture `w` by `h` pixels, as PNG: a new painting
pub fn blank_png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(w.max(1), h.max(1), image::Rgba([255, 255, 255, 255]));
    let mut out = Vec::new();
    let _ = image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png);
    out
}

#[cfg(test)]
mod png_tests {
    #[test]
    fn a_blank_painting_is_a_png_and_stays_one() {
        let b = super::blank_png(40, 30);
        assert_eq!(super::png_of(&b), Some(b.clone()));
        let p = super::from_bytes(&b, 100).unwrap();
        assert_eq!((p.w, p.h), (40, 30));
    }
}

/// Whether a file is a picture this can read
pub fn is_picture(path: &Path) -> bool {
    image::ImageReader::open(path)
        .ok()
        .and_then(|r| r.with_guessed_format().ok())
        .is_some_and(|r| r.format().is_some())
}

/// A picture put into a painted page's pixels (premultiplied R G B A, `dw`
/// wide), filling the rectangle x, y, w, h and kept inside `clip` (x0, y0,
/// x1, y1).  Each pixel is the average of the picture's pixels under it, so
/// a large photograph made small stays smooth.
#[allow(clippy::too_many_arguments)]
pub fn blit(dst: &mut [u8], dw: usize, dh: usize, p: &Picture, x: f32, y: f32, w: f32, h: f32, clip: [f32; 4]) {
    if w < 1.0 || h < 1.0 || p.w == 0 || p.h == 0 {
        return;
    }
    let x0 = x.max(clip[0]).max(0.0).floor() as usize;
    let y0 = y.max(clip[1]).max(0.0).floor() as usize;
    let x1 = (x + w).min(clip[2]).min(dw as f32).ceil().max(0.0) as usize;
    let y1 = (y + h).min(clip[3]).min(dh as f32).ceil().max(0.0) as usize;
    let (sx, sy) = (p.w as f32 / w, p.h as f32 / h);
    let span = |d: usize, o: f32, s: f32, n: u32| {
        let a = (((d as f32 - o) * s).floor().max(0.0) as u32).min(n - 1);
        let b = ((((d as f32 + 1.0 - o) * s).ceil()) as u32).clamp(a + 1, n);
        (a, b)
    };
    for dy in y0..y1 {
        let (ya, yb) = span(dy, y, sy, p.h);
        for dx in x0..x1 {
            let (xa, xb) = span(dx, x, sx, p.w);
            let mut sum = [0u32; 4];
            for yy in ya..yb {
                let row = (yy * p.w) as usize * 4;
                for xx in xa..xb {
                    let i = row + xx as usize * 4;
                    for k in 0..4 {
                        sum[k] += p.px[i + k] as u32;
                    }
                }
            }
            let n = (yb - ya) * (xb - xa);
            let s: [u32; 4] = std::array::from_fn(|k| sum[k] / n);
            let o = (dy * dw + dx) * 4;
            if o + 4 > dst.len() {
                continue;
            }
            let keep = 255 - s[3];
            for k in 0..4 {
                dst[o + k] = (s[k] + (dst[o + k] as u32 * keep + 127) / 255).min(255) as u8;
            }
        }
    }
}
