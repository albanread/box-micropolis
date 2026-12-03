// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// buffer -- the picture the broker shares, descriptor 4, mapped.  The
// broker makes it again when the page changes size, so an engine maps it
// afresh at each `page` line.  Every copy is checked against the mapping's
// length: a page line the engine has not yet seen must not send a copy
// past the end.

/// The broker's picture, mapped
pub struct Buffer {
    base: *mut u8,
    len: usize,
}

impl Buffer {
    /// Descriptor 4, mapped whole; None if it is not there or is empty
    pub fn map() -> Option<Buffer> {
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(4, &mut st) } != 0 || st.st_size <= 0 {
            return None;
        }
        let len = st.st_size as usize;
        let p = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, 4, 0) };
        if p == libc::MAP_FAILED {
            return None;
        }
        Some(Buffer { base: p as *mut u8, len })
    }

    /// Its length in bytes
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The mapping's first byte, for an engine that lays out a block of its
    /// own in the buffer (!Micropolis's tile map, which the presenter
    /// reads); it must keep within `len`
    pub fn base(&self) -> *mut u8 {
        self.base
    }

    /// Bytes into the buffer at `offset`, if they fit
    pub fn put(&self, px: &[u8], offset: usize) {
        if offset + px.len() <= self.len {
            unsafe { std::ptr::copy_nonoverlapping(px.as_ptr(), self.base.add(offset), px.len()) };
        }
    }

    /// Rows `y0..y1` of a picture `w` pixels wide (4 bytes a pixel), into
    /// the buffer at `offset`, the picture's rows the buffer's
    pub fn rows(&self, px: &[u8], w: usize, offset: usize, y0: usize, y1: usize) {
        let row = w * 4;
        if row == 0 || y1 <= y0 || offset + y1 * row > self.len || y1 * row > px.len() {
            return;
        }
        unsafe { std::ptr::copy_nonoverlapping(px[y0 * row..].as_ptr(), self.base.add(offset + y0 * row), (y1 - y0) * row) };
    }

    /// The same, from a frame's words
    pub fn rows32(&self, px: &[u32], w: usize, offset: usize, y0: usize, y1: usize) {
        self.rows(words_as_bytes(px), w, offset, y0, y1)
    }

    /// The rectangle `x0..x1`, `y0..y1` of a picture `w` pixels wide into
    /// the same place in the buffer: only the columns that changed, so
    /// that a few squares cost a few squares
    pub fn rect(&self, px: &[u8], w: usize, offset: usize, (x0, y0, x1, y1): (usize, usize, usize, usize)) {
        let row = w * 4;
        if offset + y1 * row > self.len || x1 > w || x1 <= x0 || y1 * row > px.len() {
            return;
        }
        for y in y0..y1 {
            let at = y * row + x0 * 4;
            unsafe { std::ptr::copy_nonoverlapping(px[at..].as_ptr(), self.base.add(offset + at), (x1 - x0) * 4) };
        }
    }

    /// A rectangle `w` x `h` of pixels of its own (`px`, packed, row by
    /// row) into the buffer's picture, `pw` wide, with its top left at
    /// `x0`, `y0`
    pub fn patch(&self, px: &[[u8; 4]], pw: usize, offset: usize, (x0, y0): (usize, usize), (w, h): (usize, usize)) {
        let row = pw * 4;
        if w == 0 || h == 0 || px.len() < w * h {
            return;
        }
        for y in 0..h {
            let dst = offset + (y0 + y) * row + x0 * 4;
            if dst + w * 4 > self.len {
                return;
            }
            unsafe { std::ptr::copy_nonoverlapping(px[y * w..].as_ptr() as *const u8, self.base.add(dst), w * 4) };
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.base as *mut libc::c_void, self.len) };
    }
}

/// A frame's words as the bytes they are in memory (&AABBGGRR words are
/// R G B A bytes on these little-endian processors)
pub fn words_as_bytes(px: &[u32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(px.as_ptr() as *const u8, px.len() * 4) }
}
