// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// rosapps-engine -- what every ROSAPPS engine shares (RISCOSGrandDesign
// design 38, §9).  An engine is a Linux program the ROSApps module starts
// with two descriptors:
//
//   3  a Unix stream socket: lines of text each way
//   4  the picture: a memfd laid out as a RISC OS sprite area, whose pixels
//      (32 bpp, &AABBGGRR words, top row first) begin at the offset the
//      broker gives in its `page` line
//
// link     the socket: the engine's lines out, the shell's lines in
// files    a file's name as HostFS gives it: its RISC OS type, its title
// buffer   the picture, mapped; rows or rectangles copied into it
// handover the damage handshake: what is owed, and whether the last
//          damage has been shown
// frame    a picture of the engine's own, &AABBGGRR words, and the few
//          ways the engines draw into one
// text     the shell's lines, RISC OS Latin-1, and the escapes text crosses
//          the socket in
// textfile a text file's encoding and line ends, read and kept
// chart    a chart's data as CSV, the file another program (!Ledger) edits
//          it in over OLE
// job      long jobs on threads of their own (an export, a working copy),
//          and the lines that report them: job, jobat, jobdone, jobfail,
//          jobstop
//
// Sprite files are pictures: rosapps-picture.

pub mod base64;
pub mod buffer;
pub mod chart;
pub mod files;
pub mod frame;
pub mod handover;
pub mod job;
pub mod link;
pub mod text;
pub mod textfile;

pub use buffer::Buffer;
pub use frame::Frame;
pub use handover::Handover;
pub use job::Jobs;
pub use link::Link;
