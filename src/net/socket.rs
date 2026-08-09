//! ort: Open Router CLI
//! https://github.com/grahamking/ort
//!
//! MIT License
//! Copyright (c) 2025 Graham King

use core::net::SocketAddr;
use std::io::{Read as _, Write as _};
use std::net::TcpStream as StdTcpStream;
use std::time::Duration;

use crate::{ErrorKind, OrtResult, Read, Write, ort_err};

pub struct TcpSocket {
    inner: StdTcpStream,
}

impl TcpSocket {
    pub fn connect(addr: SocketAddr, timeout_ms: i32) -> OrtResult<Self> {
        let timeout = Duration::from_millis(timeout_ms.max(0) as u64);
        let inner = StdTcpStream::connect_timeout(&addr, timeout)
            .map_err(|err| ort_err(ErrorKind::SocketConnectFailed, err.to_string().into()))?;
        let _ = inner.set_nodelay(true);
        Ok(TcpSocket { inner })
    }

    pub(crate) fn into_inner(self) -> StdTcpStream {
        self.inner
    }
}

impl Read for TcpSocket {
    fn read(&mut self, buf: &mut [u8]) -> OrtResult<usize> {
        self.inner.read(buf).map_err(|err| {
            if err.kind() == std::io::ErrorKind::WouldBlock {
                ort_err(ErrorKind::WouldBlock, err.to_string().into())
            } else {
                ort_err(ErrorKind::SocketReadFailed, err.to_string().into())
            }
        })
    }
}

impl Write for TcpSocket {
    fn write(&mut self, buf: &[u8]) -> OrtResult<usize> {
        self.inner
            .write(buf)
            .map_err(|err| ort_err(ErrorKind::SocketWriteFailed, err.to_string().into()))
    }

    fn flush(&mut self) -> OrtResult<()> {
        self.inner
            .flush()
            .map_err(|err| ort_err(ErrorKind::SocketWriteFailed, err.to_string().into()))
    }
}
