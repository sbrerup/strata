//! One line for the request, one for the answer, and then the connection ends. The
//! versions before 2.0 speak the same way.

use super::system::Stream;
use serde_json::Value;
use std::io;
use std::time::Instant;

pub(super) use crate::session::MAX_REQUEST;
pub(super) const MAX_REPLY: usize = 16 * 1024 * 1024;

pub(super) fn line(value: &Value) -> Vec<u8> {
    let mut bytes = value.to_string().into_bytes();
    bytes.push(b'\n');
    bytes
}
/// A line of at most `limit` bytes with its end. None if the other side closed, or sent more.
pub(super) fn read_line(from: &mut Stream, limit: usize, until: Instant) -> io::Result<Option<Vec<u8>>> {
    let mut read = Vec::new();
    let mut part = vec![0; 64 * 1024];
    loop {
        let n = from.read(&mut part, until)?;
        let end = part[..n].iter().position(|b| *b == b'\n');
        read.extend_from_slice(&part[..end.map_or(n, |i| i + 1)]);
        if n == 0 || read.len() > limit {
            return Ok(None);
        }
        if end.is_some() {
            return Ok(Some(read));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::system::{Listener, forget};
    use super::*;
    use std::io::ErrorKind;
    use std::time::Duration;

    const SOON: Duration = Duration::from_secs(5);

    fn name() -> String {
        format!("strata-{}", uuid::Uuid::new_v4().simple())
    }
    fn after(time: Duration) -> Instant {
        Instant::now() + time
    }
    #[test]
    fn a_name_belongs_to_one_listener() {
        let name = name();
        assert!(Stream::connect(&name, SOON).is_err(), "at once, nobody is there");
        let listener = Listener::bind(&name).unwrap();
        assert!(Listener::bind(&name).is_err());
        drop(listener);
        assert!(Stream::connect(&name, SOON).is_err());
        forget(&name);
        assert!(Listener::bind(&name).is_ok());
        forget(&name);
    }
    #[test]
    fn lines_have_a_limit_and_an_end() {
        let name = name();
        let mut listener = Listener::bind(&name).unwrap();
        let mut hear = |text: Vec<u8>, limit: usize| {
            let mut client = Stream::connect(&name, SOON).unwrap();
            let mut server = listener.accept().unwrap().unwrap();
            let speak = std::thread::spawn(move || {
                let sent = client.write_all(&text, after(SOON));
                drop(client);
                sent.is_ok()
            });
            let heard = read_line(&mut server, limit, after(SOON)).unwrap();
            drop(server);
            speak.join().unwrap();
            heard
        };
        assert_eq!(hear(b"one\ntwo\n".to_vec(), 4), Some(b"one\n".to_vec()));
        assert_eq!(hear(b"four\n".to_vec(), 4), None);
        assert_eq!(hear(b"no end".to_vec(), 99), None);
        assert_eq!(hear(vec![], 99), None);
        let long = [vec![b'a'; 3_000_000], b"\n".to_vec()].concat();
        assert_eq!(hear(long.clone(), long.len()), Some(long.clone()));
        assert_eq!(hear(long.clone(), long.len() - 1), None);
    }
    #[test]
    fn every_wait_ends() {
        let name = name();
        let mut listener = Listener::bind(&name).unwrap();
        let mut client = Stream::connect(&name, SOON).unwrap();
        let mut server = listener.accept().unwrap().unwrap();
        let started = Instant::now();
        let late = client.read(&mut [0; 9], after(Duration::from_millis(30))).unwrap_err();
        assert_eq!(late.kind(), ErrorKind::TimedOut);
        // Nobody reads, so the buffers fill up.
        let full = client.write_all(&vec![0; 9_000_000], after(Duration::from_millis(30))).unwrap_err();
        assert_eq!(full.kind(), ErrorKind::TimedOut);
        assert!(started.elapsed() >= Duration::from_millis(50));
        let closer = listener.closer();
        let accept = std::thread::spawn(move || listener.accept().unwrap().is_none());
        let write = std::thread::spawn(move || server.write_all(&vec![0; 9_000_000], after(SOON)).is_err());
        std::thread::sleep(Duration::from_millis(20));
        closer.close();
        assert!(accept.join().unwrap() && write.join().unwrap());
        assert!(started.elapsed() < SOON);
        forget(&name);
    }
}
