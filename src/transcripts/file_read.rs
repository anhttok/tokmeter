//! Low-level file reads for the transcript reader.

use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Identity of the file on disk (inode on unix), to notice a replaced file at the same path.
#[cfg(unix)]
pub fn file_id(m: &Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(m.ino())
}

#[cfg(not(unix))]
pub fn file_id(_m: &Metadata) -> Option<u64> {
    None
}

/// Text of `path` from byte `offset` on, and the offset to continue from.
///
/// `keep_tail` false (incremental reads): stop after the last `\n`, so a line still being
/// written waits for the next run. `keep_tail` true (full scans): keep a final line without
/// `\n`. A file shorter than `offset` was rewritten: read it from 0.
pub fn read_from(path: &Path, offset: u64, keep_tail: bool) -> std::io::Result<(String, u64)> {
    let mut f = File::open(path)?;
    let size = f.metadata()?.len();
    let start = if size < offset { 0 } else { offset };
    if size == start {
        return Ok((String::new(), start));
    }
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity((size - start) as usize);
    f.take(size - start).read_to_end(&mut buf)?;
    if !keep_tail {
        match memchr::memrchr(b'\n', &buf) {
            Some(i) => buf.truncate(i + 1),
            None => return Ok((String::new(), start)),
        }
    }
    let next = start + buf.len() as u64;
    // Valid UTF-8 (the normal case) is taken without a copy.
    let text = String::from_utf8(buf).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    Ok((text, next))
}
