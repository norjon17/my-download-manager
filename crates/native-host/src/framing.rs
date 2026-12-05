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

    #[test]
    fn oversize_reply_becomes_error() {
        let mut buf = Vec::new();
        write_message(&mut buf, &json!({"x": "a".repeat(MAX_MESSAGE)})).unwrap();
        let v: serde_json::Value =
            serde_json::from_slice(&read_message(&mut buf.as_slice()).unwrap().unwrap()).unwrap();
        assert_eq!(v["ok"], false);
    }
}
