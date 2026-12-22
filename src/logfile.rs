//! Log files rotated by size: `sc-bridge.log`, then `sc-bridge.1.log` (newest) to
//! `sc-bridge.<keep>.log` (oldest). The disk use is bounded: at most `keep + 1` files of about
//! `max_bytes` each.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Largest size of one log file before it rotates.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// Rotated files kept besides the current one.
pub const KEEP: usize = 5;

/// A writer that appends to `<dir>/<prefix>.log` and rotates it past `max_bytes`.
#[derive(Debug)]
pub struct SizeRotatingFile {
    dir: PathBuf,
    prefix: String,
    max_bytes: u64,
    keep: usize,
    file: File,
    written: u64,
}

impl SizeRotatingFile {
    /// Opens (or creates) the current log file in `dir`, creating `dir` if needed.
    ///
    /// # Errors
    ///
    /// Fails when the directory or the file cannot be created.
    pub fn new(dir: &Path, prefix: &str, max_bytes: u64, keep: usize) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(format!("{prefix}.log"));
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let written = file.metadata()?.len();
        Ok(Self {
            dir: dir.to_owned(),
            prefix: prefix.to_owned(),
            max_bytes,
            keep,
            file,
            written,
        })
    }

    fn path(&self, index: usize) -> PathBuf {
        if index == 0 {
            self.dir.join(format!("{}.log", self.prefix))
        } else {
            self.dir.join(format!("{}.{index}.log", self.prefix))
        }
    }

    /// Shifts `.1` -> `.2` ... (dropping the oldest), the current file to `.1`, and starts a new
    /// one. Windows cannot rename onto an existing file, hence the removes.
    fn rotate(&mut self) -> io::Result<()> {
        self.file.flush()?;
        if self.keep == 0 {
            let _ = fs::remove_file(self.path(0));
        } else {
            let _ = fs::remove_file(self.path(self.keep));
            for index in (0..self.keep).rev() {
                let from = self.path(index);
                if from.exists() {
                    fs::rename(&from, self.path(index + 1))?;
                }
            }
        }
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path(0))?;
        self.written = 0;
        Ok(())
    }
}

impl Write for SizeRotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written > 0 && self.written + buf.len() as u64 > self.max_bytes {
            self.rotate()?;
        }
        let n = self.file.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Removes the daily files of earlier versions (`<prefix>.YYYY-MM-DD.log`), which nothing
/// rotates any more.
pub fn remove_daily_files(dir: &Path, prefix: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(date) = name
            .to_str()
            .and_then(|n| n.strip_prefix(prefix))
            .and_then(|n| n.strip_prefix('.'))
            .and_then(|n| n.strip_suffix(".log"))
        else {
            continue;
        };
        let is_date = date.len() == 10
            && date.chars().enumerate().all(|(i, c)| {
                if i == 4 || i == 7 {
                    c == '-'
                } else {
                    c.is_ascii_digit()
                }
            });
        if is_date {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scb-logfile-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn rotates_by_size_and_keeps_a_bounded_number_of_files() {
        let dir = temp_dir("rotate");
        let mut log = SizeRotatingFile::new(&dir, "sc-bridge", 10, 2).unwrap();
        for line in ["aaaaaaaa\n", "bbbbbbbb\n", "cccccccc\n", "dddddddd\n"] {
            log.write_all(line.as_bytes()).unwrap();
        }
        log.flush().unwrap();
        assert_eq!(
            names(&dir),
            ["sc-bridge.1.log", "sc-bridge.2.log", "sc-bridge.log"]
        );
        assert_eq!(
            fs::read_to_string(dir.join("sc-bridge.log")).unwrap(),
            "dddddddd\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("sc-bridge.1.log")).unwrap(),
            "cccccccc\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("sc-bridge.2.log")).unwrap(),
            "bbbbbbbb\n"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn appends_to_an_existing_file() {
        let dir = temp_dir("append");
        SizeRotatingFile::new(&dir, "x", 100, 1)
            .unwrap()
            .write_all(b"one\n")
            .unwrap();
        SizeRotatingFile::new(&dir, "x", 100, 1)
            .unwrap()
            .write_all(b"two\n")
            .unwrap();
        assert_eq!(fs::read_to_string(dir.join("x.log")).unwrap(), "one\ntwo\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn removes_only_the_old_daily_files() {
        let dir = temp_dir("daily");
        fs::create_dir_all(&dir).unwrap();
        for name in [
            "sc-bridge.2026-12-20.log",
            "sc-bridge.log",
            "sc-bridge.1.log",
            "other.2026-12-20.log",
            "sc-bridge.notadate1.log",
        ] {
            fs::write(dir.join(name), "").unwrap();
        }
        remove_daily_files(&dir, "sc-bridge");
        assert_eq!(
            names(&dir),
            [
                "other.2026-12-20.log",
                "sc-bridge.1.log",
                "sc-bridge.log",
                "sc-bridge.notadate1.log"
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
