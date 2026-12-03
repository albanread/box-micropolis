// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// job -- long jobs (RISCOSGrandDesign design 60, 4.12): an export or a
// working copy runs on a thread of its own for minutes while the engine
// goes on answering the shell.  The lines:
//
//   job ID NAME              to the shell: a job has begun
//   jobat ID PERCENT TEXT    how far it is, at least once a second
//   jobdone ID PATH          it ended, and made PATH
//   jobfail ID TEXT          it ended without making anything; TEXT says
//                            why (for a job the shell stopped, why is that
//                            it was stopped)
//   jobstop ID               from the shell: the user cancelled; the job
//                            stops at its next chance and answers jobfail
//
// An engine keeps one Jobs.  It starts a job with the work to do, a
// closure given a Progress to report through and to ask whether it has
// been stopped, which returns the path it made or the words of its
// failure.  Each line the shell sends goes to Jobs::line first, which
// takes `jobstop` for itself.  At `quit` the engine calls Jobs::stop_all,
// which stops every job and waits for it, so that a job's half-made file
// is gone before the engine is.
//
// The job's lines leave on a clone of the engine's socket, each written
// whole in one call, as Link::say writes the engine's own; so the two
// never break into each other's lines.  While a job says nothing (a long
// step, the file being finished) its last `jobat` is said again every
// second.  The text is RISC OS Latin-1, as the shell's fields show it, and
// cut to fit the broker's line.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::link::Link;

/// The broker's lines are 1024 bytes at most, newline included.
const LINE_MAX: usize = 1000;

/// How often a quiet job's progress is said again.
const BEAT: Duration = Duration::from_secs(1);

/// One whole line on a socket, in one write.
fn say_whole(out: &Mutex<UnixStream>, mut line: Vec<u8>) {
    line.retain(|&b| b != b'\n' && b != b'\r');
    line.truncate(LINE_MAX);
    line.push(b'\n');
    if let Ok(mut s) = out.lock() {
        let _ = s.write_all(&line);
    }
}

/// What a job is given: where to say how far it has got, and whether it
/// has been told to stop.
pub struct Progress {
    id: u32,
    out: Arc<Mutex<UnixStream>>,
    stop: Arc<AtomicBool>,
    last: Arc<Mutex<(u32, String, Instant)>>,
}

impl Progress {
    /// How far, out of a hundred, and what is happening: said at once.
    pub fn at(&self, percent: u32, text: &str) {
        let percent = percent.min(100);
        if let Ok(mut l) = self.last.lock() {
            *l = (percent, text.to_string(), Instant::now());
        }
        say_at(&self.out, self.id, percent, text);
    }

    /// Whether the shell has asked for it to stop.
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The stop flag itself, for work that looks at it in its own way.
    pub fn stop_flag(&self) -> &AtomicBool {
        &self.stop
    }

    /// This job's number.
    pub fn id(&self) -> u32 {
        self.id
    }
}

fn say_at(out: &Mutex<UnixStream>, id: u32, percent: u32, text: &str) {
    let mut l = format!("jobat {id} {percent} ").into_bytes();
    l.extend(text.as_bytes());
    say_whole(out, l);
}

struct Running {
    id: u32,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    ended: Arc<AtomicBool>,
}

/// An engine's jobs.
pub struct Jobs {
    out: Arc<Mutex<UnixStream>>,
    next: u32,
    running: Vec<Running>,
}

impl Jobs {
    /// The jobs of the engine whose socket `link` is.
    pub fn new(link: &Link) -> std::io::Result<Jobs> {
        Ok(Jobs::on(link.out.try_clone()?))
    }

    /// The same, over a socket of its own (tests, an engine that has no Link).
    pub fn on(out: UnixStream) -> Jobs {
        Jobs { out: Arc::new(Mutex::new(out)), next: 1, running: Vec::new() }
    }

    /// Starts `work` on a thread of its own as job NAME, says `job ID
    /// NAME`, and returns ID.  When the work returns, `jobdone ID PATH` or
    /// `jobfail ID TEXT` is said.
    pub fn start<F>(&mut self, name: &str, work: F) -> std::io::Result<u32>
    where
        F: FnOnce(&Progress) -> Result<String, String> + Send + 'static,
    {
        self.tidy();
        let id = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        let stop = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let last = Arc::new(Mutex::new((0u32, String::new(), Instant::now())));
        let mut l = format!("job {id} ").into_bytes();
        l.extend(name.as_bytes());
        say_whole(&self.out, l);
        let p = Progress { id, out: self.out.clone(), stop: stop.clone(), last: last.clone() };
        let (out, ended2) = (self.out.clone(), ended.clone());
        let thread = std::thread::Builder::new().name(format!("job {id}")).spawn(move || {
            // the work on a thread of its own; this one says its progress
            // again while it is quiet, and its end
            let (done_tx, done_rx) = mpsc::channel();
            let worker = std::thread::Builder::new().name(format!("job {id} work")).spawn(move || {
                let r = work(&p);
                let _ = done_tx.send(r);
            });
            let result = match worker {
                Err(e) => Err(format!("The job could not start ({e}).")),
                Ok(worker) => {
                    let r = loop {
                        match done_rx.recv_timeout(Duration::from_millis(100)) {
                            Ok(r) => break r,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break Err("The job failed.".to_string()),
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                let again = last.lock().ok().filter(|l| l.2.elapsed() >= BEAT).map(|l| (l.0, l.1.clone()));
                                if let Some((percent, text)) = again {
                                    if let Ok(mut l) = last.lock() {
                                        l.2 = Instant::now();
                                    }
                                    say_at(&out, id, percent, &text);
                                }
                            }
                        }
                    };
                    let _ = worker.join();
                    r
                }
            };
            let line = match result {
                Ok(path) => {
                    let mut l = format!("jobdone {id} ").into_bytes();
                    l.extend(path.as_bytes());
                    l
                }
                Err(text) => {
                    let mut l = format!("jobfail {id} ").into_bytes();
                    l.extend(text.as_bytes());
                    l
                }
            };
            say_whole(&out, line);
            ended2.store(true, Ordering::Relaxed);
        });
        match thread {
            Ok(thread) => {
                self.running.push(Running { id, stop, thread: Some(thread), ended });
                Ok(id)
            }
            Err(e) => {
                let mut l = format!("jobfail {id} ").into_bytes();
                l.extend(format!("The job could not start ({e}).").as_bytes());
                say_whole(&self.out, l);
                Err(e)
            }
        }
    }

    /// One of the shell's lines: `jobstop ID` is taken here (true); any
    /// other is the engine's own (false).
    pub fn line(&mut self, line: &str) -> bool {
        let Some(rest) = line.strip_prefix("jobstop ") else { return false };
        if let Ok(id) = rest.trim().parse::<u32>() {
            self.stop(id);
        }
        true
    }

    /// Asks job `id` to stop; false if there is no such job running.
    pub fn stop(&mut self, id: u32) -> bool {
        self.tidy();
        match self.running.iter().find(|r| r.id == id) {
            Some(r) => {
                r.stop.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// How many jobs are running.
    pub fn running(&mut self) -> usize {
        self.tidy();
        self.running.len()
    }

    /// Stops every job and waits for each to end (it says jobfail).
    pub fn stop_all(&mut self) {
        for r in &self.running {
            r.stop.store(true, Ordering::Relaxed);
        }
        for r in &mut self.running {
            if let Some(t) = r.thread.take() {
                let _ = t.join();
            }
        }
        self.running.clear();
    }

    /// Forgets the jobs that have ended.
    fn tidy(&mut self) {
        let mut i = 0;
        while i < self.running.len() {
            if self.running[i].ended.load(Ordering::Relaxed) {
                let mut r = self.running.remove(i);
                if let Some(t) = r.thread.take() {
                    let _ = t.join();
                }
            } else {
                i += 1;
            }
        }
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.stop_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    fn lines(r: &mut BufReader<UnixStream>, until: &str) -> Vec<(Instant, String)> {
        let mut v = Vec::new();
        loop {
            let mut s = String::new();
            if r.read_line(&mut s).unwrap_or(0) == 0 {
                return v;
            }
            let s = s.trim_end().to_string();
            let end = s.starts_with(until);
            v.push((Instant::now(), s));
            if end {
                return v;
            }
        }
    }

    #[test]
    fn a_job_says_where_it_is_and_how_it_ended() {
        let (a, b) = UnixStream::pair().unwrap();
        let mut jobs = Jobs::on(a);
        let mut r = BufReader::new(b);
        let id = jobs
            .start("Film for YouTube", |p| {
                for k in 0..5 {
                    p.at(k * 20, &format!("{k} of 5"));
                    std::thread::sleep(Duration::from_millis(20));
                }
                // a quiet step longer than a second
                std::thread::sleep(Duration::from_millis(2300));
                Ok("/host/Films/Film.mp4".into())
            })
            .unwrap();
        let got = lines(&mut r, "jobdone");
        assert_eq!(got[0].1, format!("job {id} Film for YouTube"));
        assert_eq!(got[1].1, format!("jobat {id} 0 0 of 5"));
        assert_eq!(got.last().unwrap().1, format!("jobdone {id} /host/Films/Film.mp4"));
        // said again while quiet: never more than a second and a bit apart
        let at: Vec<&(Instant, String)> = got.iter().filter(|l| l.1.starts_with("jobat")).collect();
        assert!(at.len() >= 7, "{got:?}");
        assert!(at.windows(2).all(|w| w[1].0 - w[0].0 < Duration::from_millis(1250)));
        assert_eq!(at.last().unwrap().1, format!("jobat {id} 80 4 of 5"));
        assert_eq!(jobs.running(), 0);
    }

    #[test]
    fn a_job_stopped_says_so_and_others_go_on() {
        let (a, b) = UnixStream::pair().unwrap();
        let mut jobs = Jobs::on(a);
        let mut r = BufReader::new(b);
        let work = |p: &Progress| -> Result<String, String> {
            for k in 0..500 {
                if p.stopped() {
                    return Err("The export was stopped.".into());
                }
                p.at(k / 5, "working");
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok("made".into())
        };
        let one = jobs.start("one", work).unwrap();
        assert!(!jobs.line("export film /x"));
        assert!(jobs.line(&format!("jobstop {one}")));
        assert!(jobs.line("jobstop 999"));
        let t = Instant::now();
        let got = lines(&mut r, "jobfail");
        assert!(t.elapsed() < Duration::from_secs(1));
        assert_eq!(got.last().unwrap().1, format!("jobfail {one} The export was stopped."));
        let two = jobs.start("two", |_| Err("No room on the disc.".into())).unwrap();
        assert_ne!(one, two);
        let got = lines(&mut r, "jobfail");
        assert_eq!(got.last().unwrap().1, format!("jobfail {two} No room on the disc."));
        // stop_all waits for a running job's end
        let three = jobs.start("three", work).unwrap();
        jobs.stop_all();
        let got = lines(&mut r, "jobfail");
        assert_eq!(got.last().unwrap().1, format!("jobfail {three} The export was stopped."));
    }

    #[test]
    fn lines_stay_whole_and_utf8() {
        let (a, b) = UnixStream::pair().unwrap();
        let mut jobs = Jobs::on(a);
        let mut r = BufReader::new(b);
        let long = "x".repeat(3000);
        let id = jobs.start("Caf\u{e9}\nname", move |p| {
            p.at(150, &long);
            Err("line one\nline two".into())
        });
        let id = id.unwrap();
        let mut raw = Vec::new();
        for _ in 0..3 {
            let mut l = Vec::new();
            r.read_until(b'\n', &mut l).unwrap();
            raw.push(l);
        }
        assert_eq!(raw[0], format!("job {id} Caf\u{e9}name\n").into_bytes());
        assert!(raw[1].len() <= LINE_MAX + 1 && raw[1].starts_with(format!("jobat {id} 100 xxx").as_bytes()));
        assert_eq!(raw[2], format!("jobfail {id} line oneline two\n").into_bytes());
    }
}
