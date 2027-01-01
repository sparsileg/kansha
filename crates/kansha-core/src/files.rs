//! Reading files from outside, with a limit on their size: a damaged or
//! crafted one is refused before it fills the memory.

use std::io::Read;
use std::path::Path;

use crate::error::{Error, Result};

/// The largest import file read (QIF, CSV, OFX, QFX): far above any real
/// one; decades of Quicken data come to some tens of megabytes.
pub(crate) const MAX_IMPORT: u64 = 256 * 1024 * 1024;

/// Read a whole file of at most `limit` bytes.
pub(crate) fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let fail = |e| Error::Io(format!("cannot read {}: {e}", path.display()));
    let file = std::fs::File::open(path).map_err(fail)?;
    match up_to(file, limit).map_err(fail)? {
        Some(bytes) => Ok(bytes),
        None => Err(Error::Invalid(format!(
            "{} is too large to read (over {} MB)",
            path.display(),
            limit / (1024 * 1024)
        ))),
    }
}

/// Everything from `r`, or `None` when it holds more than `limit` bytes.
pub(crate) fn up_to(r: impl Read, limit: u64) -> std::io::Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    r.take(limit.saturating_add(1)).read_to_end(&mut out)?;
    Ok((out.len() as u64 <= limit).then_some(out))
}

/// SHA-256 of `bytes`, in lower-case hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_over_the_limit_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.qif");
        std::fs::write(&path, b"12345").unwrap();
        assert_eq!(read(&path, 5).unwrap(), b"12345");
        let e = read(&path, 4).unwrap_err().to_string();
        assert!(e.contains("too large"), "{e}");
    }
}
