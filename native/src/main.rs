//! Reading Log — reading statistics on a Kindle, from the Kindle's own logs. `main` takes
//! four modes: none collects then draws, `--collect` collects alone, `--dump` prints the
//! record, `--version` states its version.

use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;

use anyhow::{Context, Result};

use readinglog_native::eink::buttons::Buttons;
use readinglog_native::eink::fb::Framebuffer;
use readinglog_native::eink::input::Input;
use readinglog_native::eink::touch::Touch;
use readinglog_native::log::source::{self, MetricsLogged};
use readinglog_native::orientation::Orientation;
use readinglog_native::record::Record;
use readinglog_native::stats::Stats;
use readinglog_native::{
    app, applog, backup, clippings, date, font, highlights, identify, lang, library, record,
    settings, sidecar, ui, vocab, zone,
};

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    // `show` states the version in its header block; `--collect` and `--dump` state it on
    // this line.
    if matches!(mode.as_str(), "--collect" | "--dump") {
        eprintln!(
            "build: {} {}",
            readinglog_native::update::VERSION,
            readinglog_native::update::BUILD
        );
    }
    // `applog::trim` bounds the log ahead of its first line, in the two modes that write to it.
    if matches!(mode.as_str(), "--collect" | "")
        && let Some(cut) = applog::trim(Path::new(applog::LOG_PATH), applog::CEILING)
    {
        eprintln!(
            "log: trimmed {} B to {} B, {} blocks",
            cut.before, cut.after, cut.blocks
        );
    }
    // `keep_metrics_logged` runs here for `--collect`, and in `show` under its header block.
    let restarting = (mode == "--collect").then(keep_metrics_logged).flatten();
    let result = match mode.as_str() {
        "--collect" => collect().map(|_| ()),
        "--dump" => dump(),
        "--version" => version(),
        _ => show(),
    };
    // `restarting` is joined, its outcome logged before the exit.
    if let Some(restarting) = restarting {
        let _ = restarting.join();
    }
    // `err` is logged with its build, and the exit status is 1.
    if let Err(err) = result {
        eprintln!(
            "!! readinglog: {err:#} — build {} {}",
            readinglog_native::update::VERSION,
            readinglog_native::update::BUILD,
        );
        std::process::exit(1);
    }
}

/// The `initctl` [`restart_fastmetrics`] runs.
const INITCTL: &str = "/sbin/initctl";

/// [`source::keep_metrics_logged`] at `/`, its outcome logged, then [`restart_fastmetrics`]
/// where it answers `restart: true`. Answers that restart's thread.
fn keep_metrics_logged() -> Option<JoinHandle<()>> {
    match source::keep_metrics_logged(Path::new("/")) {
        Ok(MetricsLogged::Written { restart: true }) => {
            eprintln!(
                "fastmetrics: {} written, restarting fastmetrics to log page turns",
                source::DEBUG_LOGGING
            );
            restart_fastmetrics()
        }
        Ok(MetricsLogged::Written { restart: false }) => {
            eprintln!(
                "fastmetrics: {} written, for firmware from 5.20.3",
                source::DEBUG_LOGGING
            );
            None
        }
        Ok(MetricsLogged::Never | MetricsLogged::Stood) => None,
        Err(err) => {
            eprintln!(
                "!! fastmetrics: {} not written: {err}",
                source::DEBUG_LOGGING
            );
            None
        }
    }
}

/// `initctl restart fastmetrics`, answering the thread that waits on it.
fn restart_fastmetrics() -> Option<JoinHandle<()>> {
    let child = Command::new(INITCTL)
        .args(["restart", "fastmetrics"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let child = match child {
        Ok(child) => child,
        Err(err) => {
            eprintln!("!! fastmetrics: {INITCTL} did not run: {err}");
            return None;
        }
    };
    Some(std::thread::spawn(move || match child.wait_with_output() {
        Ok(out) if out.status.success() => eprintln!("fastmetrics: restarted"),
        Ok(out) => eprintln!(
            "!! fastmetrics: not restarted, {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        Err(err) => eprintln!("!! fastmetrics: not restarted: {err}"),
    }))
}

/// `VERSION` on a line of its own, opening no display, no log and no record.
fn version() -> Result<()> {
    println!("{}", readinglog_native::update::VERSION);
    Ok(())
}

/// [`collect_into`] the record on disk, logged as `applog::Mode::Collect`, and answer with
/// the record.
fn collect() -> Result<Record> {
    let dir = Path::new(record::RECORD_DIR);
    let mut seen = record::Seen::of(dir);
    let mut record = Record::open(dir);
    let said = collect_into(&mut record, dir, &mut seen, &mut |_, _| {});
    said.state(&applog::stamp_now(), applog::Mode::Collect);
    Ok(record)
}

/// [`backup::drop_nested`], then `record.update` with `on` told log files opened and log
/// files to open, then the library, identification and highlights. `seen` is the record's
/// file as last read or written.
fn collect_into(
    record: &mut Record,
    dir: &Path,
    seen: &mut Option<record::Seen>,
    on: &mut dyn FnMut(usize, usize),
) -> applog::Launch {
    let mut said = applog::Launch::default();
    match backup::drop_nested(dir, record) {
        Ok(Some((went, at))) => eprintln!(
            "record: {went} nested sittings dropped, backed up first to {}",
            at.display()
        ),
        Ok(None) => {}
        Err(err) => eprintln!("!! record: the nested sittings stand: {err}"),
    }
    let pass = record.update(on);
    // `pass.rewound`: the seconds a clock stepping back pulled the watermark
    // back by, the span under it read again.
    if pass.rewound > 0 {
        eprintln!(
            "clock: the Kindle stepped back {}, and the log was read again from there",
            date::duration(pass.rewound, lang::Lang::English.strings()),
        );
    }
    // `library::read` first, `record.remember` taking what it states.
    let books = library::read();
    let stated = record.remember(&books);
    // `identify::asked` reads both gates off a walk that opens nothing, and `sidecars` opens
    // no sidecar where both stand.
    let clips = Path::new(clippings::CLIPPINGS_FILE);
    let documents = Path::new(sidecar::DOCUMENTS_DIR);
    let (survey, identifying, highlights) =
        identify::asked(record, Path::new(vocab::VOCAB_DB), clips, documents);
    let sidecars = match identifying.is_some() || highlights {
        true => identify::sidecars_for(
            record,
            documents,
            identifying.is_some(),
            highlights.then_some(dir),
        ),
        false => sidecar::Sidecars::default(),
    };
    // `clippings` is read once for `wants_clips` and `highlights` both: witnesses to
    // `identify::from_sources`, highlights to `highlights::fold`.
    let wants_clips =
        identifying.is_some() && record.wants_identifying(record::IdentifiedBy::Clippings);
    let clippings = match highlights || wants_clips {
        true => clippings::read(clips),
        false => Vec::new(),
    };
    // `gated`: the pass moved the gate, which saves the record like any other change.
    let gated = identifying.is_some();
    // `record.clock.observe` takes the clocks `clippings` and `sidecars` show, ahead of the
    // two passes that place instants on that clock.
    if record
        .clock
        .observe(highlights::clocks_seen(&clippings, &sidecars))
    {
        let held: Vec<String> = record
            .clock
            .offsets()
            .iter()
            .map(|o| zone::hhmm(*o))
            .collect();
        eprintln!(
            "clock: {} seen, {}",
            record.clock.rows().len(),
            held.join(" ")
        );
    }
    let identified = identifying.map(|gate| {
        let out = identify::from_sources(record, &clippings, &sidecars);
        // `gate` as it stood before the pass.
        record.sources = Some(gate);
        out
    });
    let merge = match highlights {
        true => highlights::fold(record, clips, &clippings, &sidecars, &survey),
        false => highlights::Merge::default(),
    };
    let covers = record.keep_covers(dir);
    let refreshed = stated + identified.map_or(0, |r| r.found()) + covers.kept;
    said.log = Some(format!(
        "log={}/{}l{}c{}d{}s",
        pass.lines, pass.from.live, pass.from.chunks, pass.from.dumps, pass.from.skipped,
    ));
    said.sittings = Some(format!(
        "s=+{}~{}/{}",
        pass.added,
        pass.extended,
        record.sittings.len()
    ));
    said.library = Some(format!("cat={}/{stated}", books.len()));
    said.record = Some(format!("rec={}b", record.books.len()));
    said.covers = Some(covers.said());
    said.identify = identified.as_ref().and_then(identified_said);
    said.highlights = highlights_said(&merge);
    // `covers.lost_said` names every book whose cover the Kindle has lost, on one line.
    if let Some(lost) = covers.lost_said() {
        eprintln!("covers: the Kindle has lost covers for {lost}");
    }
    // `record` is left unwritten where nothing changed it.
    if pass.added + pass.extended + refreshed == 0 && !merge.read && !gated {
        return said;
    }
    // `record.keep` failing leaves `record` drawable and unsaved.
    if let Err(err) = record.keep(dir, seen) {
        eprintln!("!! collect: the record was not written: {err}");
    }
    said
}

/// `identified` on one line, and `None` where its sources looked nothing up.
fn identified_said(identified: &identify::Identified) -> Option<String> {
    if identified.lookups + identified.clippings + identified.sidecars == 0 {
        return None;
    }
    Some(format!(
        "id={}v{}c{}s/{}?{}",
        identified.by_vocab,
        identified.by_clippings,
        identified.by_sidecars,
        identified.unidentified,
        identified.contested,
    ))
}

/// `merge` on one line, and `None` where `merge.read` is false.
fn highlights_said(merge: &highlights::Merge) -> Option<String> {
    if !merge.read {
        return None;
    }
    Some(format!(
        "ann={}c{}s{}p/{}L{}r{}?",
        merge.clippings, merge.sidecars, merge.parsed, merge.live, merge.retired, merge.unconfirmed,
    ))
}

/// `record` as text off `Stats::drawn`, one book a line.
fn dump() -> Result<()> {
    let record = collect()?;
    let (today, _) = date::now();
    let settings = settings::Settings::load(lang::Lang::detect());
    let stats = Stats::drawn(
        &record,
        today,
        settings.show_unidentified,
        settings.stats_from,
        settings.sitting_floor,
    );
    println!(
        "{} read over {} days, {} books, streak {} (longest {})",
        date::duration(stats.total_seconds, lang::Lang::English.strings()),
        stats.days_read(),
        stats.books.len(),
        stats.current_streak,
        stats.longest_streak,
    );
    for book in &stats.books {
        println!(
            "  {:>8}  {:>4} sittings  {:>3} days  {:>5}%  {}",
            date::duration(book.seconds, lang::Lang::English.strings()),
            book.sittings,
            book.days,
            if book.has_percent() {
                format!("{:.0}", book.percent)
            } else {
                "—".into()
            },
            book.title,
        );
    }
    Ok(())
}

/// [`ui::splash::Words`] with the fixed `headline` and `note`, at whatever `step` the
/// collect has reached.
fn launching<'a>(script: font::Script, note: &'a [String], step: &'a str) -> ui::splash::Words<'a> {
    ui::splash::Words {
        script,
        headline: "Reading Log",
        note,
        step,
    }
}

/// [`collect_into`] under the splash, then `app.run` on the screen.
fn show() -> Result<()> {
    let mut fb = Framebuffer::open().context("open the display")?;
    let orientation = Orientation::detect();
    let touch =
        Touch::open(orientation, fb.var.xres, fb.var.yres).context("open the touchscreen")?;
    // `input_said` is taken before `touch` goes to `Input`, for the header block.
    let input_said = touch.describe().to_string();
    // `Buttons::open` grabs the bezel before the first draw, and answers `None` on a model
    // with no page buttons; the header block states which.
    let buttons = Buttons::open().unwrap_or_else(|err| {
        eprintln!("?? buttons: {err:#} — running touch-only");
        None
    });
    let input_said = format!(
        "{input_said} {}",
        readinglog_native::eink::buttons::describe(buttons.as_ref())
    );
    let mut input = Input::new(touch, buttons);
    input.set_orientation(orientation);

    let dir = Path::new(record::RECORD_DIR);
    let mut seen = record::Seen::of(dir);
    let mut record = Record::open(dir);
    let theme = ui::theme::Theme::for_screen(fb.var.xres, fb.var.yres);
    let mut text = ui::text::TextRenderer::load(theme.body_px)?;
    // `applog::Header` holds what changes only with the build, the panel or the clock, and
    // `state` writes it where it differs from the block standing.
    applog::Header {
        version: readinglog_native::update::VERSION,
        build: readinglog_native::update::BUILD,
        arch: std::env::consts::ARCH,
        panel: format!(
            "{}x{} at {} ppi, body {} px, {}",
            fb.var.xres,
            fb.var.yres,
            theme.dpi(),
            theme.body_px,
            match readinglog_native::eink::fb::has_cfa() {
                true => "colour filter present",
                false => "no colour filter",
            },
        ),
        surface: fb.describe().to_string(),
        input: input_said,
        fonts: text.chain_summary(),
        record: record.said(),
        zone: zone::describe(date::epoch_now()),
    }
    .state(Path::new(applog::LOG_PATH));
    // `keep_metrics_logged` under the header block, its restart thread left unjoined.
    drop(keep_metrics_logged());
    // `ui::splash::show` paints ahead of the first gunzip, in the language
    // `lang::Lang::detect` answers.
    let splash_lang = lang::Lang::detect();
    let note = ui::splash::note(&record.watermark, splash_lang.strings());
    let script = font::Script::of_language(splash_lang.language_tag());
    ui::splash::show(
        &mut fb,
        &mut text,
        &theme,
        &launching(script, &note, ""),
        true,
    )?;

    let mut painted = 0;
    let mut said = collect_into(&mut record, dir, &mut seen, &mut |done, total| {
        if done == painted {
            return;
        }
        painted = done;
        let step = ui::splash::step(splash_lang.strings().step_logs, done, total);
        let step_said = launching(script, &note, &step);
        let _ = ui::splash::show(&mut fb, &mut text, &theme, &step_said, false);
    });

    let mut app = app::App::new(record, theme, text);
    app.set_seen(seen);
    said.drawn = Some(app.drawn());
    said.state(&applog::stamp_now(), applog::Mode::Opened);
    app.run(&mut fb, &mut input)
}
