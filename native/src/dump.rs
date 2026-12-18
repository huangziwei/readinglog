//! `dumplogs.zip`, the file a bug report carries: every log the Kindle keeps, the library, the
//! record and the app's own log, written by `bin/dump.sh`, the copy of `scripts/dumplogs.sh` the
//! extension holds.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

/// `SCRIPT`: the script, under the folder [`crate::record::RECORD_DIR`] names.
pub const SCRIPT: &str = "bin/dump.sh";

/// `OUT`: where the script writes, its own `$OUT`.
pub const OUT: &str = "/mnt/us/dumplogs.zip";

/// `write` runs `script` to its end, counting the logs it reads onto `on` as it states them, and
/// answers the bytes `out` holds after it. A script that fails answers its last word as the error.
pub fn write(script: &Path, out: &Path, on: &mut dyn FnMut(usize, usize)) -> std::io::Result<u64> {
    let mut child = Command::new("sh")
        .arg(script)
        // `HOLD_SECS`: the script's pause for a window that closes when it ends.
        .env("HOLD_SECS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    // `last`: the newest line the script wrote, which says why where it fails.
    let mut last = String::new();
    if let Some(said) = child.stderr.take() {
        let mut said = BufReader::new(said);
        let mut raw = Vec::new();
        loop {
            raw.clear();
            match said.read_until(b'\n', &mut raw) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let line = String::from_utf8_lossy(&raw);
            let line = line.trim_end();
            if let Some((done, total)) = counted(line) {
                on(done, total);
            }
            if !line.is_empty() {
                last = line.to_string();
            }
        }
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(std::io::Error::other(format!("{status}: {last}")));
    }
    Ok(std::fs::metadata(out)?.len())
}

/// `counted`: the `log {d} of {n}` the script states as it opens each log.
fn counted(line: &str) -> Option<(usize, usize)> {
    let (done, total) = line.strip_prefix("log ")?.split_once(" of ")?;
    Some((done.parse().ok()?, total.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("readinglog-dump-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_logs_the_script_states_are_counted_and_the_zip_weighed() {
        let dir = scratch("written");
        let out = dir.join("dumplogs.zip");
        let script = dir.join("dump.sh");
        // The script stops short where it would pause at its end.
        let body = format!(
            "[ \"$HOLD_SECS\" = 0 ] || exit 3\n\
             echo 'ReadingLog diagnostics' >&2\n\
             echo 'log 1 of 2' >&2\n\
             echo 'log 2 of 2' >&2\n\
             printf 'PK' > '{}'\n",
            out.display()
        );
        std::fs::write(&script, body).unwrap();
        let mut seen = Vec::new();
        let bytes = write(&script, &out, &mut |d, n| seen.push((d, n))).expect("a zip");
        assert_eq!(bytes, 2);
        assert_eq!(seen, [(1, 2), (2, 2)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_script_that_fails_says_why_and_no_older_zip_answers_for_it() {
        let dir = scratch("failed");
        let out = dir.join("dumplogs.zip");
        std::fs::write(&out, b"an older zip").unwrap();
        let script = dir.join("dump.sh");
        std::fs::write(
            &script,
            "echo 'log 1 of 1' >&2\necho 'nothing to write' >&2\nexit 1\n",
        )
        .unwrap();
        let err = write(&script, &out, &mut |_, _| {}).expect_err("a failure");
        assert!(err.to_string().contains("nothing to write"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_log_count_is_a_step() {
        assert_eq!(counted("log 3 of 107"), Some((3, 107)));
        assert_eq!(counted("ordering 6058 lines"), None);
        assert_eq!(counted("log x of 107"), None);
        assert_eq!(
            counted("107 logs to read. Leave this screen up until it says done."),
            None
        );
    }

    /// The script the extension carries states the three things `write` reads off it.
    #[test]
    fn the_script_writes_what_write_reads() {
        let script = include_str!("../../scripts/dumplogs.sh");
        assert!(script.contains(&format!("\nOUT={OUT}\n")));
        assert!(script.contains("\nHOLD_SECS=${HOLD_SECS:-"));
        assert!(script.contains("say \"log $read_so_far of $TOTAL\""));
    }
}
