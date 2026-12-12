//! Threaded readers for child-process output pipes.

use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

use ark_core::RingBuffer;

/// The shared observations produced by one output-reader thread.
pub struct StreamTap {
    /// Bounded tail of lines read from the stream.
    pub ring: Arc<Mutex<RingBuffer>>,
    /// Readiness needles observed in stream order.
    pub matched: Arc<Mutex<Vec<String>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl StreamTap {
    /// Waits for the underlying reader to reach EOF.
    pub fn join(&self) -> thread::Result<()> {
        let Some(thread) = self.thread.lock().expect("stream thread lock").take() else {
            return Ok(());
        };
        thread.join()
    }
}

/// The longest line kept, in bytes. A child that writes more without a newline gets its line cut
/// here and marked, and the rest of that line is read and dropped, so one runaway line can never
/// make ark buffer without bound.
pub const MAX_LINE_BYTES: usize = 64 * 1024;

/// Appended to a line cut at [`MAX_LINE_BYTES`].
pub const TRUNCATED_MARKER: &str = " [ark: line truncated]";

/// Read one line into `bytes`, keeping at most [`MAX_LINE_BYTES`] of it. `Ok(None)` at end of
/// stream; `Ok(Some(true))` when the line was cut.
fn read_capped_line<R: BufRead>(
    reader: &mut R,
    bytes: &mut Vec<u8>,
) -> std::io::Result<Option<bool>> {
    let limit = u64::try_from(MAX_LINE_BYTES).unwrap_or(u64::MAX);
    let read = reader.by_ref().take(limit).read_until(b'\n', bytes)?;
    if read == 0 {
        return Ok(None);
    }
    if bytes.last() == Some(&b'\n') || read < MAX_LINE_BYTES {
        return Ok(Some(false));
    }
    // The cap was reached: drop the rest of this line without keeping it. A line of exactly the
    // cap (its newline or the end of the stream next) is not cut.
    let mut dropped = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            break;
        }
        match available.iter().position(|byte| *byte == b'\n') {
            Some(at) => {
                dropped |= at > 0;
                reader.consume(at + 1);
                break;
            }
            None => {
                dropped = true;
                let len = available.len();
                reader.consume(len);
            }
        }
    }
    Ok(Some(dropped))
}

/// Starts one plain operating-system thread that fans a byte stream into a ring, optional
/// append log, and readiness-needle matches.
pub fn spawn_line_reader<R: Read + Send + 'static>(
    name: &'static str,
    reader: R,
    ring_lines: usize,
    mut log: Option<File>,
    needles: Vec<String>,
) -> StreamTap {
    let ring = Arc::new(Mutex::new(RingBuffer::new(ring_lines)));
    let matched = Arc::new(Mutex::new(Vec::new()));
    let thread_ring = Arc::clone(&ring);
    let thread_matched = Arc::clone(&matched);
    let thread = thread::Builder::new()
        .name(format!("ark-{name}-reader"))
        .spawn(move || {
            let mut reader = BufReader::new(reader);
            let mut bytes = Vec::new();
            loop {
                bytes.clear();
                let cut = match read_capped_line(&mut reader, &mut bytes) {
                    Ok(Some(cut)) => cut,
                    Ok(None) | Err(_) => break,
                };
                if bytes.last() == Some(&b'\n') {
                    bytes.pop();
                    if bytes.last() == Some(&b'\r') {
                        bytes.pop();
                    }
                }
                let mut line = String::from_utf8_lossy(&bytes).into_owned();
                if cut {
                    line.push_str(TRUNCATED_MARKER);
                }

                thread_ring
                    .lock()
                    .expect("stream ring lock")
                    .push(line.clone());

                if let Some(file) = log.as_mut() {
                    if writeln!(file, "{line}").is_err() {
                        log = None;
                    }
                }

                let seen: Vec<String> = needles
                    .iter()
                    .filter(|needle| line.contains(needle.as_str()))
                    .cloned()
                    .collect();
                if !seen.is_empty() {
                    thread_matched
                        .lock()
                        .expect("stream matcher lock")
                        .extend(seen);
                }
            }
        })
        .expect("spawn pipe reader thread");

    StreamTap {
        ring,
        matched,
        thread: Mutex::new(Some(thread)),
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, io::Cursor};

    use super::*;

    #[test]
    fn line_reader_fills_ring_and_matches_needle() {
        let directory = tempfile::tempdir().unwrap();
        let log_path = directory.path().join("stdout.log");
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .unwrap();
        let tap = spawn_line_reader(
            "stdout",
            Cursor::new("a\nConductor ready.\nb\n"),
            10,
            Some(log),
            vec!["Conductor ready.".to_string()],
        );

        tap.join().unwrap();

        assert_eq!(
            tap.ring.lock().unwrap().last_n(10),
            vec![
                "a".to_string(),
                "Conductor ready.".to_string(),
                "b".to_string(),
            ]
        );
        assert_eq!(
            *tap.matched.lock().unwrap(),
            vec!["Conductor ready.".to_string()]
        );
        assert_eq!(
            fs::read_to_string(log_path).unwrap(),
            "a\nConductor ready.\nb\n"
        );
    }

    #[test]
    fn a_line_longer_than_the_cap_is_truncated_with_a_marker_and_reading_continues() {
        let long = "x".repeat(MAX_LINE_BYTES * 3);
        let tap = spawn_line_reader(
            "stdout",
            Cursor::new(format!("{long}\nConductor ready.\n")),
            10,
            None,
            vec!["Conductor ready.".to_string()],
        );

        tap.join().unwrap();

        let lines = tap.ring.lock().unwrap().last_n(10);
        assert_eq!(
            lines.len(),
            2,
            "the rest of the long line is not a line of its own"
        );
        assert_eq!(lines[0].len(), MAX_LINE_BYTES + TRUNCATED_MARKER.len());
        assert!(lines[0].ends_with(TRUNCATED_MARKER));
        assert_eq!(lines[1], "Conductor ready.");
        assert_eq!(
            *tap.matched.lock().unwrap(),
            vec!["Conductor ready.".to_string()]
        );
    }

    #[test]
    fn line_reader_keeps_reading_after_non_utf8_line() {
        let tap = spawn_line_reader(
            "stdout",
            Cursor::new(b"a\n\xff\xfe\nConductor ready.\n"),
            10,
            None,
            vec!["Conductor ready.".to_string()],
        );

        tap.join().unwrap();

        assert_eq!(
            tap.ring.lock().unwrap().last_n(10),
            vec![
                "a".to_string(),
                "��".to_string(),
                "Conductor ready.".to_string(),
            ]
        );
        assert_eq!(
            *tap.matched.lock().unwrap(),
            vec!["Conductor ready.".to_string()]
        );
    }
}
