//! Serial ports read on one thread while others write.
//!
//! On Windows `serialport` opens a port for synchronous I/O, and Windows then runs one operation
//! at a time on it, clones included: a write waits for the read in progress. A reader that blocks
//! until data comes, over and over, kept sends waiting for up to seconds (seen on a Cube Orange
//! over USB: a mission item sent 1.1 s after the vehicle asked for it). [`ReadWhenReady`] only
//! reads what has already arrived, and waits with nothing pending on the port.

use std::io::{self, Read};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use mavlink::dialects::ardupilotmega::MavMessage;
use mavlink::error::{MessageReadError, MessageWriteError};
use mavlink::{MavHeader, MavlinkReader, MavlinkVersion};
use serialport::SerialPort;

/// How often a quiet port is looked at: what a message can wait at most, on top of the wire.
const POLL_EVERY: Duration = Duration::from_millis(1);

/// A source that knows how many bytes it holds, without blocking.
pub trait Waiting: Read {
    fn waiting(&self) -> io::Result<usize>;
}

impl Waiting for Box<dyn SerialPort> {
    fn waiting(&self) -> io::Result<usize> {
        Ok(self.bytes_to_read()? as usize)
    }
}

/// Reads that never hold the port while waiting: `TimedOut` when nothing came for `timeout`.
pub struct ReadWhenReady<P> {
    port: P,
    timeout: Duration,
    /// Windows only: elsewhere a blocked read doesn't hold up writes, and ends when the port goes.
    poll: bool,
}

impl<P: Waiting> ReadWhenReady<P> {
    pub fn new(port: P, timeout: Duration) -> Self {
        Self {
            port,
            timeout,
            poll: cfg!(windows),
        }
    }
}

impl<P: Waiting> Read for ReadWhenReady<P> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.poll {
            let deadline = Instant::now() + self.timeout;
            while self.port.waiting()? == 0 {
                if Instant::now() >= deadline {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                std::thread::sleep(POLL_EVERY);
            }
        }
        self.port.read(buf)
    }
}

/// A MAVLink connection over a serial port (the `mavlink` crate's own blocks on reads, above).
pub(crate) struct SerialConnection {
    reader: Mutex<MavlinkReader<ReadWhenReady<Box<dyn SerialPort>>>>,
    writer: Mutex<Box<dyn SerialPort>>,
    sequence: AtomicU8,
}

impl SerialConnection {
    /// `timeout`: how long [`Self::recv`] waits for data.
    pub fn open(port: &str, baud: u32, timeout: Duration) -> io::Result<Self> {
        // serialport's defaults are 8N1 without flow control.
        let writer = serialport::new(port, baud).timeout(timeout).open()?;
        let reader = writer.try_clone()?;
        Ok(Self {
            reader: Mutex::new(MavlinkReader::new(ReadWhenReady::new(reader, timeout))),
            writer: Mutex::new(writer),
            sequence: AtomicU8::new(0),
        })
    }

    /// The next message, MAVLink 1 or 2. Fails with `TimedOut` when no data comes; a frame
    /// received in part is kept for the next call.
    pub fn recv(&self) -> Result<(MavHeader, MavMessage), MessageReadError> {
        self.reader.lock().unwrap_or_else(PoisonError::into_inner).read_any_message()
    }

    pub fn send(&self, header: &MavHeader, msg: &MavMessage) -> Result<usize, MessageWriteError> {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        // Numbered with the writer locked, so the numbers follow the order sent.
        let header = MavHeader {
            sequence: self.sequence.fetch_add(1, Ordering::Relaxed),
            ..*header
        };
        mavlink::write_versioned_msg(&mut *writer, MavlinkVersion::V2, header, msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Arc;

    /// A port as Windows runs it: a read with nothing there would hold it, so it must not happen.
    #[derive(Clone, Default)]
    struct FakePort(Arc<Mutex<VecDeque<u8>>>);

    impl Read for FakePort {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let mut data = self.0.lock().unwrap();
            assert!(!data.is_empty(), "a read with nothing waiting holds up every send");
            data.read(buf)
        }
    }

    impl Waiting for FakePort {
        fn waiting(&self) -> io::Result<usize> {
            Ok(self.0.lock().unwrap().len())
        }
    }

    #[test]
    fn a_quiet_port_is_never_left_with_a_read_pending() {
        let port = FakePort::default();
        let mut reader = ReadWhenReady {
            port: port.clone(),
            timeout: Duration::from_millis(20),
            poll: true,
        };
        let mut buf = [0u8; 8];
        assert_eq!(reader.read(&mut buf).unwrap_err().kind(), io::ErrorKind::TimedOut);

        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            port.0.lock().unwrap().extend([1, 2, 3]);
        });
        reader.timeout = Duration::from_secs(10);
        assert_eq!(reader.read(&mut buf).unwrap(), 3);
        assert_eq!(buf[..3], [1, 2, 3]);
        late.join().unwrap();
    }
}
