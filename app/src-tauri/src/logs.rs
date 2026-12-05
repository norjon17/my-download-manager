//! Log files in `<data>/logs` (app.log + one older app.1.log, 5 MB each) and a
//! user-triggered export to a single text file they can attach to a bug report.
//! Nothing is uploaded anywhere.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing_subscriber::fmt::writer::MakeWriterExt;

const MAX: u64 = 5 << 20;
const CURRENT: &str = "app.log";
const OLDER: &str = "app.1.log";

/// Where the log files live; managed Tauri state for `export_logs`.
pub struct LogDir(pub PathBuf);

/// Appends to app.log and moves it to app.1.log once it passes MAX bytes.
struct Rolling {
    dir: PathBuf,
    file: File,
    len: u64,
}

impl Rolling {
    fn open(dir: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(CURRENT))?;
        let len = file.metadata()?.len();
        Ok(Self {
            dir: dir.to_path_buf(),
            file,
            len,
        })
    }
}

impl Write for Rolling {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.len >= MAX {
            fs::rename(self.dir.join(CURRENT), self.dir.join(OLDER))?;
            *self = Self::open(&self.dir)?;
        }
        let n = self.file.write(buf)?;
        self.len += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Logs go to `<data_dir>/logs` and stderr; panics are logged before the default hook runs.
/// Falls back to stderr only if the folder cannot be written.
pub fn init(data_dir: &Path) -> PathBuf {
    let dir = data_dir.join("logs");
    let file = fs::create_dir_all(&dir).and_then(|_| Rolling::open(&dir));
    let builder = tracing_subscriber::fmt().with_ansi(false);
    match file {
        Ok(f) => builder.with_writer(Mutex::new(f).and(io::stderr)).init(),
        Err(e) => {
            builder.init();
            tracing::warn!("no log file in {}: {e}", dir.display());
        }
    }
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("panic: {info}");
        prev(info);
    }));
    dir
}

/// One text file: a short header (version, OS) then app.1.log and app.log, oldest first.
pub fn export(dir: &Path, version: &str, to: &Path) -> io::Result<()> {
    let mut out = File::create(to)?;
    writeln!(
        out,
        "Download Manager {version} on {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    )?;
    for name in [OLDER, CURRENT] {
        if let Ok(text) = fs::read(dir.join(name)) {
            writeln!(out, "===== {name} =====")?;
            out.write_all(&text)?;
        }
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_over_and_exports_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = Rolling::open(dir.path()).unwrap();
        log.len = MAX; // pretend app.log is full
        log.write_all(b"first\n").unwrap();
        fs::write(dir.path().join(OLDER), "old\n").unwrap();
        log.write_all(b"second\n").unwrap();

        let to = dir.path().join("out.txt");
        export(dir.path(), "9.9", &to).unwrap();
        let text = fs::read_to_string(to).unwrap();
        assert!(text.starts_with("Download Manager 9.9 on "));
        let (old, new) = (text.find("old").unwrap(), text.find("first").unwrap());
        assert!(old < new && text.ends_with("first\nsecond\n"));
    }
}
