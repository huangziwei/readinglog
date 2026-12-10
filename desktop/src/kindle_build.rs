//! [`Carried`]: the Kindle build the app carries, staged by the same `./build.sh all` that built
//! the app, and [`put`], which a sync calls to write it onto a Kindle whose own `build.sha256`
//! names another build or none.

use std::path::Path;

use anyhow::Result;

use crate::device::{TPath, Transport};
use crate::import::APP_DIR;
use readinglog_native::update;

/// `STAMP`: the file naming a build: a `sha256sum` line for each file it ships under the extension
/// folder, which `build.sh` writes after them.
pub const STAMP: &str = "build.sha256";

/// `CARRIED`: the folder of the app's resources holding the build, where `./build.sh desktop`
/// puts it.
pub const CARRIED: &str = "kindle";

/// `CONFIG`: the build's KUAL manifest, its `<version>` stamped by `build.sh`.
const CONFIG: &str = "config.xml";

/// `Carried`: a whole build: each file its stamp names, with the bytes the stamp's digest states,
/// in the order [`put`] writes them, and the stamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    files: Vec<(String, Vec<u8>)>,
    stamp: Vec<u8>,
}

impl Carried {
    /// `of`: the build under `dir` where it is whole: its stamp stands, every file the stamp names
    /// stands with that digest, and its `config.xml` states `version`. `None` otherwise, as for a
    /// clone that never ran `./build.sh all`, which carries the tracked files and no stamp.
    pub fn of(dir: &Path, version: &str) -> Option<Self> {
        let stamp = std::fs::read(dir.join(STAMP)).ok()?;
        let mut files = Vec::new();
        for (digest, path) in listing(std::str::from_utf8(&stamp).ok()?)? {
            let bytes = std::fs::read(dir.join(&path)).ok()?;
            if update::digest(&bytes) != digest {
                return None;
            }
            files.push((path, bytes));
        }
        let (_, config) = files.iter().find(|(path, _)| path == CONFIG)?;
        if version_of(config)? != version {
            return None;
        }
        // `update::MARKER` after every file it runs with, as the Kindle's own update moves it.
        files.sort_by(|a, b| a.0.cmp(&b.0));
        files.sort_by_key(|(path, _)| path == update::MARKER);
        Some(Self { files, stamp })
    }
}

/// `listing`: each line of a stamp as its digest and its path; `None` where a line is neither, where
/// a path leaves the folder or names the stamp, or where no line stands.
fn listing(text: &str) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let (digest, path) = line.split_once(char::is_whitespace)?;
        // `sha256sum -b` marks a path with `*`.
        let path = path.trim_start().trim_start_matches('*');
        let hex = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
        let inside = !path.starts_with('/')
            && path
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..");
        if !hex || !inside || path == STAMP {
            return None;
        }
        out.push((digest.to_ascii_lowercase(), path.to_string()));
    }
    (!out.is_empty()).then_some(out)
}

/// `version_of`: the `<version>` a KUAL manifest states.
fn version_of(config: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(config).ok()?;
    let (_, after) = text.split_once("<version>")?;
    let (version, _) = after.split_once("</version>")?;
    Some(version.trim().to_string())
}

/// `Built`: what a sync did with the build the app carries.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum Built {
    /// `Unheld`: the app carries no whole build, and the Kindle's stamp was not read.
    #[default]
    Unheld,
    /// `Same`: the Kindle runs the build the app carries.
    Same,
    /// `Put`: the build went onto the Kindle.
    Put,
    /// `Failed`: writing it stopped, for this reason, the Kindle not stamped with it.
    Failed(String),
}

/// `put` writes `carried` into the extension folder on the Kindle `transport` holds where the
/// Kindle's own stamp names another build or none, `writing` called first: each file over its
/// counterpart, `bin/readinglog` next to last and the stamp last, so a cut leaves the Kindle's
/// stamp as it was and the next sync writes the build again. Nothing else in the folder is
/// touched. `put` answers whether it wrote.
pub fn put(carried: &Carried, transport: &dyn Transport, writing: impl FnOnce()) -> Result<bool> {
    let stamp = TPath::parse(APP_DIR).join(STAMP);
    let held = match transport.exists(&stamp)? {
        true => Some(transport.read(&stamp)?),
        false => None,
    };
    if held.as_deref() == Some(carried.stamp.as_slice()) {
        return Ok(false);
    }
    writing();
    for (path, bytes) in &carried.files {
        transport.write_atomic(&TPath::parse(&format!("{APP_DIR}/{path}")), bytes)?;
    }
    transport.write_atomic(&stamp, &carried.stamp)?;
    Ok(true)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::*;
    use crate::device::TEntry;
    use crate::device::mass_storage::transport::MassStorageTransport;
    use crate::tests::scratch;

    /// `staged`: a build under the scratch folder `name`, as `build.sh` stages one: `bin/readinglog`
    /// holding `binary`, its launcher, `config.xml` at `version`, `menu.json`, a `.DS_Store` the
    /// stamp passes over, and `build.sha256` naming the rest.
    pub(crate) fn staged(name: &str, version: &str, binary: &[u8]) -> PathBuf {
        let dir = scratch(name);
        let config = format!(
            "<extension><information><version>{version}</version></information></extension>\n"
        );
        let shipped: [(&str, &[u8]); 4] = [
            ("bin/readinglog", binary),
            ("bin/readinglog.sh", b"#!/bin/sh\n"),
            ("config.xml", config.as_bytes()),
            ("menu.json", b"{\"items\": []}\n"),
        ];
        let mut stamp = String::new();
        for (path, bytes) in shipped {
            write(&dir.join(path), bytes);
            stamp.push_str(&format!("{}  {path}\n", update::digest(bytes)));
        }
        write(&dir.join(".DS_Store"), b"Finder's own");
        write(&dir.join(STAMP), stamp.as_bytes());
        dir
    }

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// `kindle`: a Kindle's volume under the scratch folder `name`, its extension folder holding a
    /// record, settings, a cover, a backup and another build, `stamped` with that build's stamp.
    fn kindle(name: &str, stamped: bool) -> PathBuf {
        let root = scratch(name);
        let app = root.join(APP_DIR);
        for (path, bytes) in [
            ("sessions.tsv", &b"#readinglog\n"[..]),
            ("settings", b"figures=app\n"),
            ("covers/B1.jpg", b"\xff\xd8 a cover"),
            ("backups/readinglog-261201-090000.zip", b"PK a backup"),
            ("bin/readinglog", b"another build"),
            ("config.xml", b"<version>0.4.1</version>"),
        ] {
            write(&app.join(path), bytes);
        }
        if stamped {
            let line = format!("{}  bin/readinglog\n", update::digest(b"another build"));
            write(&app.join(STAMP), line.as_bytes());
        }
        root
    }

    /// `files`: every file under `dir`, by its path from `dir`, with its bytes.
    fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let mut open = vec![dir.to_path_buf()];
        while let Some(at) = open.pop() {
            for entry in std::fs::read_dir(&at).unwrap().flatten() {
                let path = entry.path();
                match path.is_dir() {
                    true => open.push(path),
                    false => {
                        let name = path.strip_prefix(dir).unwrap().to_string_lossy();
                        out.push((name.into_owned(), std::fs::read(&path).unwrap()));
                    }
                }
            }
        }
        out.sort();
        out
    }

    /// `Recording`: the Kindle mounted at a folder, keeping the path of every write and failing
    /// the write of a path ending in `failing`, where one is given.
    struct Recording {
        inner: MassStorageTransport,
        wrote: Mutex<Vec<String>>,
        failing: Option<&'static str>,
    }

    impl Recording {
        fn over(root: &Path, failing: Option<&'static str>) -> Self {
            Self {
                inner: MassStorageTransport::new(root.to_path_buf()),
                wrote: Mutex::new(Vec::new()),
                failing,
            }
        }

        fn wrote(&self) -> Vec<String> {
            self.wrote.lock().unwrap().clone()
        }
    }

    impl Transport for Recording {
        fn read(&self, path: &TPath) -> Result<Vec<u8>> {
            self.inner.read(path)
        }

        fn write_atomic(&self, path: &TPath, bytes: &[u8]) -> Result<()> {
            let at = path.to_string();
            if self.failing.is_some_and(|end| at.ends_with(end)) {
                anyhow::bail!("the cable came out");
            }
            self.wrote.lock().unwrap().push(at);
            self.inner.write_atomic(path, bytes)
        }

        fn exists(&self, path: &TPath) -> Result<bool> {
            self.inner.exists(path)
        }

        fn list(&self, dir: &TPath) -> Result<Vec<TEntry>> {
            self.inner.list(dir)
        }

        fn display_path(&self, path: &TPath) -> String {
            self.inner.display_path(path)
        }
    }

    #[test]
    fn a_whole_build_goes_onto_a_kindle_running_another_and_nothing_else_moves() {
        let staged = staged("build-put-staged", "0.4.2", b"this build");
        let carried = Carried::of(&staged, "0.4.2").unwrap();
        for stamped in [true, false] {
            let root = kindle(&format!("build-put-kindle-{stamped}"), stamped);
            let app = root.join(APP_DIR);
            let before = files(&app);
            let kindle = Recording::over(&root, None);
            let mut told = 0;
            assert!(put(&carried, &kindle, || told += 1).unwrap());
            assert_eq!(told, 1);
            // The launcher and the manifests, `bin/readinglog` after them, the stamp last.
            assert_eq!(
                kindle.wrote(),
                [
                    "extensions/readinglog/bin/readinglog.sh",
                    "extensions/readinglog/config.xml",
                    "extensions/readinglog/menu.json",
                    "extensions/readinglog/bin/readinglog",
                    "extensions/readinglog/build.sha256",
                ]
            );
            let shipped = [
                "bin/readinglog",
                "bin/readinglog.sh",
                "config.xml",
                "menu.json",
                STAMP,
            ];
            for path in shipped {
                assert_eq!(
                    std::fs::read(app.join(path)).unwrap(),
                    std::fs::read(staged.join(path)).unwrap(),
                    "{path}"
                );
            }
            // The record, the settings, the covers and the backups byte for byte, and no
            // `.partial` or `.DS_Store` beside them.
            let after = files(&app);
            let kept = |files: &[(String, Vec<u8>)]| -> Vec<(String, Vec<u8>)> {
                let ours = |path: &str| shipped.contains(&path);
                files.iter().filter(|(p, _)| !ours(p)).cloned().collect()
            };
            assert_eq!(kept(&after), kept(&before));
            assert_eq!(after.len(), kept(&before).len() + shipped.len());
            // Again: the Kindle runs it, and nothing is written.
            let again = Recording::over(&root, None);
            assert!(!put(&carried, &again, || panic!("nothing to write")).unwrap());
            assert!(again.wrote().is_empty());
        }
    }

    #[test]
    fn a_write_cut_midway_leaves_the_kindles_stamp_and_the_next_sync_writes_it_all() {
        let staged = staged("build-cut-staged", "0.4.2", b"this build");
        let carried = Carried::of(&staged, "0.4.2").unwrap();
        let root = kindle("build-cut-kindle", true);
        let app = root.join(APP_DIR);
        let stood = std::fs::read(app.join(STAMP)).unwrap();
        let cut = Recording::over(&root, Some("bin/readinglog"));
        let why = put(&carried, &cut, || {}).unwrap_err();
        assert_eq!(why.to_string(), "the cable came out");
        assert_eq!(std::fs::read(app.join(STAMP)).unwrap(), stood);
        assert_eq!(
            std::fs::read(app.join("bin/readinglog")).unwrap(),
            b"another build"
        );
        let whole = Recording::over(&root, None);
        assert!(put(&carried, &whole, || {}).unwrap());
        assert_eq!(whole.wrote().len(), 5);
        assert_eq!(
            std::fs::read(app.join(STAMP)).unwrap(),
            std::fs::read(staged.join(STAMP)).unwrap()
        );
    }

    #[test]
    fn a_build_short_of_whole_is_no_build() {
        let whole = staged("build-whole", "0.4.2", b"this build");
        assert!(Carried::of(&whole, "0.4.2").is_some());
        // Another version than the app's own.
        assert!(Carried::of(&whole, "0.4.3").is_none());
        // No stamp: a clone that never ran `./build.sh all`.
        let unstamped = staged("build-unstamped", "0.4.2", b"this build");
        std::fs::remove_file(unstamped.join(STAMP)).unwrap();
        assert!(Carried::of(&unstamped, "0.4.2").is_none());
        // A file off its digest, and one the stamp names gone.
        let off = staged("build-off", "0.4.2", b"this build");
        std::fs::write(off.join("bin/readinglog"), b"another build").unwrap();
        assert!(Carried::of(&off, "0.4.2").is_none());
        let gone = staged("build-gone", "0.4.2", b"this build");
        std::fs::remove_file(gone.join("menu.json")).unwrap();
        assert!(Carried::of(&gone, "0.4.2").is_none());
        // A line naming a path out of the folder, the stamp itself, or no digest.
        let d = update::digest(b"x");
        for odd in [
            format!("{d}  ../sessions.tsv"),
            format!("{d}  /mnt/us/documents/x"),
            format!("{d}  bin/../../x"),
            format!("{d}  {STAMP}"),
            "abc  menu.json".to_string(),
        ] {
            let dir = staged("build-odd", "0.4.2", b"this build");
            let mut stamp = std::fs::read_to_string(dir.join(STAMP)).unwrap();
            stamp.push_str(&format!("{odd}\n"));
            std::fs::write(dir.join(STAMP), stamp).unwrap();
            assert!(Carried::of(&dir, "0.4.2").is_none(), "{odd}");
        }
        // `sha256sum -b`'s `*` reads as the path it marks.
        let binary = staged("build-binary", "0.4.2", b"this build");
        let stamp = std::fs::read_to_string(binary.join(STAMP)).unwrap();
        std::fs::write(binary.join(STAMP), stamp.replace("  ", " *")).unwrap();
        assert!(Carried::of(&binary, "0.4.2").is_some());
    }
}
