//! A browser's connection: plain, or encrypted (TLS 1.3). Like a `TcpStream`, a clone of it is the same
//! connection, so that one thread reads while another writes.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rustls::{ServerConfig, ServerConnection};

pub(crate) struct Wire {
    tcp: TcpStream,
    /// Never locked while waiting for the browser to send: that would hold up what is written.
    tls: Option<Arc<Mutex<ServerConnection>>>,
}

/// Nothing now, but there may be later.
pub(crate) fn waits(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
}

fn lock(tls: &Mutex<ServerConnection>) -> MutexGuard<'_, ServerConnection> {
    tls.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Send what is encrypted already. Err, a timeout too: the rest stays, for the next time.
fn send(tls: &mut ServerConnection, mut tcp: &TcpStream) -> io::Result<()> {
    while tls.wants_write() {
        if tls.write_tls(&mut tcp)? == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
    }
    Ok(())
}

impl Wire {
    pub fn plain(tcp: TcpStream) -> Self {
        Self { tcp, tls: None }
    }

    /// The handshake is done by the first reads.
    pub fn encrypted(tcp: TcpStream, config: Arc<ServerConfig>) -> io::Result<Self> {
        let tls = ServerConnection::new(config).map_err(io::Error::other)?;
        Ok(Self {
            tcp,
            tls: Some(Arc::new(Mutex::new(tls))),
        })
    }

    pub fn is_encrypted(&self) -> bool {
        self.tls.is_some()
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            tcp: self.tcp.try_clone()?,
            tls: self.tls.clone(),
        })
    }

    /// To close it from another thread.
    pub fn closer(&self) -> io::Result<TcpStream> {
        self.tcp.try_clone()
    }

    /// Nothing more is written. Waits a moment for the browser to close too: closed with unread
    /// input, Windows would take back what was sent.
    pub fn end(&mut self) {
        if let Some(tls) = &self.tls {
            let mut tls = lock(tls);
            tls.send_close_notify();
            let _ = send(&mut tls, &self.tcp);
        }
        let _ = self.tcp.shutdown(Shutdown::Write);
        let end = Instant::now() + Duration::from_secs(1);
        while Instant::now() < end {
            match self.tcp.read(&mut [0; 1024]) {
                Ok(0) => break,
                Err(e) if !waits(&e) => break,
                _ => {}
            }
        }
    }
}

impl Read for Wire {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let Some(tls) = &self.tls else { return self.tcp.read(out) };
        // Clear bytes, 0 at a proper end, or cut off; WouldBlock: none yet.
        let clear = |out: &mut [u8]| lock(tls).reader().read(out);
        match clear(out) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            done => return done,
        }
        let mut buf = [0; 4096];
        let n = self.tcp.read(&mut buf)?;
        let mut raw = buf.get(..n).unwrap_or_default();
        {
            let mut tls = lock(tls);
            loop {
                // Also when it ended: 0 bytes say so.
                tls.read_tls(&mut raw)?;
                if let Err(e) = tls.process_new_packets() {
                    // The browser is told why, if it still listens.
                    let _ = send(&mut tls, &self.tcp);
                    return Err(io::Error::new(io::ErrorKind::InvalidData, e));
                }
                if raw.is_empty() {
                    break;
                }
            }
            match send(&mut tls, &self.tcp) {
                Err(e) if !waits(&e) => return Err(e),
                _ => {}
            }
        }
        // Not again from the browser: one that sends a byte now and then would never let go.
        clear(out)
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let Some(tls) = &self.tls else { return self.tcp.write(bytes) };
        let mut tls = lock(tls);
        // Only once all before it went out: a browser that takes nothing is noticed.
        send(&mut tls, &self.tcp)?;
        let n = tls.writer().write(bytes)?;
        match send(&mut tls, &self.tcp) {
            Err(e) if !waits(&e) => Err(e),
            _ => Ok(n),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match &self.tls {
            Some(tls) => send(&mut lock(tls), &self.tcp),
            None => self.tcp.flush(),
        }
    }
}
