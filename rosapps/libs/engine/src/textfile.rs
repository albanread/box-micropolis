// SPDX-License-Identifier: MIT
//
// textfile -- a text file's bytes as text, and how it goes back (design 67).
// Text is UTF-8 with \n in memory.  A file is UTF-8 or RISC OS Latin-1 (never
// Windows-1252: &8C is an ellipsis here, as !Edit has it), or UTF-16 if a
// mark says so; it saves in the form it came in.  New files are UTF-8, no
// mark, LF.

use crate::text::{from_acorn, to_acorn};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Encoding {
    #[default]
    Utf8,
    Latin1,
    Utf16Le,
    Utf16Be,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ends {
    #[default]
    Lf,
    CrLf,
    Cr,
}

/// How a file was written: as it goes back.  The default is a new file's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Form {
    pub enc: Encoding,
    pub bom: bool,
    pub ends: Ends,
}

/// A text file read
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFile {
    pub text: String,
    pub form: Form,
    /// For the user: what was mended on reading it
    pub note: Option<String>,
}

/// The characters of a text its file's form cannot hold, the first few
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lossy {
    pub chars: Vec<char>,
}

/// How long the good UTF-8 character at b[0] is; 0 if it is not one
fn good(b: &[u8]) -> usize {
    match b.first() {
        Some(&c) if c < 0x80 => 1,
        Some(_) => {
            let n = (2..=4).find(|&n| b.len() >= n && std::str::from_utf8(&b[..n]).is_ok());
            n.unwrap_or(0)
        }
        None => 0,
    }
}

fn acorn(c: u8) -> char {
    from_acorn(c as u32).unwrap_or('?')
}

/// A file's bytes as text and the form they came in
pub fn read(bytes: &[u8]) -> TextFile {
    let mut note = None;
    let (text, enc, bom) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8, true)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (from_utf16(rest, u16::from_le_bytes), Encoding::Utf16Le, true)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (from_utf16(rest, u16::from_be_bytes), Encoding::Utf16Be, true)
    } else {
        match std::str::from_utf8(bytes) {
            Ok(t) => (t.to_string(), Encoding::Utf8, false),
            Err(_) => {
                // more good characters of two bytes or more than bad bytes
                // is a UTF-8 file with damage; otherwise it is Latin-1
                let (mut multi, mut bad) = (0, 0);
                let mut i = 0;
                while i < bytes.len() {
                    match good(&bytes[i..]) {
                        0 => {
                            bad += 1;
                            i += 1;
                        }
                        n => {
                            multi += (n > 1) as usize;
                            i += n;
                        }
                    }
                }
                if multi > bad {
                    let mut o = String::with_capacity(bytes.len());
                    let mut i = 0;
                    while i < bytes.len() {
                        match good(&bytes[i..]) {
                            0 => {
                                o.push(acorn(bytes[i]));
                                i += 1;
                            }
                            n => {
                                o.push_str(std::str::from_utf8(&bytes[i..i + n]).unwrap_or(""));
                                i += n;
                            }
                        }
                    }
                    note = Some(format!("{bad} of this UTF-8 file's bytes were not UTF-8, and have been read as RISC OS Latin-1."));
                    (o, Encoding::Utf8, false)
                } else {
                    (bytes.iter().map(|&c| acorn(c)).collect(), Encoding::Latin1, false)
                }
            }
        }
    };
    let (text, ends) = lf_only(text);
    TextFile { text, form: Form { enc, bom, ends }, note }
}

/// Text with its line ends made \n, and the commonest of them
fn lf_only(t: String) -> (String, Ends) {
    if !t.contains('\r') {
        return (t, Ends::Lf);
    }
    let crlf = t.matches("\r\n").count();
    let cr = t.matches('\r').count() - crlf;
    let lf = t.matches('\n').count() - crlf;
    let ends = if crlf >= lf && crlf >= cr {
        Ends::CrLf
    } else if cr > lf {
        Ends::Cr
    } else {
        Ends::Lf
    };
    (t.replace("\r\n", "\n").replace('\r', "\n"), ends)
}

fn from_utf16(b: &[u8], word: fn([u8; 2]) -> u16) -> String {
    let words = b.chunks_exact(2).map(|c| word([c[0], c[1]]));
    char::decode_utf16(words).map(|c| c.unwrap_or('\u{FFFD}')).collect()
}

/// The text as a file of this form; Lossy if the form cannot hold it all
pub fn write(text: &str, form: &Form) -> Result<Vec<u8>, Lossy> {
    if form.enc == Encoding::Latin1 {
        let mut chars: Vec<char> = Vec::new();
        for c in text.chars().filter(|&c| to_acorn(c).is_none()) {
            if !chars.contains(&c) {
                chars.push(c);
                if chars.len() == 5 {
                    break;
                }
            }
        }
        if !chars.is_empty() {
            return Err(Lossy { chars });
        }
    }
    Ok(write_lossy(text, form))
}

/// The same, what the form cannot hold written as '?'
pub fn write_lossy(text: &str, form: &Form) -> Vec<u8> {
    let owned;
    let t = match form.ends {
        Ends::Lf => text,
        Ends::CrLf => {
            owned = text.replace('\n', "\r\n");
            &owned
        }
        Ends::Cr => {
            owned = text.replace('\n', "\r");
            &owned
        }
    };
    match form.enc {
        Encoding::Utf8 => {
            let mut o = Vec::with_capacity(t.len() + 3);
            if form.bom {
                o.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            }
            o.extend_from_slice(t.as_bytes());
            o
        }
        Encoding::Latin1 => crate::text::latin1(t),
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let be = form.enc == Encoding::Utf16Be;
            let word = |w: u16| if be { w.to_be_bytes() } else { w.to_le_bytes() };
            let mut o = Vec::with_capacity(t.len() * 2 + 2);
            if form.bom {
                o.extend_from_slice(&word(0xFEFF));
            }
            for w in t.encode_utf16() {
                o.extend_from_slice(&word(w));
            }
            o
        }
    }
}

/// The question an engine asks before a save that would lose characters:
/// the shell's "question" line, its answer "answer lossy ACTION"
pub fn lossy_question(l: &Lossy) -> String {
    // by number: a desktop in Latin-1 could show them only as "?"
    let some: Vec<String> = l.chars.iter().map(|c| format!("U+{:04X}", *c as u32)).collect();
    format!(
        "question lossy|Save|This file is in RISC OS Latin-1, which cannot hold all of it ({} ...). Save it as UTF-8 to keep them, or replace them with a question mark.|Save as UTF-8,Replace with ?,Cancel",
        some.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back(b: &[u8]) {
        let f = read(b);
        assert_eq!(write(&f.text, &f.form).unwrap(), b, "{:?}", f.form);
    }

    #[test]
    fn utf8_and_latin1() {
        let f = read("caf\u{e9} \u{4E2D}\n".as_bytes());
        assert_eq!((f.text.as_str(), f.form), ("caf\u{e9} \u{4E2D}\n", Form::default()));
        let f = read(b"caf\xe9 \x8c \x94q\x95\n");
        assert_eq!(f.text, "caf\u{e9} \u{2026} \u{201C}q\u{201D}\n");
        assert_eq!(f.form.enc, Encoding::Latin1);
        assert_eq!(f.note, None);
        back(b"caf\xe9 \x8c \x94q\x95\n");
    }

    #[test]
    fn marks_and_ends() {
        let f = read(b"\xEF\xBB\xBFa\r\nb\r\n");
        assert_eq!(f.text, "a\nb\n");
        assert_eq!(f.form, Form { enc: Encoding::Utf8, bom: true, ends: Ends::CrLf });
        back(b"\xEF\xBB\xBFa\r\nb\r\n");
        back(b"a\rb\rc");
        back(b"\xFF\xFEa\x00\x2D\x4E\r\x00\n\x00");
        back(b"\xFE\xFF\x00a\x4E\x2D");
        // a mix goes back in the commonest
        let f = read(b"a\r\nb\r\nc\n");
        assert_eq!(f.form.ends, Ends::CrLf);
        assert_eq!(f.text, "a\nb\nc\n");
    }

    #[test]
    fn damage_does_not_turn_a_file_to_mojibake() {
        let f = read(b"\xC3\xA9 \xC3\xA8 \xE4\xB8\xAD and a stray \xE9 byte");
        assert_eq!(f.text, "\u{e9} \u{e8} \u{4E2D} and a stray \u{e9} byte");
        assert_eq!(f.form.enc, Encoding::Utf8);
        assert!(f.note.unwrap().starts_with("1 of"));
        // one pair that happens to look like UTF-8 in much Latin-1 does not
        let f = read(b"\xC3\xA9 \xE9 \xE8");
        assert_eq!(f.form.enc, Encoding::Latin1);
        assert_eq!(f.text, "\u{C3}\u{A9} \u{e9} \u{e8}");
    }

    #[test]
    fn lossy() {
        let form = Form { enc: Encoding::Latin1, ..Form::default() };
        assert_eq!(write("\u{e9}\u{20AC}", &form).unwrap(), b"\xE9\x80");
        let l = write("a\u{4E2D}\u{6587}\u{4E2D}", &form).unwrap_err();
        assert_eq!(l.chars, vec!['\u{4E2D}', '\u{6587}']);
        assert_eq!(write_lossy("a\u{4E2D}", &form), b"a?");
        assert!(lossy_question(&l).contains("U+4E2D U+6587"));
    }
}
