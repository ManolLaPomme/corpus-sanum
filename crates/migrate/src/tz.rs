//! The person's time zone, read from a zone file of the operating system
//! (`/usr/share/zoneinfo/Europe/Paris`, TZif format). The previous database
//! writes instants in universal time; a day drawn from an instant (the day a
//! fact was said) is the day in the person's zone. Without a zone: UTC.

use chrono::{DateTime, FixedOffset, NaiveDateTime, Utc};

/// Folder of the operating system's zone files.
pub const ZONEINFO: &str = "/usr/share/zoneinfo";

#[derive(Clone, Debug, Default)]
pub struct Zone {
    /// Name given (e.g. `Europe/Paris`); empty for UTC.
    pub name: String,
    /// Transition instants (seconds since 1970, UTC) and the offset (seconds) from each.
    changes: Vec<(i64, i32)>,
    /// Offset before the first transition.
    first: i32,
}

/// TZif layout: the file starts with its magic word and version; the header
/// holds six 32-bit counts; a type is an offset, a flag and a name index.
const MAGIC: &[u8] = b"TZif";
const VERSION_AT: usize = 4; // fixed: TZif format
const HEADER: usize = 44; // fixed: TZif format
const COUNTS_AT: usize = 20; // fixed: TZif format
const COUNTS: usize = 6; // fixed: TZif format
const WORD: usize = 4; // fixed: a 32-bit number
const LONG: usize = 8; // fixed: a 64-bit number
const TTINFO: usize = 6; // fixed: TZif format (offset, dst flag, name index)

fn be32(b: &[u8], at: usize) -> Option<i64> {
    let x: [u8; WORD] = b.get(at..at + WORD)?.try_into().ok()?;
    Some(i32::from_be_bytes(x) as i64)
}

fn be64(b: &[u8], at: usize) -> Option<i64> {
    let x: [u8; LONG] = b.get(at..at + LONG)?.try_into().ok()?;
    Some(i64::from_be_bytes(x))
}

impl Zone {
    /// Read a zone by name under `dir`, or from a file path.
    pub fn load(name: &str, dir: &std::path::Path) -> Result<Zone, String> {
        let path = if std::path::Path::new(name).is_file() {
            std::path::PathBuf::from(name)
        } else {
            dir.join(name)
        };
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Zone::parse(name, &bytes).ok_or_else(|| format!("{}: not a zone file", path.display()))
    }

    /// TZif: version 1 block (32-bit times); from version 2 on, a second block with
    /// 64-bit times follows and is the one read.
    pub fn parse(name: &str, b: &[u8]) -> Option<Zone> {
        if b.get(..MAGIC.len())? != MAGIC {
            return None;
        }
        let counts = |base: usize| -> Option<[usize; COUNTS]> {
            let mut c = [0usize; COUNTS];
            for (i, x) in c.iter_mut().enumerate() {
                *x = be32(b, base + COUNTS_AT + WORD * i)? as usize;
            }
            Some(c)
        };
        let block = |c: [usize; COUNTS], time: usize| -> usize {
            let [isut, isstd, leap, timecnt, typecnt, charcnt] = c;
            timecnt * time
                + timecnt
                + typecnt * TTINFO
                + charcnt
                + leap * (time + WORD)
                + isstd
                + isut
        };
        let mut base = 0;
        let mut time = WORD;
        let mut c = counts(base)?;
        if *b.get(VERSION_AT)? != 0 {
            base = HEADER + block(c, time);
            time = LONG;
            c = counts(base)?;
        }
        let [_, _, _, timecnt, typecnt, _] = c;
        let times_at = base + HEADER;
        let idx_at = times_at + timecnt * time;
        let types_at = idx_at + timecnt;
        let offset = |t: usize| be32(b, types_at + t * TTINFO).map(|o| o as i32);
        let mut changes = vec![];
        for i in 0..timecnt {
            let at = if time == LONG {
                be64(b, times_at + i * time)?
            } else {
                be32(b, times_at + i * time)?
            };
            let t = *b.get(idx_at + i)? as usize;
            if t >= typecnt {
                return None;
            }
            changes.push((at, offset(t)?));
        }
        Some(Zone {
            name: name.into(),
            changes,
            first: offset(0)?,
        })
    }

    fn offset_at(&self, utc: i64) -> i32 {
        self.changes
            .iter()
            .rev()
            .find(|(at, _)| *at <= utc)
            .map(|x| x.1)
            .unwrap_or(self.first)
    }

    /// An instant of the dump (`2025-05-01 23:30:00.5+02`) as local time in this zone.
    pub fn local(&self, v: &str) -> Option<NaiveDateTime> {
        let t = instant(v)?;
        let off = FixedOffset::east_opt(self.offset_at(t.timestamp()))?;
        Some(t.with_timezone(&off).naive_local())
    }
}

/// Parse an instant written by PostgreSQL (`timestamptz` text output).
pub fn instant(v: &str) -> Option<DateTime<Utc>> {
    let v = v.trim();
    // "+02" -> "+02:00", so one pattern reads every offset form.
    let sign = v.rfind(['+', '-']).filter(|i| *i > 10); // fixed: after "YYYY-MM-DD"
    let full = match sign {
        Some(i) if v[i + 1..].len() == 2 => format!("{v}:00"), // fixed: "+HH"
        Some(_) => v.to_string(),
        None => format!("{v}+00:00"),
    };
    DateTime::parse_from_str(&full, "%Y-%m-%d %H:%M:%S%.f%:z")
        .ok()
        .map(|d| d.with_timezone(&Utc))
}
