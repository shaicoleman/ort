//! Filesystem adapter for the crate's small I/O traits.

use core::ffi::CStr;
use std::io::{Read as _, Write as _};

use crate::common::time;
use crate::{ErrorKind, OrtResult, Read, Write, ort_err, ort_error};

pub struct File {
    inner: std::fs::File,
}

impl File {
    /// # Safety
    /// `path` must contain one trailing NUL byte and no interior NUL bytes.
    pub unsafe fn create(path: &[u8]) -> OrtResult<Self> {
        let path = CStr::from_bytes_with_nul(path)
            .map_err(|_| ort_error(ErrorKind::FileCreateFailed, "invalid path"))?
            .to_string_lossy();
        let inner = std::fs::File::create(path.as_ref())
            .map_err(|err| ort_err(ErrorKind::FileCreateFailed, err.to_string().into()))?;
        Ok(Self { inner })
    }
}

impl Read for File {
    fn read(&mut self, buf: &mut [u8]) -> OrtResult<usize> {
        self.inner
            .read(buf)
            .map_err(|err| ort_err(ErrorKind::FileReadFailed, err.to_string().into()))
    }
}

impl Write for File {
    fn write(&mut self, buf: &[u8]) -> OrtResult<usize> {
        self.inner
            .write(buf)
            .map_err(|err| ort_err(ErrorKind::FileWriteFailed, err.to_string().into()))
    }

    fn flush(&mut self) -> OrtResult<()> {
        self.inner
            .flush()
            .map_err(|err| ort_err(ErrorKind::FileWriteFailed, err.to_string().into()))
    }
}

pub fn last_modified(path: &CStr) -> OrtResult<time::Instant> {
    std::fs::metadata(path.to_string_lossy().as_ref())
        .and_then(|metadata| metadata.modified())
        .map(time::Instant::new)
        .map_err(|err| ort_err(ErrorKind::FileStatFailed, err.to_string().into()))
}
