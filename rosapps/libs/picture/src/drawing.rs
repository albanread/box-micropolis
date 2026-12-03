// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// drawing -- line art in a document that shows only pictures (!Scribe's
// WordCraft, !Present's DeckCraft).  The drawing is an SVG, edited in
// !Trace; the document holds a PNG of it, drawn here, and the SVG goes
// inside that PNG as an iTXt chunk.  Word and PowerPoint, and the documents
// these programs save, keep a picture's bytes as they are, so the drawing
// travels with its picture; anything else sees a picture.

use std::io::Cursor;
use std::sync::{Arc, OnceLock};

use resvg::{tiny_skia, usvg};

/// The PNG text chunk's keyword under which the SVG is kept
pub const KEY: &str = "rosapps-drawing";

/// The most pixels a side of a drawing's picture has
const MAX_SIDE: u32 = 3000;

fn options() -> &'static usvg::Options<'static> {
    static OPTS: OnceLock<usvg::Options<'static>> = OnceLock::new();
    OPTS.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        db.set_sans_serif_family("Liberation Sans");
        db.set_serif_family("Liberation Serif");
        db.set_monospace_family("Liberation Mono");
        usvg::Options { fontdb: Arc::new(db), font_family: "Liberation Sans".into(), ..Default::default() }
    })
}

/// A drawing's size in points (its width and height, CSS pixels, as 3/4 pt)
pub fn size_pt(svg: &[u8]) -> Option<(f32, f32)> {
    let t = usvg::Tree::from_data(svg, options()).ok()?;
    Some((t.size().width() * 0.75, t.size().height() * 0.75))
}

/// The drawing as a PNG `dpi` pixels to the inch of its own size (fewer
/// for a large one), transparent round what is drawn, with the SVG inside
pub fn to_png(svg: &[u8], dpi: f32) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(svg).ok()?;
    to_png_keeping(svg, dpi, KEY, text)
}

/// The drawing as a PNG, as `to_png` makes it, but keeping `text` under
/// the keyword `key` in place of the SVG (another program's file that the
/// SVG was made from: rosapps-drawing's part)
pub fn to_png_keeping(svg: &[u8], dpi: f32, key: &str, text: &str) -> Option<Vec<u8>> {
    let tree = usvg::Tree::from_data(svg, options()).ok()?;
    let (wpt, hpt) = (tree.size().width() * 0.75, tree.size().height() * 0.75);
    let mut k = dpi / 72.0 * 0.75; // pixels a CSS pixel
    let side = tree.size().width().max(tree.size().height()) * k;
    if side > MAX_SIDE as f32 {
        k *= MAX_SIDE as f32 / side;
    }
    let (w, h) = (((wpt / 0.75) * k).round().max(1.0) as u32, ((hpt / 0.75) * k).round().max(1.0) as u32);
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut pm.as_mut());
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for p in pm.pixels() {
        let c = p.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        // its size: so many pixels a metre, for the programs that read it
        let ppm = (w as f32 / (wpt / 72.0 * 0.0254)).round() as u32;
        e.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
        e.add_itxt_chunk(key.to_string(), text.to_string()).ok()?;
        let mut wr = e.write_header().ok()?;
        wr.write_image_data(&rgba).ok()?;
    }
    Some(out)
}

/// The drawing kept in a picture, if it is one
pub fn in_png(png_bytes: &[u8]) -> Option<Vec<u8>> {
    text_in_png(png_bytes, KEY).map(String::into_bytes)
}

/// The text a PNG keeps under the keyword `key` (an iTXt chunk), if any
pub fn text_in_png(png_bytes: &[u8], key: &str) -> Option<String> {
    if !png_bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let reader = png::Decoder::new(Cursor::new(png_bytes)).read_info().ok()?;
    let chunk = reader.info().utf8_text.iter().find(|c| c.keyword == key)?.clone();
    chunk.get_text().ok()
}

/// Straight R G B A pixels as a PNG `ppm` pixels a metre (none if 0),
/// keeping `text` under the keyword `key`
pub fn rgba_png_keeping(rgba: &[u8], w: u32, h: u32, ppm: u32, key: &str, text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        if ppm > 0 {
            e.set_pixel_dims(Some(png::PixelDimensions { xppu: ppm, yppu: ppm, unit: png::Unit::Meter }));
        }
        e.add_itxt_chunk(key.to_string(), text.to_string()).ok()?;
        let mut wr = e.write_header().ok()?;
        wr.write_image_data(rgba).ok()?;
    }
    Some(out)
}

/// A blank drawing, `w` by `h` millimetres
pub fn blank(w_mm: f32, h_mm: f32) -> Vec<u8> {
    let (w, h) = (w_mm / 25.4 * 72.0, h_mm / 25.4 * 72.0);
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.2}pt\" height=\"{h:.2}pt\" viewBox=\"0 0 {w:.2} {h:.2}\"></svg>").into_bytes()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_drawing_goes_into_its_picture_and_comes_out() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100"><rect x="10" y="10" width="80" height="80" fill="#1e6fd9"/><text x="110" y="60" font-size="20">Hi</text></svg>"##;
        let png = super::to_png(svg, 144.0).unwrap();
        assert_eq!(super::in_png(&png).as_deref(), Some(&svg[..]));
        let p = crate::from_bytes(&png, 4000).unwrap();
        assert_eq!((p.w, p.h), (300, 150)); // 150 by 75 pt at 144 dpi
        let blank = super::blank(120.0, 80.0);
        assert!(super::in_png(&super::to_png(&blank, 100.0).unwrap()).is_some());
        assert!(super::in_png(&super::blank_free()).is_none());
    }
}

#[cfg(test)]
fn blank_free() -> Vec<u8> {
    crate::blank_png(4, 4)
}
