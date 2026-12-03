// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// link -- the broker's socket, descriptor 3.  Lines go out whole, each
// with its newline; the shell's lines come in through `input`.

use std::io::{BufReader, Write};
use std::os::unix::io::FromRawFd;
use std::os::unix::net::UnixStream;

/// The socket's writing half, and the means to say a line on it
pub struct Link {
    pub out: UnixStream,
}

impl Link {
    /// The socket the broker gave, descriptor 3: the writing half, and a
    /// buffered reader of the shell's lines
    pub fn connect() -> (Link, BufReader<UnixStream>) {
        let sock = unsafe { UnixStream::from_raw_fd(3) };
        let out = sock.try_clone().expect("the socket");
        (Link { out }, BufReader::new(sock))
    }

    /// The socket itself, unbuffered: for an engine that reads it its own way
    pub fn socket() -> UnixStream {
        unsafe { UnixStream::from_raw_fd(3) }
    }

    /// One line to the shell (its newline added)
    pub fn say(&mut self, s: &str) {
        say(&mut self.out, s);
    }
}

/// One line on a socket, its newline added; a broken socket is not an
/// error here (the read side sees the end).  The line goes in one write,
/// so that a job's lines on another thread (job.rs) never break into it.
pub fn say(out: &mut UnixStream, s: &str) {
    let mut line = Vec::with_capacity(s.len() + 1);
    line.extend_from_slice(s.as_bytes());
    line.push(b'\n');
    let _ = out.write_all(&line);
}
