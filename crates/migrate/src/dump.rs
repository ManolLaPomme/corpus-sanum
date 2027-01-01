//! Reader for a plain-text PostgreSQL dump (`pg_dump` default format):
//! only the `COPY <table> (<columns>) FROM stdin;` blocks are read.

use std::collections::BTreeMap;

/// After `\\` plus a first octal digit, or after `\\x`: at most this many more digits.
const ESCAPE_MORE_DIGITS: usize = 2; // fixed: PostgreSQL COPY escapes (\\NNN, \\xHH)
const OCTAL: u32 = 8; // fixed: octal
const HEX: u32 = 16; // fixed: hexadecimal

pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
}

impl Table {
    pub fn col(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c == name)
    }
    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.rows.iter().map(move |r| Row { t: self, r })
    }
}

#[derive(Clone, Copy)]
pub struct Row<'a> {
    t: &'a Table,
    r: &'a [Option<String>],
}

impl<'a> Row<'a> {
    pub fn get(&self, col: &str) -> Option<&'a str> {
        self.t
            .col(col)
            .and_then(|i| self.r.get(i))
            .and_then(|v| v.as_deref())
    }
    pub fn int(&self, col: &str) -> Option<i64> {
        self.get(col).and_then(|v| v.parse().ok())
    }
    pub fn bool(&self, col: &str) -> Option<bool> {
        self.get(col).map(|v| v == "t")
    }
    pub fn json(&self, col: &str) -> Option<serde_json::Value> {
        self.get(col).and_then(|v| serde_json::from_str(v).ok())
    }
    /// A `date` column (`YYYY-MM-DD`). Instants are read with the person's zone ([`crate::tz`]).
    pub fn date(&self, col: &str) -> Option<String> {
        self.get(col).map(|v| v.chars().take(10).collect()) // fixed: length of "YYYY-MM-DD"
    }
    pub fn array(&self, col: &str) -> Vec<String> {
        self.get(col).map(array).unwrap_or_default()
    }
    pub fn bytea(&self, col: &str) -> Vec<u8> {
        self.get(col).map(bytea).unwrap_or_default()
    }
    /// The whole row, column -> text (NULL as null).
    pub fn to_map(&self) -> serde_json::Map<String, serde_json::Value> {
        self.t
            .columns
            .iter()
            .zip(self.r)
            .map(|(c, v)| (c.clone(), v.clone().map(Into::into).unwrap_or_default()))
            .collect()
    }
}

/// Undo the COPY text escapes. `\N` is NULL.
fn unescape(f: &str) -> Option<String> {
    if f == "\\N" {
        return None;
    }
    let mut out: Vec<u8> = vec![];
    let b = f.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            let c = b[i + 1];
            i += 2; // fixed: a backslash and its letter
            match c {
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'r' => out.push(b'\r'),
                b'b' => out.push(0x08), // fixed: backspace byte
                b'f' => out.push(0x0c), // fixed: form feed byte
                b'v' => out.push(0x0b), // fixed: vertical tab byte
                b'0'..=b'7' => {
                    let mut n = (c - b'0') as u32;
                    let mut k = 0;
                    while k < ESCAPE_MORE_DIGITS && i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                        n = n * OCTAL + (b[i] - b'0') as u32;
                        i += 1;
                        k += 1;
                    }
                    out.push(n as u8);
                }
                b'x' => {
                    let mut n = 0;
                    let mut k = 0;
                    while k < ESCAPE_MORE_DIGITS && i < b.len() && b[i].is_ascii_hexdigit() {
                        n = n * HEX + (b[i] as char).to_digit(HEX).unwrap_or_default();
                        i += 1;
                        k += 1;
                    }
                    out.push(n as u8);
                }
                other => out.push(other),
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

pub fn parse(text: &str) -> Result<BTreeMap<String, Table>, String> {
    let mut tables = BTreeMap::new();
    let mut lines = text.split('\n').enumerate();
    while let Some((n, line)) = lines.next() {
        let Some(rest) = line.strip_prefix("COPY ") else {
            continue;
        };
        let open = rest
            .find('(')
            .ok_or(format!("line {}: no column list", n + 1))?;
        let close = rest
            .find(')')
            .ok_or(format!("line {}: no column list", n + 1))?;
        let name = rest[..open]
            .trim()
            .trim_start_matches("public.")
            .trim_matches('"')
            .to_string();
        let columns: Vec<String> = rest[open + 1..close]
            .split(',')
            .map(|c| c.trim().trim_matches('"').to_string())
            .collect();
        let mut rows = vec![];
        loop {
            let (m, l) = lines
                .next()
                .ok_or(format!("line {}: COPY block not closed", n + 1))?;
            let l = l.strip_suffix('\r').unwrap_or(l);
            if l == "\\." {
                break;
            }
            let fields: Vec<Option<String>> = l.split('\t').map(unescape).collect();
            if fields.len() != columns.len() {
                return Err(format!(
                    "line {}: {} fields for {} columns",
                    m + 1,
                    fields.len(),
                    columns.len()
                ));
            }
            rows.push(fields);
        }
        tables.insert(
            name.clone(),
            Table {
                name,
                columns,
                rows,
            },
        );
    }
    Ok(tables)
}

/// PostgreSQL array literal `{a,"b c",NULL}`.
pub fn array(s: &str) -> Vec<String> {
    let inner = s.trim().trim_start_matches('{').trim_end_matches('}');
    let mut out = vec![];
    let (mut cur, mut quoted, mut esc, mut was_quoted) = (String::new(), false, false, false);
    for c in inner.chars() {
        if esc {
            cur.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == '"' {
            quoted = !quoted;
            was_quoted = true;
        } else if c == ',' && !quoted {
            if was_quoted || cur != "NULL" {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
            was_quoted = false;
        } else {
            cur.push(c);
        }
    }
    if !inner.is_empty() && (was_quoted || cur != "NULL") {
        out.push(cur);
    }
    out
}

/// `bytea` in hex form: `\x0a1b...`.
pub fn bytea(s: &str) -> Vec<u8> {
    corpus_core::hex::decode(s.strip_prefix("\\x").unwrap_or(s)).unwrap_or_default()
}
