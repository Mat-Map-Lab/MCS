//! Running a plugin program to completion, without letting it slow down or outlive MCS.
//!
//! * No console window, below-normal CPU priority (inherited by the processes it starts), so a
//!   plugin crunching terrain never takes CPU time from the link, the HUD or the maps.
//! * Tied to MCS by a kill-on-close job object: it dies with MCS, however MCS ends.
//! * A time limit and a cancel flag; either kills it.
//! * Its output is read on its own threads, a line at a time (`\n` or `\r`), each line capped at
//!   [`MAX_LINE`] bytes. A plugin printing faster than MCS reads only slows itself down.
//!
//! Call [`run`] from a worker thread: it returns when the plugin has finished.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use mcs_util::job::KillOnClose;

/// Longest line passed on (bytes); the rest of a longer line is dropped.
pub const MAX_LINE: usize = 2000;

/// Once the plugin has exited, its remaining output is read until the pipes close, or nothing
/// came for [`DRAIN_IDLE`], or [`DRAIN_MAX`] in all. Output pipes stay open while any process the
/// plugin started still holds them; MCS doesn't wait for those.
const DRAIN_IDLE: Duration = Duration::from_secs(2);
const DRAIN_MAX: Duration = Duration::from_secs(10);

pub struct RunSpec {
    pub exe: PathBuf,
    pub args: Vec<String>,
    /// Working folder (the run folder).
    pub cwd: PathBuf,
    pub timeout: Duration,
    /// Extra environment variables.
    pub env: Vec<(String, String)>,
}

/// Which pipe a line came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

/// How a run ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// The plugin exited by itself with this code (`None`: killed by something else).
    Exited(Option<i32>),
    /// Over its time limit: killed.
    TimedOut,
    /// Canceled from MCS: killed.
    Canceled,
}

/// The kill-on-close job object plugins are put in (one for all of them). `None` off Windows, or
/// if Windows refused one (the plugin then still runs, but may outlive a crashed MCS).
pub struct Supervisor {
    #[cfg(windows)]
    job: Option<KillOnClose>,
}

impl Default for Supervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl Supervisor {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            job: KillOnClose::new(),
        }
    }

    /// Runs the plugin until it exits, times out or `cancel` is set, calling `on_line` (on this
    /// thread) for each line it prints.
    pub fn run(&self, spec: &RunSpec, cancel: &AtomicBool, mut on_line: impl FnMut(Stream, &str)) -> Result<Ended, String> {
        let mut child = self.spawn(spec, false)?;

        // Bounded: a plugin that prints faster than we read blocks on its own pipe, not MCS.
        let (tx, rx) = mpsc::sync_channel::<(Stream, String)>(256);
        let readers = [
            child.stdout.take().and_then(|p| spawn_reader(p, Stream::Stdout, MAX_LINE, tx.clone())),
            child.stderr.take().and_then(|p| spawn_reader(p, Stream::Stderr, MAX_LINE, tx.clone())),
        ];
        drop(tx);

        let started = Instant::now();
        let ended = loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok((stream, line)) => on_line(stream, &line),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
            }
            if cancel.load(Ordering::SeqCst) {
                kill(&mut child);
                break Ended::Canceled;
            }
            if started.elapsed() > spec.timeout {
                kill(&mut child);
                break Ended::TimedOut;
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ended::Exited(status.code()),
                Ok(None) => {}
                Err(e) => {
                    kill(&mut child);
                    return Err(format!("plugin {}: {e}", spec.exe.display()));
                }
            }
        };
        drain(&rx, &mut on_line);
        // Readers end when the pipes close; don't wait on ones a leftover child process holds.
        for r in readers.into_iter().flatten() {
            if r.is_finished() {
                let _ = r.join();
            }
        }
        Ok(ended)
    }

    /// Start the plugin's program (no window, below-normal priority, in the job object), its
    /// output piped; its input piped too for a service (`stdin`), else empty.
    pub(crate) fn spawn(&self, spec: &RunSpec, stdin: bool) -> Result<Child, String> {
        let mut cmd = Command::new(&spec.exe);
        cmd.args(&spec.args)
            .current_dir(&spec.cwd)
            .stdin(if stdin { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .envs(spec.env.iter().map(|(k, v)| (k, v)));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
            cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
        }
        let child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", spec.exe.display()))?;
        #[cfg(windows)]
        if let Some(job) = &self.job {
            if !job.assign(&child) {
                log::warn!("plugin {}: could not tie it to MCS's lifetime (job object)", spec.exe.display());
            }
        }
        Ok(child)
    }
}

pub(crate) fn kill(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// The lines still on their way after the plugin ended ([`DRAIN_IDLE`], [`DRAIN_MAX`]).
fn drain(rx: &Receiver<(Stream, String)>, on_line: &mut impl FnMut(Stream, &str)) {
    let until = Instant::now() + DRAIN_MAX;
    while Instant::now() < until {
        match rx.recv_timeout(DRAIN_IDLE) {
            Ok((stream, line)) => on_line(stream, &line),
            Err(_) => break,
        }
    }
}

/// None: no thread to be had; what the plugin prints is not read, and its pipe is closed.
pub(crate) fn spawn_reader(pipe: impl Read + Send + 'static, stream: Stream, cap: usize, tx: SyncSender<(Stream, String)>) -> Option<thread::JoinHandle<()>> {
    thread::Builder::new()
        .name("plugin-output".into())
        .spawn(move || {
            let _ = read_lines(pipe, cap, |line| tx.send((stream, line)).is_ok());
        })
        .map_err(|e| log::error!("could not read a plugin's output: {e}"))
        .ok()
}

/// Splits `pipe` into lines at `\n` or `\r` (progress lines rewrite themselves with `\r`), each
/// cut to `cap` bytes, empty ones skipped. Stops when `emit` returns false.
fn read_lines(mut pipe: impl Read, cap: usize, mut emit: impl FnMut(String) -> bool) -> std::io::Result<()> {
    let mut buf = [0u8; 8192];
    let mut line: Vec<u8> = Vec::new();
    let flush = |line: &mut Vec<u8>, emit: &mut dyn FnMut(String) -> bool| -> bool {
        let keep_going = line.is_empty() || emit(String::from_utf8_lossy(line).trim_end().to_string());
        line.clear();
        keep_going
    };
    loop {
        let n = match pipe.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        for &b in buf.iter().take(n) {
            if b == b'\n' || b == b'\r' {
                if !flush(&mut line, &mut emit) {
                    return Ok(());
                }
            } else if line.len() < cap {
                line.push(b);
            }
        }
    }
    flush(&mut line, &mut emit);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(input: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        read_lines(input, MAX_LINE, |l| {
            out.push(l);
            true
        })
        .unwrap();
        out
    }

    #[test]
    fn splits_on_newlines_and_carriage_returns() {
        assert_eq!(
            lines(b"a\r\nb\n\nDownloading 1\rDownloading 2\rdone"),
            ["a", "b", "Downloading 1", "Downloading 2", "done"]
        );
    }

    #[test]
    fn caps_long_lines() {
        let mut input = vec![b'x'; MAX_LINE * 3];
        input.extend_from_slice(b"\nnext\n");
        let out = lines(&input);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].len(), MAX_LINE);
        assert_eq!(out[1], "next");
    }
}
