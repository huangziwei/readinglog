//! [`LIVE_LOG`] holds the sitting in progress, [`LOG_DIR`] its rotated chunks, [`DUMP_DIR`]
//! the daily snapshots. [`collect_from`] reads all three and de-duplicates, a metric record
//! written over several lines read as one. [`keep_metrics_logged`] writes [`DEBUG_LOGGING`].

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// The live syslog, on the root filesystem's tmpfs.
pub const LIVE_LOG: &str = "/var/log/messages";

/// The directory holding [`LIVE_LOG`]'s rotated chunks, on flash.
pub const LOG_DIR: &str = "/var/local/log";

/// What a rotated chunk's name begins with.
const CHUNK_PREFIX: &str = "messages_";

/// The directory holding the daily snapshots.
pub const DUMP_DIR: &str = "/mnt/us/system/logbackup";

/// What a daily snapshot's name begins with: `log_backup_260807101501.txt.gz`.
const DUMP_PREFIX: &str = "log_backup_";

/// The pre-GM flag, which [`FASTMETRICS`] needs on every firmware to log a metric.
pub const PRE_GM: &str = "/PRE_GM_DEBUGGING_FEATURES_ENABLED__REMOVE_AT_GMC";

/// The flag [`FASTMETRICS`] from 5.20.3 needs beside [`PRE_GM`], read as it starts.
pub const DEBUG_LOGGING: &str = "/var/local/system/FASTMETRICS_DEBUG_LOGGING";

/// The `fastmetrics` daemon, its bytes naming [`DEBUG_LOGGING`] where it reads it.
pub const FASTMETRICS: &str = "/usr/bin/fastmetrics";

/// What one read takes off flash at a time.
const READ_BUF: usize = 64 * 1024;

/// The most one line may take.
const LINE_CAP: usize = 64 * 1024;

/// What one pass took, and from where.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Sources {
    pub live: usize,
    pub chunks: usize,
    pub dumps: usize,
    /// Files passed over on their name alone.
    pub skipped: usize,
    /// Files that decoded only partway, giving up their intact prefix.
    pub truncated: usize,
}

/// The event lines a pass took, ordered and de-duplicated, and where from.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Collected {
    pub lines: Vec<String>,
    pub from: Sources,
}

/// Every marker line at or after `watermark`, across the three sources.
/// `watermark` is `YYMMDD:HHMMSS`, the shape a line begins with and a
/// filename encodes. `on` takes opened, to open.
pub fn collect_from(
    live: &Path,
    log_dir: &Path,
    dump_dir: &Path,
    watermark: &str,
    on: &mut dyn FnMut(usize, usize),
) -> Collected {
    let mut from = Sources::default();
    let dumps = dated(
        dump_dir,
        DUMP_PREFIX,
        dump_stamp,
        watermark,
        false,
        &mut from,
    );
    let chunks = dated(
        log_dir,
        CHUNK_PREFIX,
        chunk_stamp,
        watermark,
        true,
        &mut from,
    );
    let total = dumps.len() + chunks.len() + 1;
    let mut done = 0;
    on(done, total);
    let mut lines = BTreeSet::new();
    for path in dumps {
        if let Some(took) = scan(&path, watermark, &mut lines) {
            if !took.complete {
                from.truncated += 1;
            }
            from.dumps += took.kept;
        }
        done += 1;
        on(done, total);
    }
    // `live` ahead of `chunks`; `lines` de-duplicates what both hold.
    if let Some(took) = scan(live, watermark, &mut lines) {
        from.live += took.kept;
    }
    done += 1;
    on(done, total);
    for path in chunks {
        if let Some(took) = scan(&path, watermark, &mut lines) {
            from.chunks += took.kept;
        }
        done += 1;
        on(done, total);
    }
    Collected {
        lines: lines.into_iter().collect(),
        from,
    }
}

/// What [`keep_metrics_logged`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricsLogged {
    /// [`PRE_GM`] is missing, and [`FASTMETRICS`] logs no metric on any firmware.
    Never,
    /// [`DEBUG_LOGGING`] stands, untouched.
    Stood,
    /// [`DEBUG_LOGGING`] is written. `restart`: [`FASTMETRICS`] reads it, as it starts.
    Written { restart: bool },
}

/// Write [`DEBUG_LOGGING`] under `root` where [`PRE_GM`] stands and it does not, answering
/// whether [`FASTMETRICS`] reads it. A 5.20.3 [`FASTMETRICS`] logs no page turn, no page and
/// no `cde_key` without it.
pub fn keep_metrics_logged(root: &Path) -> std::io::Result<MetricsLogged> {
    let under = |path: &str| root.join(path.trim_start_matches('/'));
    if !under(PRE_GM).exists() {
        return Ok(MetricsLogged::Never);
    }
    let flag = under(DEBUG_LOGGING);
    if flag.exists() {
        return Ok(MetricsLogged::Stood);
    }
    std::fs::write(&flag, b"")?;
    let wanted = DEBUG_LOGGING.as_bytes();
    let restart = std::fs::read(under(FASTMETRICS))
        .is_ok_and(|daemon| daemon.windows(wanted.len()).any(|w| w == wanted));
    Ok(MetricsLogged::Written { restart })
}

/// The files in `dir` worth opening: each one `stamp_of` reads no stamp from, then the dated
/// ones from `watermark` on, oldest first. `straddle` keeps the newest dated file at or before
/// `watermark` too.
fn dated(
    dir: &Path,
    prefix: &str,
    stamp_of: fn(&str) -> Option<String>,
    watermark: &str,
    straddle: bool,
    from: &mut Sources,
) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut unstamped: Vec<PathBuf> = Vec::new();
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(prefix) {
            continue;
        }
        match stamp_of(&name) {
            Some(stamp) => found.push((stamp, entry.path())),
            None => unstamped.push(entry.path()),
        }
    }
    unstamped.sort();
    found.sort();
    let first = match (watermark.is_empty(), straddle) {
        (true, _) => 0,
        (false, true) => found
            .iter()
            .rposition(|(stamp, _)| stamp.as_str() <= watermark)
            .unwrap_or(0),
        (false, false) => found
            .iter()
            .position(|(stamp, _)| stamp.as_str() > watermark)
            .unwrap_or(found.len()),
    };
    from.skipped += first;
    unstamped.extend(found.split_off(first).into_iter().map(|(_, p)| p));
    unstamped
}

/// `log_backup_260807101501.gz` → `260807:101501`.
fn dump_stamp(name: &str) -> Option<String> {
    let digits: String = name
        .strip_prefix(DUMP_PREFIX)?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (digits.len() == 12).then(|| format!("{}:{}", &digits[..6], &digits[6..]))
}

/// `messages_00000807_20260807101501.gz` → `260807:101501`.
fn chunk_stamp(name: &str) -> Option<String> {
    let digits: String = name
        .strip_prefix(CHUNK_PREFIX)?
        .rsplit_once('.')?
        .0
        .rsplit_once('_')?
        .1
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (digits.len() == 14).then(|| format!("{}:{}", &digits[2..8], &digits[8..]))
}

/// What one file gave up.
struct Took {
    /// Marker lines held, duplicates of another file's included.
    kept: usize,
    /// False on a truncated decode, leaving the lines before the cut.
    complete: bool,
}

/// Insert every marker line in `path` at or after `watermark` into `lines`,
/// gunzipping a gzipped file on the way. `path` is read a line at a time,
/// never held whole. `None` where `path` gave up no bytes.
fn scan(path: &Path, watermark: &str, lines: &mut BTreeSet<String>) -> Option<Took> {
    let mut file = BufReader::with_capacity(READ_BUF, File::open(path).ok()?);
    let gzipped = file
        .fill_buf()
        .is_ok_and(|head| head.starts_with(&[0x1f, 0x8b]));
    match gzipped {
        true => take_events(
            BufReader::with_capacity(READ_BUF, flate2::read::GzDecoder::new(file)),
            watermark,
            lines,
        ),
        false => take_events(file, watermark, lines),
    }
}

/// Insert every marker line `src` holds at or after `watermark`, a record's body lines joined
/// onto the head [`super::metric::opens`] reads, and answer with how many. `None` where `src`
/// gave up no bytes at all.
fn take_events(
    mut src: impl BufRead,
    watermark: &str,
    lines: &mut BTreeSet<String>,
) -> Option<Took> {
    let mut took = Took {
        kept: 0,
        complete: true,
    };
    let mut raw = Vec::new();
    let mut any = false;
    // `open`: a kept metric head, its body lines being joined onto it.
    let mut open: Option<String> = None;
    loop {
        match read_line(&mut src, &mut raw) {
            Ok(true) => any = true,
            Ok(false) => break,
            Err(_) => {
                took.complete = false;
                break;
            }
        }
        // `raw` may carry bytes that are not UTF-8.
        let line = String::from_utf8_lossy(&raw);
        if let Some(mut head) = open.take() {
            if let Some(body) = super::line::continued(&line) {
                join(&mut head, body);
                // `]` closes the record.
                match body.starts_with(']') {
                    true => keep(head, lines, &mut took),
                    false => open = Some(head),
                }
                continue;
            }
            // `head` is kept, whole or not, at its own `writer`'s next line or at a line
            // `super::metric::opens` reads, and stays open across another `writer`'s lines.
            match writer(&line) == writer(&head) || super::metric::opens(&line) {
                true => keep(head, lines, &mut took),
                false => open = Some(head),
            }
        }
        // `family` is the whole cost of this loop: three probes over a line
        // that carries no marker, not all thirteen.
        if super::family(&line).is_none() {
            continue;
        }
        // `line` continuing a record not kept belongs to that record.
        if super::line::continued(&line).is_some() {
            continue;
        }
        // `line` is kept where `line_stamp` cannot read it.
        if let Some(stamp) = super::line::line_stamp(&line)
            && !watermark.is_empty()
            && stamp < watermark
        {
            continue;
        }
        if super::metric::opens(&line) {
            open = Some(line.into_owned());
            continue;
        }
        took.kept += 1;
        lines.insert(line.into_owned());
    }
    if let Some(head) = open {
        keep(head, lines, &mut took);
    }
    any.then_some(took)
}

/// The process a line names past its stamp, `fastmetrics[6769]:` and the like.
fn writer(line: &str) -> Option<&str> {
    line.split(' ').nth(1)
}

/// `body` onto `head` past one space, the line 5.18 writes the record as; `head` past
/// [`LINE_CAP`] takes no more.
fn join(head: &mut String, body: &str) {
    if head.len() + 1 + body.len() <= LINE_CAP {
        head.push(' ');
        head.push_str(body);
    }
}

/// `line` into `lines`, counted in `took`.
fn keep(line: String, lines: &mut BTreeSet<String>, took: &mut Took) {
    took.kept += 1;
    lines.insert(line);
}

/// One line of `src` into `raw`, without its ending, answering whether there was one. `raw`
/// takes at most [`LINE_CAP`] bytes of it, and the rest is dropped.
fn read_line(src: &mut impl BufRead, raw: &mut Vec<u8>) -> std::io::Result<bool> {
    raw.clear();
    let mut any = false;
    let mut ended = false;
    while !ended {
        let buf = src.fill_buf()?;
        if buf.is_empty() {
            break;
        }
        any = true;
        let upto = match buf.iter().position(|b| *b == b'\n') {
            Some(at) => {
                ended = true;
                at
            }
            None => buf.len(),
        };
        let room = LINE_CAP.saturating_sub(raw.len());
        raw.extend_from_slice(&buf[..upto.min(room)]);
        src.consume(upto + usize::from(ended));
    }
    // `raw` gives up the carriage return of a CRLF ending.
    if ended && raw.last() == Some(&b'\r') {
        raw.pop();
    }
    Ok(any)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "260807:101501 cvm[6144]: I ReadingTimerController:Information::NextPage,TotalTime:7390020,CurrentPos:YJPosition: A:1,EndPos:YJPosition: B:148207,PosLeft:1;";
    const LATER: &str = "260807:120000 cvm[6144]: I ReadingTimerController:Information::NextPage,TotalTime:7400020,CurrentPos:YJPosition: A:2,EndPos:YJPosition: B:148207,PosLeft:1;";
    const NOISE: &str = "260807:101502 kernel: I mmc0: something entirely unrelated";

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("readinglog-source-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        dir
    }

    /// [`take_events`] over `text`, answering the lines it held.
    fn took(text: &str, watermark: &str, out: &mut BTreeSet<String>) -> usize {
        take_events(text.as_bytes(), watermark, out).map_or(0, |t| t.kept)
    }

    #[test]
    fn a_name_gives_up_the_instant_it_encodes() {
        assert_eq!(
            dump_stamp("log_backup_260807101501.gz").as_deref(),
            Some("260807:101501")
        );
        assert_eq!(
            chunk_stamp("messages_00000807_20260807101501.gz").as_deref(),
            Some("260807:101501")
        );
        assert_eq!(dump_stamp("log_backup_short.gz"), None);
        assert_eq!(chunk_stamp("messages"), None);
    }

    #[test]
    fn only_marker_lines_are_taken_and_only_from_the_watermark_on() {
        let text = [PAGE, NOISE, LATER].join("\n");
        let mut out = BTreeSet::new();
        assert_eq!(took(&text, "", &mut out), 2);
        out.clear();
        // `watermark` is the first line taken.
        assert_eq!(took(&text, "260807:101501", &mut out), 2);
        out.clear();
        assert_eq!(took(&text, "260807:110000", &mut out), 1);
        assert_eq!(Vec::from_iter(out), vec![LATER.to_string()]);
    }

    /// `ereader_book_page_turn` in 5.20's shape: a line for the head and one for each body line.
    const TURN_LINES: &str = "261111:103650.178 fastmetrics[6769]: D fastmetrics:KindleFastMetricsPublisher:[50308.943463]: Emitting a new record. SchemaName[ereader_book_page_turn], Fields[{
261111:103650.178 \t\"action_id\" : \"NextPageTurnWithSWIPE\",
261111:103650.178 \t\"book_format\" : \"YJ Reflowable\",
261111:103650.178 \t\"failure_key\" : \"NextPageTurn.SUCCESS\"
261111:103650.179 }
261111:103650.179 ].";

    /// [`TURN_LINES`] as the one line [`take_events`] joins it into.
    const TURN: &str = "261111:103650.178 fastmetrics[6769]: D fastmetrics:KindleFastMetricsPublisher:[50308.943463]: Emitting a new record. SchemaName[ereader_book_page_turn], Fields[{ \t\"action_id\" : \"NextPageTurnWithSWIPE\", \t\"book_format\" : \"YJ Reflowable\", \t\"failure_key\" : \"NextPageTurn.SUCCESS\" } ].";

    /// `ereader_book_consume_content`, a timer line, then the `cde_key` record, each over lines.
    const PAGE_LINES: &str = "261215:173135.010 fastmetrics[6769]: D fastmetrics:KindleFastMetricsPublisher:[1.0]: Emitting a new record. SchemaName[ereader_book_consume_content], Fields[{
261215:173135.010 \t\"context\" : \"Book:Reading:MainContent\",
261215:173135.010 \t\"end_position\" : 4650,
261215:173135.010 \t\"span_type\" : \"Text\",
261215:173135.010 \t\"start_position\" : 3040,
261215:173135.010 \t\"words_count\" : 304
261215:173135.010 }
261215:173135.010 ].
261215:173135.200 java[6690]: I ReadingTimerController:Information::Handling Reading event :1: reason :1
261215:173135.300 fastmetrics[6769]: D fastmetrics:KindleFastMetricsPublisher:[1.3]: Emitting a new record. SchemaName[ereader_reader_page_turn_latency_ops], Fields[{
261215:173135.300 \t\"action\" : \"PageTurnTotalTime\",
261215:173135.300 \t\"cde_key\" : \"B00OKPCRLG\",
261215:173135.300 \t\"latency\" : 732
261215:173135.300 }
261215:173135.300 ].";

    #[test]
    fn a_record_written_over_lines_is_read_as_the_one_line_5_18_writes() {
        let mut out = BTreeSet::new();
        assert_eq!(took(TURN_LINES, "", &mut out), 1);
        assert_eq!(Vec::from_iter(out), vec![TURN.to_string()]);
        assert_eq!(
            super::super::metric::metric(TURN),
            Some(super::super::metric::Metric::Forward)
        );

        let mut out = BTreeSet::new();
        assert_eq!(took(PAGE_LINES, "", &mut out), 3);
        let held: Vec<&String> = out.iter().collect();
        assert_eq!(
            super::super::metric::metric(held[0]),
            Some(super::super::metric::Metric::Page {
                words: 304,
                start: 3040,
                end: 4650,
            })
        );
        assert!(super::super::is_timer(held[1]));
        assert_eq!(super::super::metric::cde_key(held[2]), Some("B00OKPCRLG"));
    }

    #[test]
    fn a_body_line_is_never_read_as_a_line_of_its_own() {
        // `text` opens on a body line with no head, then `java_deprecation_monitor`, which no
        // marker names, its body naming `ReadingTimerController`.
        let text = "261116:060541.700 \t\"count\" : 1
261116:060541.743 fastmetrics[9462]: D fastmetrics:KindleFastMetricsPublisher:[64.6]: Emitting a new record. SchemaName[java_deprecation_monitor], Fields[{
261116:060541.743 \t\"java_class_or_window_name\" : \"ebook.booklet.reader.plugin.timer.ReadingTimerController=f;\"
261116:060541.743 }
261116:060541.743 ].";
        let mut out = BTreeSet::new();
        assert_eq!(took(text, "", &mut out), 0, "{out:?}");
    }

    #[test]
    fn a_line_another_process_writes_between_a_record_s_lines_leaves_it_whole() {
        let power = "261111:103650.178 powerd[2591]: I lipc:evts:name=goingToScreenSaver, origin=com.lab126.powerd, fparam=2:Event sent";
        let kernel = "261111:103650.178 kernel: [50308.9] hwtcon: update";
        let lines: Vec<&str> = TURN_LINES.lines().collect();
        let mut text = vec![lines[0], lines[1], power, kernel];
        text.extend(&lines[2..]);
        let mut out = BTreeSet::new();
        assert_eq!(took(&text.join("\n"), "", &mut out), 2);
        assert_eq!(
            Vec::from_iter(out),
            vec![TURN.to_string(), power.to_string()]
        );
    }

    #[test]
    fn a_record_its_own_process_cuts_short_keeps_what_came_before_it() {
        let next = "261111:103650.300 fastmetrics[6769]: I fastmetrics:publisher:queue drained";
        let lines: Vec<&str> = TURN_LINES.lines().collect();
        let text = [lines[0], lines[1], next, lines[2]].join("\n");
        let mut out = BTreeSet::new();
        assert_eq!(took(&text, "", &mut out), 1);
        assert_eq!(
            Vec::from_iter(out),
            vec![format!("{} {}", lines[0], &lines[1][18..])]
        );
    }

    #[test]
    fn a_record_the_file_ends_inside_is_kept_as_far_as_it_goes() {
        let lines: Vec<&str> = TURN_LINES.lines().collect();
        let mut out = BTreeSet::new();
        assert_eq!(took(&lines[..2].join("\n"), "", &mut out), 1);
        assert_eq!(
            super::super::metric::metric(out.first().expect("the record")),
            Some(super::super::metric::Metric::Forward)
        );
    }

    #[test]
    fn a_record_under_the_watermark_goes_with_its_body() {
        let mut out = BTreeSet::new();
        assert_eq!(took(TURN_LINES, "261111:103651", &mut out), 0, "{out:?}");
    }

    #[test]
    fn a_line_running_past_the_cap_is_cut_at_it() {
        let run = format!("{PAGE}{}", "x".repeat(LINE_CAP));
        let text = [run.as_str(), LATER].join("\n");
        let mut out = BTreeSet::new();
        // `run` is held to `LINE_CAP`, and `LATER` behind it stays whole.
        assert_eq!(took(&text, "", &mut out), 2);
        assert!(out.iter().any(|line| line.len() == LINE_CAP));
        assert!(out.contains(LATER));
    }

    #[test]
    fn a_pass_reports_each_file_it_opens_against_the_count_to_open() {
        let dir = tmp("progress");
        let (log_dir, dump_dir) = (dir.join("log"), dir.join("dumps"));
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::create_dir_all(&dump_dir).unwrap();
        let live = dir.join("messages");
        std::fs::write(&live, format!("{PAGE}\n")).unwrap();
        std::fs::write(log_dir.join("messages_00000807_20260807101501.gz"), PAGE).unwrap();
        std::fs::write(dump_dir.join("log_backup_260807101501.gz"), PAGE).unwrap();
        std::fs::write(dump_dir.join("log_backup_260808101501.gz"), PAGE).unwrap();

        let mut seen: Vec<(usize, usize)> = Vec::new();
        collect_from(&live, &log_dir, &dump_dir, "", &mut |done, total| {
            seen.push((done, total))
        });
        // `4`: two dumps, one chunk and the live log.
        assert_eq!(seen, vec![(0, 4), (1, 4), (2, 4), (3, 4), (4, 4)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_three_sources_are_read_and_de_duplicated() {
        let dir = tmp("collect");
        let (log_dir, dump_dir) = (dir.join("log"), dir.join("dumps"));
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::create_dir_all(&dump_dir).unwrap();
        let live = dir.join("messages");
        // `PAGE` in all three, and `LATER` only in the live log.
        std::fs::write(&live, format!("{PAGE}\n{LATER}\n")).unwrap();
        std::fs::write(log_dir.join("messages_00000807_20260807101501.gz"), PAGE).unwrap();
        std::fs::write(dump_dir.join("log_backup_260807101501.gz"), PAGE).unwrap();

        let got = collect_from(&live, &log_dir, &dump_dir, "", &mut |_, _| {});
        assert_eq!(got.lines, vec![PAGE.to_string(), LATER.to_string()]);
        assert_eq!(got.from.live, 2);
        assert_eq!(got.from.chunks, 1);
        assert_eq!(got.from.dumps, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dump_stamped_at_or_before_the_watermark_is_never_opened() {
        let dir = tmp("skip");
        let (log_dir, dump_dir) = (dir.join("log"), dir.join("dumps"));
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::create_dir_all(&dump_dir).unwrap();
        // `log_backup_260809101501.gz` carries `PAGE` as well as `newer`.
        let newer = PAGE.replace("260807:101501", "260809:101501");
        std::fs::write(dump_dir.join("log_backup_260807101501.gz"), PAGE).unwrap();
        std::fs::write(
            dump_dir.join("log_backup_260809101501.gz"),
            format!("{PAGE}\n{newer}\n"),
        )
        .unwrap();

        let got = collect_from(
            &dir.join("nothing"),
            &log_dir,
            &dump_dir,
            "260808:000000",
            &mut |_, _| {},
        );
        assert_eq!(got.from.skipped, 1);
        // `log_backup_260807101501.gz` is unopened, and `PAGE` in the newer dump dropped.
        assert_eq!(got.lines, vec![newer]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_chunk_straddling_the_watermark_is_still_opened() {
        let dir = tmp("straddle");
        let (log_dir, dump_dir) = (dir.join("log"), dir.join("dumps"));
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::create_dir_all(&dump_dir).unwrap();
        // `messages_00000807_20260807110000.gz` holds `PAGE`, stamped 10:15, below the
        // watermark `260807:120000`.
        std::fs::write(log_dir.join("messages_00000807_20260807110000.gz"), PAGE).unwrap();
        std::fs::write(log_dir.join("messages_00000807_20260807130000.gz"), LATER).unwrap();

        let got = collect_from(
            &dir.join("nothing"),
            &log_dir,
            &dump_dir,
            "260807:120000",
            &mut |_, _| {},
        );
        assert_eq!(got.from.skipped, 0);
        assert_eq!(got.lines, vec![LATER.to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_whose_name_gives_no_stamp_is_opened_whatever_the_watermark() {
        let dir = tmp("unstamped");
        let (log_dir, dump_dir) = (dir.join("log"), dir.join("dumps"));
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::create_dir_all(&dump_dir).unwrap();
        std::fs::write(dump_dir.join("log_backup_260807101501.gz"), PAGE).unwrap();
        std::fs::write(dump_dir.join("log_backup_short.gz"), LATER).unwrap();
        std::fs::write(log_dir.join("messages_00000807_20260807100000.gz"), PAGE).unwrap();
        std::fs::write(log_dir.join("messages_odd.gz"), LATER).unwrap();

        let got = collect_from(
            &dir.join("nothing"),
            &log_dir,
            &dump_dir,
            "260807:110000",
            &mut |_, _| {},
        );
        // `log_backup_260807101501.gz` is the one file skipped.
        assert_eq!(got.from.skipped, 1);
        assert_eq!((got.from.dumps, got.from.chunks), (1, 1));
        assert_eq!(got.lines, vec![LATER.to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_gzipped_file_and_a_plain_one_read_the_same() {
        use std::io::Write as _;
        let dir = tmp("gzip");
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(PAGE.as_bytes()).unwrap();
        let gz = dir.join("gz");
        std::fs::write(&gz, enc.finish().unwrap()).unwrap();
        let plain = dir.join("plain");
        std::fs::write(&plain, PAGE).unwrap();

        let (mut a, mut b) = (BTreeSet::new(), BTreeSet::new());
        let took_gz = scan(&gz, "", &mut a).expect("a gzipped file");
        let took_plain = scan(&plain, "", &mut b).expect("a plain file");
        assert_eq!(a, b);
        assert_eq!(a, BTreeSet::from([PAGE.to_string()]));
        assert!(took_gz.complete && took_plain.complete);
        // `scan` answers `None` for an empty file.
        let empty = dir.join("empty");
        std::fs::write(&empty, b"").unwrap();
        assert!(scan(&empty, "", &mut BTreeSet::new()).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `path` under `root`, as [`keep_metrics_logged`] reads it.
    fn under(root: &Path, path: &str) -> PathBuf {
        root.join(path.trim_start_matches('/'))
    }

    /// A Kindle's root under `name`: [`PRE_GM`] where `pre_gm`, the directory
    /// [`DEBUG_LOGGING`] goes in, and a `fastmetrics` made of `daemon`.
    fn kindle(name: &str, pre_gm: bool, daemon: &[u8]) -> PathBuf {
        let root = tmp(name);
        let system = under(&root, DEBUG_LOGGING);
        std::fs::create_dir_all(system.parent().unwrap()).unwrap();
        let fastmetrics = under(&root, FASTMETRICS);
        std::fs::create_dir_all(fastmetrics.parent().unwrap()).unwrap();
        std::fs::write(fastmetrics, daemon).unwrap();
        if pre_gm {
            std::fs::write(under(&root, PRE_GM), b"").unwrap();
        }
        root
    }

    #[test]
    fn the_flag_is_written_beside_the_pre_gm_flag_and_fastmetrics_restarted_where_it_wants_it() {
        // `wants` names [`DEBUG_LOGGING`] among its bytes, as a 5.20.3 daemon does.
        let wants = [b"\x7fELF\0".as_slice(), DEBUG_LOGGING.as_bytes(), b"\0"].concat();
        let root = kindle("metrics-5203", true, &wants);
        assert_eq!(
            keep_metrics_logged(&root).unwrap(),
            MetricsLogged::Written { restart: true }
        );
        assert!(under(&root, DEBUG_LOGGING).exists());
        assert_eq!(keep_metrics_logged(&root).unwrap(), MetricsLogged::Stood);
        let _ = std::fs::remove_dir_all(&root);

        let root = kindle("metrics-5202", true, b"\x7fELF\0Emitting a new record.\0");
        assert_eq!(
            keep_metrics_logged(&root).unwrap(),
            MetricsLogged::Written { restart: false }
        );
        assert!(under(&root, DEBUG_LOGGING).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn without_the_pre_gm_flag_nothing_is_written() {
        let root = kindle("metrics-no-pre-gm", false, DEBUG_LOGGING.as_bytes());
        assert_eq!(keep_metrics_logged(&root).unwrap(), MetricsLogged::Never);
        assert!(!under(&root, DEBUG_LOGGING).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_flag_that_cannot_be_written_is_an_error() {
        // No `/var/local/system` to write it in.
        let root = tmp("metrics-no-system");
        std::fs::write(under(&root, PRE_GM), b"").unwrap();
        assert!(keep_metrics_logged(&root).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
