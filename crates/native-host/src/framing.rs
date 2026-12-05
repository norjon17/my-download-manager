//! Native-messaging framing: 4-byte native-endian length + UTF-8 JSON.

use std::io::{self, Read, Write};

/// Largest message accepted from the browser and sent back (Chrome caps host→browser at 1 MB).
pub const MAX_MESSAGE: usize = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    /// The message was skipped; the stream is still in sync.
    #[error("message too large ({0} bytes)")]
    TooLarge(usize),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Reads one message. `Ok(None)` = stdin closed.
pub fn read_message(r: &mut impl Read) -> Result<Option<Vec<u8>>, FrameError> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_ne_bytes(len) as usize;
    if len > MAX_MESSAGE {
        io::copy(&mut r.take(len as u64), &mut io::sink())?;
        return Err(FrameError::TooLarge(len));
    }
    let mut buf = vec![0; len];
    r.read_exact(&mut buf)?;
    Ok(Some(buf))
}

/// Writes one message; a reply over the limit is replaced by an error reply.
pub fn write_message(w: &mut impl Write, msg: &serde_json::Value) -> io::Result<()> {
    let mut body = serde_json::to_vec(msg)?;
    if body.len() > MAX_MESSAGE {
        body = serde_json::to_vec(&serde_json::json!({"ok": false, "error": "reply too large"}))?;
    }
    w.write_all(&(body.len() as u32).to_ne_bytes())?;
    w.write_all(&body)?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn frame(body: &[u8]) -> Vec<u8> {
        let mut v = (body.len() as u32).to_ne_bytes().to_vec();
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn round_trip() {
        let mut buf = Vec::new();
        write_message(&mut buf, &json!({"type": "ping", "é": "ü"})).unwrap();
        write_message(&mut buf, &json!({"type": "list"})).unwrap();
        let mut r = buf.as_slice();
        let a: serde_json::Value =
            serde_json::from_slice(&read_message(&mut r).unwrap().unwrap()).unwrap();
        assert_eq!(a, json!({"type": "ping", "é": "ü"}));
        assert!(read_message(&mut r).unwrap().is_some());
        assert!(read_message(&mut r).unwrap().is_none());
    }

    #[test]
    fn oversize_is_skipped_and_stream_stays_in_sync() {
        let mut input = frame(&vec![b' '; MAX_MESSAGE + 1]);
        input.extend(frame(br#"{"type":"ping"}"#));
        let mut r = input.as_slice();
        assert!(
            matches!(read_message(&mut r), Err(FrameError::TooLarge(n)) if n == MAX_MESSAGE + 1)
        );
        assert_eq!(
            read_message(&mut r).unwrap().unwrap(),
            br#"{"type":"ping"}"#
        );
    }

    #[test]
    fn truncated_body_is_an_error() {
        let mut input = frame(b"{}");
        input.truncate(5);
        assert!(matches!(
            read_message(&mut input.as_slice()),
            Err(FrameError::Io(_))
        ));
    }

    use proptest::prelude::*;

    /// Reads until EOF or an I/O error; panics only on a broken invariant.
    fn drain(mut r: &[u8]) -> Vec<Vec<u8>> {
        let mut got = vec![];
        for _ in 0..=r.len() / 4 + 1 {
            match read_message(&mut r) {
                Ok(Some(m)) => {
                    assert!(m.len() <= MAX_MESSAGE);
                    got.push(m);
                }
                Ok(None) | Err(FrameError::Io(_)) => return got,
                Err(FrameError::TooLarge(n)) => assert!(n > MAX_MESSAGE),
            }
        }
        panic!("reader did not reach the end of {} bytes", r.len());
    }

    fn small_len() -> impl Strategy<Value = Vec<u8>> {
        // Short lengths so frames actually line up with the random bytes.
        (0u32..64).prop_map(|n| n.to_ne_bytes().to_vec())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn arbitrary_bytes_never_panic(
            parts in prop::collection::vec(
                prop_oneof![
                    prop::collection::vec(any::<u8>(), 0..80),
                    small_len(),
                    any::<u32>().prop_map(|n| n.to_ne_bytes().to_vec()),
                ],
                0..8,
            )
        ) {
            drain(&parts.concat());
        }

        #[test]
        fn frames_round_trip_then_garbage(
            msgs in prop::collection::vec(any::<String>(), 0..6),
            tail in prop::collection::vec(any::<u8>(), 0..3),
        ) {
            let mut buf = vec![];
            for m in &msgs {
                write_message(&mut buf, &serde_json::json!({"type": m})).unwrap();
            }
            buf.extend(&tail); // < 4 bytes: a torn length prefix at the end
            let got = drain(&buf);
            prop_assert_eq!(got.len(), msgs.len());
            for (g, m) in got.iter().zip(&msgs) {
                let v: serde_json::Value = serde_json::from_slice(g).unwrap();
                prop_assert_eq!(v["type"].as_str(), Some(m.as_str()));
            }
        }
    }

    #[test]
    fn oversize_reply_becomes_error() {
        let mut buf = Vec::new();
        write_message(&mut buf, &json!({"x": "a".repeat(MAX_MESSAGE)})).unwrap();
        let v: serde_json::Value =
            serde_json::from_slice(&read_message(&mut buf.as_slice()).unwrap().unwrap()).unwrap();
        assert_eq!(v["ok"], false);
    }
}
