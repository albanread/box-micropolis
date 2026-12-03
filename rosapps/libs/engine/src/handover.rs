// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// handover -- the damage handshake (design 38, §9).  The engine draws into
// a frame of its own and copies the changed rows into the broker's picture
// only when the broker has said the last change was shown: the Wimp paints
// from the picture at its own safe points and must not find it half
// written.  The rows changed since are owed, and go over together.

use crate::buffer::Buffer;

#[derive(Default)]
pub struct Handover {
    /// the broker's picture, mapped at the last `page` line
    pub buf: Option<Buffer>,
    /// where the page's pixels begin in it
    pub offset: usize,
    /// rows changed and not yet copied over
    pub owed: Option<(usize, usize)>,
    /// damage sent, `shown` not yet heard
    pub waiting: bool,
}

impl Handover {
    /// A `page ... OFFSET` line: the picture mapped again (the broker may
    /// have made it anew), nothing of the old page being shown
    pub fn page(&mut self, offset: usize) {
        self.buf = Buffer::map();
        self.offset = offset;
        self.waiting = false;
    }

    /// The broker's `shown`
    pub fn shown(&mut self) {
        self.waiting = false;
    }

    /// Rows `y0..y1` changed
    pub fn owe(&mut self, y0: usize, y1: usize) {
        self.owed = Some(match self.owed {
            Some((a, z)) => (a.min(y0), z.max(y1)),
            None => (y0, y1),
        });
    }

    /// The rows owed copied over from a picture `w` wide, if the last
    /// change has been shown: the damage line to send (`damage 0 Y0 W Y1`),
    /// or None
    pub fn hand_over(&mut self, px: &[u8], w: usize) -> Option<String> {
        if self.waiting {
            return None;
        }
        let (y0, y1) = self.owed?;
        let b = self.buf.as_ref()?;
        if y1 <= y0 {
            self.owed = None;
            return None;
        }
        b.rows(px, w, self.offset, y0, y1);
        self.owed = None;
        self.waiting = true;
        Some(format!("damage 0 {y0} {w} {y1}"))
    }
}
