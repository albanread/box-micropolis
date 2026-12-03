// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// text -- the shell's lines, and RISC OS Latin-1, the alphabet the desktop
// and its older files are in.  Every line to and from the shell is UTF-8
// (design 67): the shell converts to and from the desktop's alphabet.  Text
// in pieces (the clipboard) is escaped, since the broker's lines are 1024
// bytes at most and may not hold a newline.

/// A typed character from &80 up, in the `key` line: this flag and its code
/// point, which is then not mistaken for a function key (&100-&1FF).  As low
/// as a code point allows, since some engines read a line's numbers as f32.
pub const CHAR: u32 = 0x20_0000;

/// The character a `key` line's code types, if it types one
pub fn typed(code: u32) -> Option<char> {
    let c = if code & CHAR != 0 {
        char::from_u32(code & !CHAR)
    } else if code < 0x80 {
        char::from_u32(code)
    } else {
        None
    };
    c.filter(|c| !c.is_control())
}

/// RISC OS Latin-1's own characters in &80-&9F (PRM 3, the Latin1
/// alphabet); &A0-&FF are ISO 8859-1's
pub const ACORN: [(u8, char); 29] = [
    (0x80, '\u{20AC}'), (0x81, '\u{0174}'), (0x82, '\u{0175}'), (0x85, '\u{0176}'), (0x86, '\u{0177}'),
    (0x88, '\u{21E6}'), (0x89, '\u{21E8}'), (0x8A, '\u{21E9}'), (0x8B, '\u{21E7}'),
    (0x8C, '\u{2026}'), (0x8D, '\u{2122}'), (0x8E, '\u{2030}'), (0x8F, '\u{2022}'),
    (0x90, '\u{2018}'), (0x91, '\u{2019}'), (0x92, '\u{2039}'), (0x93, '\u{203A}'), (0x94, '\u{201C}'),
    (0x95, '\u{201D}'), (0x96, '\u{201E}'), (0x97, '\u{2013}'), (0x98, '\u{2014}'), (0x99, '\u{2212}'),
    (0x9A, '\u{0152}'), (0x9B, '\u{0153}'), (0x9C, '\u{2020}'), (0x9D, '\u{2021}'), (0x9E, '\u{FB01}'),
    (0x9F, '\u{FB02}'),
];

/// A RISC OS Latin-1 character code as the character it is
pub fn from_acorn(c: u32) -> Option<char> {
    match c {
        0x80..=0x9F => ACORN.iter().find(|a| a.0 as u32 == c).map(|a| a.1),
        c => char::from_u32(c),
    }
}

/// A character's RISC OS Latin-1 code, if it has one
pub fn to_acorn(c: char) -> Option<u8> {
    let n = c as u32;
    if n < 0x80 || (0xA0..0x100).contains(&n) {
        Some(n as u8)
    } else {
        ACORN.iter().find(|a| a.1 == c).map(|a| a.0)
    }
}

/// Text for the desktop, as RISC OS Latin-1 bytes ('?' for what it has not)
pub fn latin1(t: &str) -> Vec<u8> {
    t.chars().map(|c| to_acorn(c).unwrap_or(b'?')).collect()
}

/// The same, or None if any character has no Latin-1 code
pub fn latin1_strict(t: &str) -> Option<Vec<u8>> {
    t.chars().map(to_acorn).collect()
}

/// RISC OS Latin-1 bytes as text
pub fn from_latin1(b: &[u8]) -> String {
    b.iter().map(|&c| from_acorn(c as u32).unwrap_or('?')).collect()
}

/// The next of the shell's lines as text, without its line ending; None at
/// the end of the socket.  A line that is not good text cannot stop an
/// engine: what cannot be read becomes U+FFFD.
pub fn read_line<R: std::io::BufRead>(input: &mut R) -> Option<String> {
    let mut raw = Vec::new();
    match input.read_until(b'\n', &mut raw) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(whole_line(&raw)),
    }
}

/// A line as read, its ending still on it, as text
pub fn whole_line(raw: &[u8]) -> String {
    let mut n = raw.len();
    while n > 0 && (raw[n - 1] == b'\n' || raw[n - 1] == b'\r') {
        n -= 1;
    }
    String::from_utf8_lossy(&raw[..n]).into_owned()
}

/// The nearest character boundary at or before byte `i` of `s`
pub fn on_char(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// How many cells of a fixed-width text a character takes: none for what
/// marks the character before it, two for what East Asian text sets wide
pub fn cells(c: char) -> usize {
    match c as u32 {
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x200B..=0x200F | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0xFEFF => 0,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F | 0x1F900..=0x1F9FF | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

/// Where needle is in hay, as bytes of hay, not overlapping: exactly, or with
/// case folded by Unicode's rules (É finds é).  Folding can change a text's
/// length (ß, İ), so what is found is mapped back, and a match that does not
/// begin and end with whole characters of hay is no match.
pub fn find_all(hay: &str, needle: &str, case: bool) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    if case {
        return hay.match_indices(needle).map(|(i, m)| (i, i + m.len())).collect();
    }
    let needle: String = needle.chars().flat_map(char::to_lowercase).collect();
    let mut folded = String::with_capacity(hay.len());
    // each character of hay: where it is in folded, and in hay
    let mut at: Vec<(usize, usize)> = Vec::with_capacity(hay.len());
    for (i, c) in hay.char_indices() {
        at.push((folded.len(), i));
        folded.extend(c.to_lowercase());
    }
    at.push((folded.len(), hay.len()));
    let orig = |f: usize| at.binary_search_by_key(&f, |p| p.0).ok().map(|k| at[k].1);
    let mut out = Vec::new();
    for (i, m) in folded.match_indices(&needle) {
        if let (Some(lo), Some(hi)) = (orig(i), orig(i + m.len())) {
            out.push((lo, hi));
        }
    }
    out
}

/// Text for the shell, one line: newlines \\n, tabs \\t, backslash \\\\, the
/// other controls left out
pub fn escape(t: &str) -> String {
    let mut o = String::new();
    for c in t.chars() {
        match c {
            '\\' => o += "\\\\",
            '\n' | '\r' | '\u{2029}' | '\u{2028}' | '\u{b}' => o += "\\n",
            '\t' => o += "\\t",
            c if c.is_control() => {}
            c => o.push(c),
        }
    }
    o
}

/// Text for the shell's clipboard lines: escaped, in pieces of about 600
/// bytes that fit a line, an escape never split; a return and newline
/// together are one newline
pub fn pieces(t: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut piece = String::new();
    let mut b = [0u8; 4];
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        if !(c == '\r' && it.peek() == Some(&'\n')) {
            piece += &escape(c.encode_utf8(&mut b));
        }
        if piece.len() >= 600 {
            out.push(std::mem::take(&mut piece));
        }
    }
    if !piece.is_empty() {
        out.push(piece);
    }
    out
}

/// What `escape` made, as the text it was
pub fn unescape(t: &str) -> String {
    let mut o = String::new();
    let mut it = t.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('n') => o.push('\n'),
            Some('t') => o.push('\t'),
            Some('x') => {
                let h: String = it.by_ref().take(2).collect();
                if let Some(ch) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) {
                    o.push(ch);
                }
            }
            Some(c) => o.push(c),
            None => {}
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let t = "caf\u{e9} \u{2018}quoted\u{2019} \u{20AC}5 \u{2026}\nnext\tline \\ \u{4E00}";
        assert_eq!(unescape(&escape(t)), t);
        assert_eq!(escape("\u{4E00}\n"), "\u{4E00}\\n");
        assert_eq!(latin1("\u{e9}\u{2122}\u{4E00}"), vec![0xE9, 0x8D, b'?']);
        assert_eq!(from_latin1(&[0x41, 0x8C, 0xE9]), "A\u{2026}\u{e9}");
        assert_eq!(latin1_strict("ok\u{4E00}"), None);
        let long = "a\u{e9}\u{4E00}".repeat(400) + "\r\n\r";
        let p = pieces(&long);
        assert!(p.len() > 1 && p.iter().all(|x| x.len() < 610));
        assert_eq!(unescape(&p.concat()), "a\u{e9}\u{4E00}".repeat(400) + "\n\n");
    }

    #[test]
    fn cell_widths() {
        assert_eq!(cells('a'), 1);
        assert_eq!(cells('\u{e9}'), 1);
        assert_eq!(cells('\u{301}'), 0);
        assert_eq!(cells('\u{4E2D}'), 2);
        assert_eq!(cells('\u{AC00}'), 2);
        assert_eq!(cells('\u{1F600}'), 2);
        assert_eq!(cells('\u{3A9}'), 1);
    }

    #[test]
    fn folded() {
        assert_eq!(find_all("caf\u{c9} caf\u{e9}", "CAF\u{e9}", false), vec![(0, 5), (6, 11)]);
        assert_eq!(find_all("caf\u{c9} caf\u{e9}", "caf\u{e9}", true), vec![(6, 11)]);
        // what folds longer does not misplace what comes after it
        assert_eq!(find_all("\u{130}x\u{130}y", "Y", false), vec![(5, 6)]);
        // nor is half of it a match
        assert_eq!(find_all("\u{130}x", "\u{307}", false), vec![]);
        assert_eq!(find_all("a", "", false), vec![]);
    }

    #[test]
    fn keys() {
        assert_eq!(typed(97), Some('a'));
        assert_eq!(typed(8), None);
        assert_eq!(typed(0x18C), None);
        assert_eq!(typed(0xE9), None);
        assert_eq!(typed(CHAR | 0xE9), Some('\u{e9}'));
        assert_eq!(typed(CHAR | 0x18C), Some('\u{18C}'));
        assert_eq!(typed(CHAR | 0x4E2D), Some('\u{4E2D}'));
        assert_eq!(typed(CHAR | 0x85), None);
    }

    #[test]
    fn bad_lines_are_read() {
        let mut input: &[u8] = b"prop Name caf\xc3\xa9\r\nopen \xe9\nlast";
        assert_eq!(read_line(&mut input).unwrap(), "prop Name caf\u{e9}");
        assert_eq!(read_line(&mut input).unwrap(), "open \u{FFFD}");
        assert_eq!(read_line(&mut input).unwrap(), "last");
        assert_eq!(read_line(&mut input), None);
    }

    #[test]
    fn boundaries() {
        assert_eq!(on_char("a\u{20AC}b", 2), 1);
        assert_eq!(on_char("a\u{20AC}b", 4), 4);
        assert_eq!(on_char("ab", 9), 2);
    }
}
