// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Alban Read
//
// chart -- a chart's data as a CSV file, laid out as a spreadsheet holds
// it: the first row the series' names (after an empty cell), then a row for
// each category, its name and a value for each series.  The engines that
// show charts write it for another program to edit (the shell's OLE
// sessions: !Ledger), and read it back each time that program saves.

/// A chart's data: its categories, and each series' name and values
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    pub categories: Vec<String>,
    pub series: Vec<(String, Vec<Option<f64>>)>,
}

/// One CSV field, quoted if it must be
fn field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) || s.trim() != s {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// A number as a person would type it: no ".0" on a whole one
fn number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// The data as CSV, lines ended by LF
pub fn to_csv(d: &Data) -> String {
    let mut out = String::new();
    let head: Vec<String> = std::iter::once(String::new()).chain(d.series.iter().map(|s| field(&s.0))).collect();
    out += &head.join(",");
    out.push('\n');
    let rows = d.categories.len().max(d.series.iter().map(|s| s.1.len()).max().unwrap_or(0));
    for r in 0..rows {
        let mut cells = vec![field(d.categories.get(r).map(String::as_str).unwrap_or(""))];
        for s in &d.series {
            cells.push(s.1.get(r).copied().flatten().map(number).unwrap_or_default());
        }
        out += &cells.join(",");
        out.push('\n');
    }
    out
}

/// The rows and fields of CSV text: quotes, doubled quotes inside them,
/// and CR, LF or CRLF line ends
fn records(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut f = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    f.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                f.push(c);
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            ',' => row.push(std::mem::take(&mut f)),
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut f));
                rows.push(std::mem::take(&mut row));
            }
            _ => f.push(c),
        }
    }
    if !f.is_empty() || !row.is_empty() {
        row.push(f);
        rows.push(row);
    }
    rows
}

/// A cell's number: thousands commas and a pound or dollar sign allowed,
/// a percentage as a fraction; None if it is empty or not a number
fn value(s: &str) -> Option<f64> {
    let t = s.trim().trim_start_matches(['£', '$']).replace(',', "");
    if let Some(p) = t.strip_suffix('%') {
        return p.trim().parse::<f64>().ok().map(|v| v / 100.0);
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// CSV read back as a chart's data.  Rows that are wholly empty are left
/// out, and so are columns with neither a name nor a value.
pub fn from_csv(text: &str) -> Data {
    let rows: Vec<Vec<String>> = records(text).into_iter().filter(|r| r.iter().any(|f| !f.trim().is_empty())).collect();
    let Some(head) = rows.first() else { return Data::default() };
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let body = &rows[1..];
    let mut d = Data { categories: body.iter().map(|r| r.first().map(|c| c.trim().to_string()).unwrap_or_default()).collect(), series: Vec::new() };
    for c in 1..width {
        let name = head.get(c).map(|n| n.trim().to_string()).unwrap_or_default();
        let values: Vec<Option<f64>> = body.iter().map(|r| r.get(c).and_then(|v| value(v))).collect();
        if name.is_empty() && values.iter().all(Option::is_none) {
            continue;
        }
        let name = if name.is_empty() { format!("Series {c}") } else { name };
        d.series.push((name, values));
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let d = Data {
            categories: vec!["Spring".into(), "Summer, early".into(), "Autumn".into()],
            series: vec![("Sales".into(), vec![Some(4.5), Some(12.0), None]), ("Costs \"net\"".into(), vec![Some(2.0), Some(3.0), Some(1.0)])],
        };
        let csv = to_csv(&d);
        assert_eq!(csv.lines().next(), Some(",Sales,\"Costs \"\"net\"\"\""));
        assert_eq!(from_csv(&csv), d);
    }

    #[test]
    fn a_spreadsheet_s_csv() {
        let d = from_csv("Month,North,South,\r\nJan,\"1,200\",£30,\r\nFeb,15%,,\r\n,,,\r\n");
        assert_eq!(d.categories, vec!["Jan", "Feb"]);
        assert_eq!(d.series, vec![("North".to_string(), vec![Some(1200.0), Some(0.15)]), ("South".to_string(), vec![Some(30.0), None])]);
    }
}
