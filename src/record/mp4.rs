//! Reads the table of an MP4 file: when each frame shows, and the size of the picture. The
//! player and the decoder of Windows do not give the times without reading all of the file.
//! No Windows calls.

use super::plan::SECOND;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::path::Path;

/// What a video file contains. All times are in units of 100 nanoseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// When each frame shows, from 0 on. There is one or more.
    pub times: Vec<i64>,
    /// When the last frame ends.
    pub long: i64,
    pub size: (i32, i32),
}

/// The table is never larger than this. A broken file could say so.
const MOST: u64 = 256 << 20;

fn bad(what: &str) -> Error {
    Error::new(ErrorKind::InvalidData, format!("video file: {what}"))
}

pub fn read(file: &Path) -> Result<Table> {
    let mut f = std::fs::File::open(file)?;
    let all = f.metadata()?.len();
    let mut at = 0;
    while at + 8 <= all {
        f.seek(SeekFrom::Start(at))?;
        let mut head = [0; 16];
        let n = f.read(&mut head)?;
        if n < 8 {
            break;
        }
        let (mut size, mut skip) = (number(&head, 0, 4).unwrap_or(0), 8);
        if size == 1 && n == 16 {
            (size, skip) = (number(&head, 8, 8).unwrap_or(0), 16);
        } else if size == 0 {
            size = all - at;
        }
        if size < skip {
            break;
        }
        if &head[4..8] == b"moov" {
            if size > MOST {
                break;
            }
            f.seek(SeekFrom::Start(at + skip))?;
            let mut body = Vec::new();
            f.take(size - skip).read_to_end(&mut body)?;
            return table(&body).ok_or_else(|| bad("the table is broken"));
        }
        at = at.checked_add(size).ok_or_else(|| bad("a wrong size"))?;
    }
    Err(bad("there is no table"))
}

/// A number of `n` bytes at a place.
fn number(b: &[u8], at: usize, n: usize) -> Option<u64> {
    let b = b.get(at..at.checked_add(n)?)?;
    Some(b.iter().fold(0, |v, b| v << 8 | *b as u64))
}
fn word(b: &[u8], at: usize) -> Option<i64> {
    number(b, at, 4).map(|v| v as i64)
}
/// The same with a sign.
fn signed(b: &[u8], at: usize) -> Option<i64> {
    word(b, at).map(|v| v as i32 as i64)
}

/// The boxes in a box: their names and what is in them.
fn boxes(mut b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = number(b, 0, 4)? as usize;
        let size = if size == 0 { b.len() } else { size };
        let one = b.get(..size).filter(|_| size >= 8)?;
        b = &b[size..];
        Some((&one[4..8], &one[8..]))
    })
}
/// The first box below these names.
fn find<'a>(b: &'a [u8], way: &[&[u8; 4]]) -> Option<&'a [u8]> {
    way.iter()
        .try_fold(b, |b, name| boxes(b).find(|x| x.0 == *name).map(|x| x.1))
}

fn table(moov: &[u8]) -> Option<Table> {
    let clock = |b: &[u8]| word(b, if b.first() == Some(&1) { 20 } else { 12 });
    let track = boxes(moov)
        .filter(|b| b.0 == b"trak")
        .map(|b| b.1)
        .find(|t| find(t, &[b"mdia", b"hdlr"]).and_then(|h| h.get(8..12)) == Some(&b"vide"[..]))?;
    let head = find(track, &[b"tkhd"])?;
    let at = head.len().checked_sub(8)?;
    let side = |at| word(head, at).map(|v| (v >> 16) as i32);
    let size = (side(at)?, side(at + 4)?);
    let clock = clock(find(track, &[b"mdia", b"mdhd"])?)?.max(1);
    let parts = find(track, &[b"mdia", b"minf", b"stbl"])?;

    // Each line says how many frames stay how long.
    let steps = find(parts, &[b"stts"])?;
    let mut times: Vec<i64> = Vec::new();
    let (mut end, mut step) = (0, 0);
    for i in 0..word(steps, 4)? as usize {
        let n = word(steps, 8 + i * 8)?;
        step = word(steps, 12 + i * 8)?;
        // Each frame needs some bytes in another table, so this many can't be true.
        if times.len() as i64 + n > MOST as i64 / 4 {
            return None;
        }
        for _ in 0..n {
            times.push(end);
            end += step;
        }
    }
    // The order of the frames in the file can be another one than on the screen.
    if let Some(late) = find(parts, &[b"ctts"]) {
        let mut i = 0;
        for l in 0..word(late, 4)? as usize {
            let (n, by) = (word(late, 8 + l * 8)?, signed(late, 12 + l * 8)?);
            for t in times.iter_mut().skip(i).take(n as usize) {
                *t += by;
            }
            i += n as usize;
        }
        times.sort_unstable();
    }
    // Windows does not use the list of edits (`elst`) in a file, so we do not either: the times
    // here must be those of its player and its decoder.
    let real = |t: i64| (t as i128 * SECOND as i128 / clock as i128) as i64;
    // The last frame stays as long as its line says, also when the order is another one.
    let last = *times.last()?;
    let long = real(last + step.max(1));
    let mut times: Vec<i64> = times.into_iter().map(real).collect();
    times.dedup();
    (!times.is_empty() && size.0 > 0 && size.1 > 0).then_some(Table { times, long, size })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = (body.len() as u32 + 8).to_be_bytes().to_vec();
        b.extend_from_slice(name);
        b.extend_from_slice(body);
        b
    }
    fn words(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|w| w.to_be_bytes()).collect()
    }

    /// A file with 90 frames of 1/30 s, then one of 1 s.
    fn film(more: &[Vec<u8>]) -> Vec<u8> {
        let mut lines = vec![pack(b"stts", &words(&[0, 2, 90, 1000, 1, 30_000]))];
        lines.extend_from_slice(more);
        let mut track = pack(b"tkhd", &words(&[0, 0, 0, 640 << 16, 360 << 16]));
        let mut media = pack(b"mdhd", &words(&[0, 0, 0, 30_000, 0]));
        let mut kind = words(&[0, 0]);
        kind.extend_from_slice(b"vide");
        media.extend(pack(b"hdlr", &kind));
        media.extend(pack(b"minf", &pack(b"stbl", &lines.concat())));
        track.extend(pack(b"mdia", &media));
        pack(b"trak", &track)
    }

    #[test]
    fn frames_have_their_times() {
        let t = table(&film(&[])).unwrap();
        assert_eq!((t.times.len(), t.size), (91, (640, 360)));
        assert_eq!(t.times[..2], [0, SECOND / 30]);
        assert_eq!((t.times[90], t.long), (3 * SECOND, 4 * SECOND));
    }

    #[test]
    fn frames_in_another_order() {
        let late = pack(
            b"ctts",
            &words(&[0, 4, 1, 0, 1, 2000, 1, u32::MAX - 999, 88, 0]),
        );
        let t = table(&film(&[late])).unwrap();
        // The third frame of the file shows before the second one.
        let step = SECOND / 30;
        assert_eq!(t.times[..2], [0, step]);
        assert!(t.times.is_sorted() && t.times[2] - 3 * step < 2);
    }

    #[test]
    fn a_broken_table_is_only_an_error() {
        let good = film(&[]);
        for n in 0..good.len() {
            assert!(table(&good[..n]).is_none());
        }
        // The last bytes of a file that says it has far too many frames.
        let many = b"stts\0\0\0\0\0\0\0\x02\xFF\xFF\xFF\xFF";
        let mut bad = good.clone();
        let at = bad.windows(4).position(|w| w == b"stts").unwrap();
        bad[at..at + many.len()].copy_from_slice(many);
        assert!(table(&bad).is_none());
    }
}
