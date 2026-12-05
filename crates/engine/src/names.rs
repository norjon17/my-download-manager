//! File names: Content-Disposition, URL fallback, sanitizing, collision-free finalize.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;

const MAX_BYTES: usize = 200;
const RESERVED: [&str; 30] = [
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM1", "COM2", "COM3", "COM4", "COM5",
    "COM6", "COM7", "COM8", "COM9", "COM¹", "COM²", "COM³", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5",
    "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
];

/// Bidi controls let `invoice\u{202E}fdp.exe` display as `invoiceexe.pdf`.
fn is_bidi(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

pub fn sanitize_file_name(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| !c.is_control() && !is_bidi(*c) && !r#"/\:*?"<>|"#.contains(*c))
        .collect();
    let mut s = s.trim_matches([' ', '.']).to_string();
    if s.len() > MAX_BYTES {
        // Keep a short extension; cut the stem on a char boundary.
        let dot = s
            .rfind('.')
            .filter(|&d| s.len() - d <= 16)
            .unwrap_or(s.len());
        let (stem, ext) = s.split_at(dot);
        let mut cut = MAX_BYTES - ext.len();
        while !stem.is_char_boundary(cut) {
            cut -= 1;
        }
        s = format!("{}{ext}", stem[..cut].trim_end_matches([' ', '.']));
    }
    let stem = s.split('.').next().unwrap_or("").trim_end();
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
        // Once more with the prefix: it can push a 200-byte name over the limit.
        return sanitize_file_name(&format!("_{s}"));
    }
    if s.is_empty() { "download".into() } else { s }
}

/// File name from a `Content-Disposition` value: `filename*` (RFC 5987) wins over `filename`.
pub fn disposition_name(v: &str) -> Option<String> {
    let (mut plain, mut ext) = (None, None);
    for p in split_params(v) {
        let Some((k, val)) = p.split_once('=') else {
            continue;
        };
        match k.trim().to_ascii_lowercase().as_str() {
            "filename*" => ext = decode_5987(val.trim()),
            "filename" => plain = Some(unquote(val.trim())),
            _ => {}
        }
    }
    ext.or(plain).filter(|s| !s.is_empty())
}

/// Last non-empty URL path segment, percent-decoded.
pub fn url_name(url: &url::Url) -> Option<String> {
    let last = url.path_segments()?.rev().find(|s| !s.is_empty())?;
    Some(percent_decode_str(last).decode_utf8_lossy().into_owned())
}

fn split_params(v: &str) -> Vec<&str> {
    let (mut out, mut from, mut quoted, mut esc) = (vec![], 0, false, false);
    for (i, c) in v.char_indices() {
        match c {
            _ if esc => esc = false,
            '\\' if quoted => esc = true,
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&v[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&v[from..]);
    out
}

fn unquote(v: &str) -> String {
    let Some(inner) = v.strip_prefix('"') else {
        return v.to_string();
    };
    let (mut out, mut it) = (String::new(), inner.chars());
    while let Some(c) = it.next() {
        match c {
            '\\' => out.extend(it.next()),
            '"' => break,
            c => out.push(c),
        }
    }
    out
}

fn decode_5987(v: &str) -> Option<String> {
    let mut it = v.splitn(3, '\'');
    let (charset, _lang, enc) = (it.next()?, it.next()?, it.next()?);
    let bytes: Vec<u8> = percent_decode_str(enc.trim_matches('"')).collect();
    if charset.eq_ignore_ascii_case("utf-8") {
        String::from_utf8(bytes).ok()
    } else {
        Some(bytes.iter().map(|&b| b as char).collect()) // ISO-8859-1 maps byte = code point
    }
}

pub fn finalize(part: &Path, dest: &Path) -> io::Result<PathBuf> {
    let stem = dest.file_stem().unwrap_or_default();
    for n in 0..10_000u32 {
        let cand = if n == 0 {
            dest.to_path_buf()
        } else {
            let mut name = OsString::from(stem);
            name.push(format!(" ({n})"));
            if let Some(e) = dest.extension() {
                name.push(".");
                name.push(e);
            }
            dest.with_file_name(name)
        };
        // hard_link fails if `cand` exists, so this never replaces a file, even under races.
        match std::fs::hard_link(part, &cand) {
            Ok(()) => {
                std::fs::remove_file(part)?;
                return Ok(cand);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            // shortcut: no hard links (FAT/exFAT, some shares) → check-then-rename, which races with another
            // process creating `cand` in between; upgrade to renameat2(RENAME_NOREPLACE)/MoveFileEx if that matters.
            Err(_) if !cand.exists() => {
                std::fs::rename(part, &cand)?;
                return Ok(cand);
            }
            Err(_) => {}
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free file name",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize() {
        assert_eq!(
            sanitize_file_name("a/b\\c:d*e?f\"g<h>i|j.txt"),
            "abcdefghij.txt"
        );
        assert_eq!(sanitize_file_name("  ..hidden. . "), "hidden");
        assert_eq!(sanitize_file_name("tab\there\n.bin"), "tabhere.bin");
        assert_eq!(sanitize_file_name("CON"), "_CON");
        assert_eq!(sanitize_file_name("com1.txt"), "_com1.txt");
        assert_eq!(
            sanitize_file_name("invoice\u{202E}fdp.exe"),
            "invoicefdp.exe"
        );
        assert_eq!(sanitize_file_name("CONOUT$"), "_CONOUT$");
        assert_eq!(sanitize_file_name("lpt².log"), "_lpt².log");
        assert_eq!(sanitize_file_name("console.txt"), "console.txt");
        assert_eq!(sanitize_file_name(""), "download");
        assert_eq!(sanitize_file_name("../.."), "download");
        let long = format!("{}.zip", "é".repeat(300));
        let s = sanitize_file_name(&long);
        assert!(s.len() <= MAX_BYTES && s.ends_with("é.zip"), "{s}");
        assert_eq!(
            sanitize_file_name("日本語 ファイル.pdf"),
            "日本語 ファイル.pdf"
        );
    }

    #[test]
    fn content_disposition() {
        assert_eq!(
            disposition_name(r#"attachment; filename="a b.zip""#).unwrap(),
            "a b.zip"
        );
        assert_eq!(
            disposition_name("attachment; filename=plain.txt").unwrap(),
            "plain.txt"
        );
        assert_eq!(
            disposition_name(r#"attachment; filename="x\"y;z.txt""#).unwrap(),
            "x\"y;z.txt"
        );
        assert_eq!(
            disposition_name(
                r#"attachment; filename="fallback.txt"; filename*=UTF-8''%E2%82%AC%20rates.txt"#
            )
            .unwrap(),
            "€ rates.txt"
        );
        assert_eq!(
            disposition_name("attachment; FILENAME*=iso-8859-1'en'%A3.txt").unwrap(),
            "£.txt"
        );
        assert_eq!(disposition_name("inline"), None);
        assert_eq!(disposition_name(r#"attachment; filename="""#), None);
    }

    #[test]
    fn url_names() {
        let u = |s: &str| url_name(&url::Url::parse(s).unwrap());
        assert_eq!(u("http://h/a/my%20file.zip?x=1").unwrap(), "my file.zip");
        assert_eq!(u("http://h/dir/").unwrap(), "dir");
        assert_eq!(u("http://h/"), None);
    }

    use proptest::prelude::*;

    /// Names built from the characters that matter: separators, dots, spaces, reserved stems, bidi, multi-byte.
    fn nasty() -> impl Strategy<Value = String> {
        let piece = prop_oneof![
            any::<String>(),
            "[ ./\\\\:*?\"<>|\u{0}\u{1f}\u{7f}\u{85}\u{061C}\u{200E}\u{200F}\u{202A}-\u{202E}\u{2066}-\u{2069}aé日𝄞]{0,40}",
            prop::sample::select(RESERVED.to_vec()).prop_map(String::from),
            "[a-zé]{150,260}",
            Just(" ".repeat(300)),
        ];
        prop::collection::vec(piece, 0..6).prop_map(|v| v.concat())
    }

    fn assert_safe(s: &str) {
        assert!(!s.is_empty());
        assert!(s.len() <= MAX_BYTES, "{} bytes: {s:?}", s.len());
        assert!(
            !s.chars()
                .any(|c| c.is_control() || is_bidi(c) || r#"/\:*?"<>|"#.contains(c)),
            "{s:?}"
        );
        assert!(
            !s.starts_with([' ', '.']) && !s.ends_with([' ', '.']),
            "{s:?}"
        );
        let stem = s.split('.').next().unwrap().trim_end();
        assert!(
            !RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)),
            "reserved: {s:?}"
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        #[test]
        fn sanitize_is_always_safe(name in nasty()) {
            let s = sanitize_file_name(&name);
            assert_safe(&s);
            prop_assert_eq!(sanitize_file_name(&s), s.clone(), "not idempotent");
        }

        #[test]
        fn sanitize_keeps_short_extensions(stem in "[a-z]{1,400}", ext in "[a-z0-9]{1,10}") {
            let s = sanitize_file_name(&format!("{stem}.{ext}"));
            prop_assert!(s.ends_with(&format!(".{ext}")), "{}", s);
        }

        #[test]
        fn disposition_never_panics(v in prop_oneof![
            any::<String>(),
            "(attachment|inline)?(; ?(file)?name\\*?=\"?[^\"]{0,20}\"?(''|'en')?(%[0-9A-Fa-f]{0,2}|[a-z;\\\\\"])*){0,4}",
        ]) {
            if let Some(n) = disposition_name(&v) {
                prop_assert!(!n.is_empty());
                assert_safe(&sanitize_file_name(&n));
            }
        }

        #[test]
        fn disposition_quoted_round_trip(name in "[^\"\\\\\u{0}-\u{1f}\u{7f}]{1,40}") {
            let quoted = format!("attachment; filename=\"{name}\"; size=3");
            prop_assert_eq!(disposition_name(&quoted), Some(name.clone()));
            let enc = percent_encoding::utf8_percent_encode(&name, percent_encoding::NON_ALPHANUMERIC);
            let ext = format!("attachment; filename=\"x\"; filename*=UTF-8''{enc}");
            prop_assert_eq!(disposition_name(&ext), Some(name));
        }

        #[test]
        fn url_name_never_panics(path in "(/[^/?#]{0,12}){0,5}/?", q in "(\\?[^#]{0,10})?") {
            let u = url::Url::parse(&format!("http://h{path}{q}"));
            if let Some(n) = u.ok().and_then(|u| url_name(&u)) {
                prop_assert!(!n.is_empty());
                assert_safe(&sanitize_file_name(&n));
            }
        }
    }

    #[test]
    fn reserved_stem_at_the_length_limit_stays_within_limit() {
        // "CON." + 196 bytes is exactly 200; the "_" prefix used to make it 201.
        let s = sanitize_file_name(&format!("CON.{}", "a".repeat(196)));
        assert_safe(&s);
        assert!(s.starts_with("_CON."), "{s}");
        // A cut that leaves only "CON" + spaces must still be caught.
        assert_safe(&sanitize_file_name(&format!("CON{}x.txt", " ".repeat(300))));
    }

    #[test]
    fn finalize_never_replaces() {
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("f.txt");
        std::fs::write(&dest, "old").unwrap();
        std::fs::write(d.path().join("f (1).txt"), "old1").unwrap();
        let part = d.path().join("f.txt.dmpart");
        std::fs::write(&part, "new").unwrap();
        let got = finalize(&part, &dest).unwrap();
        assert_eq!(got, d.path().join("f (2).txt"));
        assert_eq!(std::fs::read_to_string(&got).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "old");
        assert!(!part.exists());
        let part = d.path().join("noext.dmpart");
        std::fs::write(&part, "x").unwrap();
        assert_eq!(
            finalize(&part, &d.path().join("noext")).unwrap(),
            d.path().join("noext")
        );
    }
}
