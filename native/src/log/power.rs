//! The spans `powerd` recorded as `ACTIVE`, and the sleeps between them,
//! in absolute seconds. [`Awake::between`] sums the spans inside an interval,
//! [`Awake::bound`] takes the sleeps off it.

use super::line::{field_text, stamp};
use super::sitting::SITTING_GAP_SECS;

/// The tags on the lines `powerd` writes at a change of state.
/// `ereader_powerd_state_change` transcribes the machine whole;
/// `outOfScreenSaver`/`goingToScreenSaver` bracket `ACTIVE`.
pub const POWER_MARKERS: [&str; 4] = [
    "ereader_powerd_state_change",
    "lipc:evts:name=outOfScreenSaver, origin=com.lab126.powerd",
    "lipc:evts:name=goingToScreenSaver, origin=com.lab126.powerd",
    "lipc:evts:name=suspending, origin=com.lab126.powerd",
];

/// Whether a power change left the Kindle awake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Active,
    Idle,
}

/// Read a line as a change into or out of `ACTIVE`.
/// `ereader_powerd_state_change` states both ends of a move, read on both;
/// `outOfScreenSaver` opens a span, `goingToScreenSaver`/`suspending` close.
fn change(line: &str) -> Option<State> {
    if line.contains(POWER_MARKERS[0]) {
        return match (
            field_text(line, "curr_state").is_some_and(|s| s == "ACTIVE"),
            field_text(line, "prev_state").is_some_and(|s| s == "ACTIVE"),
        ) {
            (true, _) => Some(State::Active),
            (_, true) => Some(State::Idle),
            _ => None,
        };
    }
    if line.contains(POWER_MARKERS[1]) {
        return Some(State::Active);
    }
    if POWER_MARKERS[2..].iter().any(|m| line.contains(m)) {
        return Some(State::Idle);
    }
    None
}

/// Whether a line carries one of [`POWER_MARKERS`].
pub fn is_state_change(line: &str) -> bool {
    POWER_MARKERS.iter().any(|marker| line.contains(marker))
}

/// The end of a span no change closed: the Kindle awake past the last line read.
const OPEN: i64 = i64::MAX;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Awake {
    /// The `ACTIVE` spans, the last ending at [`OPEN`] where no change closed it.
    spans: Vec<(i64, i64)>,
    asleep: Vec<(i64, i64)>,
    /// The instant of the first change where it is a `State::Idle`, awake ahead of it.
    lead: Option<i64>,
}

impl Awake {
    /// `spans` opens at `State::Active` and closes at the next `State::Idle`;
    /// one left open runs on to [`OPEN`]. `asleep` is the same walk from `State::Idle`.
    /// Both families at once, in the order they happened: where both write,
    /// they state the same move within the second, and the first of the two
    /// opens or closes; where one is silent — `fastmetrics` stopped, or not yet
    /// started at a boot — the other states every move alone.
    pub fn from_events<'a>(events: impl IntoIterator<Item = &'a str>) -> Self {
        Self::walk(events, None)
    }

    /// [`Self::from_events`] over a stream the Kindle was awake at the start of, at `at`: a span
    /// opens there and closes at the first `State::Idle`, and no `lead` is read.
    pub fn from_events_awake_at<'a>(at: i64, events: impl IntoIterator<Item = &'a str>) -> Self {
        Self::walk(events, Some(at))
    }

    /// The walk [`Self::from_events`] and [`Self::from_events_awake_at`] share, a span open at
    /// `awake_at` ahead of every change.
    fn walk<'a>(events: impl IntoIterator<Item = &'a str>, awake_at: Option<i64>) -> Self {
        let mut changes: Vec<(i64, State)> = events
            .into_iter()
            .filter_map(|line| Some((stamp(line)?.abs, change(line)?)))
            .collect();
        changes.sort_by_key(|(at, _)| *at);

        let mut spans = Vec::new();
        let mut asleep = Vec::new();
        let mut wake_at: Option<i64> = awake_at;
        let mut slept_at: Option<i64> = None;
        let lead = match awake_at {
            Some(_) => None,
            None => changes
                .first()
                .and_then(|(at, state)| (*state == State::Idle).then_some(*at)),
        };
        for (at, state) in &changes {
            match state {
                State::Active => {
                    if let Some(from) = slept_at.take()
                        && *at > from
                    {
                        asleep.push((from, *at));
                    }
                    wake_at = wake_at.or(Some(*at));
                }
                State::Idle => {
                    if let Some(from) = wake_at.take()
                        && *at > from
                    {
                        spans.push((from, *at));
                    }
                    slept_at = slept_at.or(Some(*at));
                }
            }
        }
        if let Some(from) = wake_at {
            spans.push((from, OPEN));
        }
        spans.sort_unstable();
        asleep.sort_unstable();
        Self {
            spans,
            asleep,
            lead,
        }
    }

    /// Drop the `ACTIVE` spans that no reading line falls in, after opening
    /// one at the first of `read_at` where reading runs on unbroken to `lead`.
    /// `asleep` keeps every span. `read_at` is ascending.
    pub fn witnessed(mut self, read_at: &[i64]) -> Self {
        if let Some(lead) = self.lead {
            let ahead = &read_at[..read_at.partition_point(|at| *at < lead)];
            let unbroken = ahead
                .iter()
                .zip(ahead.iter().skip(1).chain([&lead]))
                .all(|(at, next)| next - at <= SITTING_GAP_SECS);
            if let Some(&first) = ahead.first()
                && unbroken
            {
                self.spans.insert(0, (first, lead));
            }
        }
        self.spans.retain(|(from, to)| {
            let next = read_at.partition_point(|at| at < from);
            read_at.get(next).is_some_and(|at| at <= to)
        });
        self
    }

    /// Seconds between two instants, less the `asleep` spans inside them.
    pub fn bound(&self, from: i64, to: i64) -> i64 {
        let slept: i64 = self
            .asleep
            .iter()
            .map(|(s, e)| (to.min(*e) - from.max(*s)).max(0))
            .sum();
        (to - from - slept).max(0)
    }

    /// Whether an `asleep` span begins after `from` and before `to`.
    pub fn slept_after(&self, from: i64, to: i64) -> bool {
        self.asleep
            .iter()
            .any(|(start, _)| *start > from && *start < to)
    }

    /// Seconds of `ACTIVE` between two instants.
    pub fn between(&self, from: i64, to: i64) -> i64 {
        self.spans_between(from, to)
            .iter()
            .map(|(s, e)| e - s)
            .sum()
    }

    /// The `ACTIVE` spans between two instants, clipped to them.
    pub fn spans_between(&self, from: i64, to: i64) -> Vec<(i64, i64)> {
        self.spans
            .iter()
            .map(|(s, e)| (from.max(*s), to.min(*e)))
            .filter(|(s, e)| e > s)
            .collect()
    }

    /// Whether [`Awake`] holds any span.
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ereader_powerd_state_change` metrics: `ACTIVE` at 11:19:00,
    /// `SCREEN SAVER` at 11:35:00.
    const METRICS: [&str; 2] = [
        "260814:111900.726 fastmetrics[9842]: D fastmetrics:KindleFastMetricsPublisher:[24109.944489]: Emitting a new record. SchemaName[ereader_powerd_state_change], Fields[{ \t\"curr_state\" : \"ACTIVE\", \t\"prev_state\" : \"SCREEN SAVER\" } ]. :",
        "260814:113500.549 fastmetrics[9842]: D fastmetrics:KindleFastMetricsPublisher:[26548.733985]: Emitting a new record. SchemaName[ereader_powerd_state_change], Fields[{ \t\"curr_state\" : \"SCREEN SAVER\", \t\"prev_state\" : \"ACTIVE\" } ]. :",
    ];

    /// The same two transitions as `powerd` LIPC events.
    const EVENTS: [&str; 2] = [
        "260814:111900 powerd[4213]: I lipc:evts:name=outOfScreenSaver, origin=com.lab126.powerd, fparam=2:Event sent",
        "260814:113500 powerd[4213]: I lipc:evts:name=goingToScreenSaver, origin=com.lab126.powerd, fparam=3:Event sent",
    ];

    /// No `outOfScreenSaver` between them.
    const UNATTENDED: [&str; 3] = [
        "260814:112500 powerd[4213]: I lipc:evts:name=wakeupFromSuspend, origin=com.lab126.powerd, fparam=154:Event sent",
        "260814:112500 powerd[4213]: I lipc:evts:name=resuming, origin=com.lab126.powerd:Event sent",
        "260814:112830 powerd[4213]: I lipc:evts:name=suspending, origin=com.lab126.powerd, fparam=mem:Event sent",
    ];

    fn at(clock: &str) -> i64 {
        stamp(&format!("{clock} x")).expect("a stamped line").abs
    }

    /// A `powerd` LIPC event at `clock`.
    fn event(clock: &str, name: &str) -> String {
        format!(
            "{clock} powerd[4213]: I lipc:evts:name={name}, origin=com.lab126.powerd:Event sent"
        )
    }

    fn read(lines: &[String]) -> Awake {
        Awake::from_events(lines.iter().map(String::as_str))
    }

    #[test]
    fn a_batch_opening_mid_active_still_bounds_its_own_window() {
        // One `goingToScreenSaver`, and no `outOfScreenSaver` above it.
        let a = read(&[event("260814:113500", "goingToScreenSaver")]);
        assert!(a.is_empty(), "no whole ACTIVE pair to span");
        assert_eq!(a.between(at("260814:112000"), at("260814:113000")), 0);
        assert_eq!(a.bound(at("260814:112000"), at("260814:113000")), 600);
    }

    #[test]
    fn a_stream_opening_awake_spans_from_its_first_reading_line() {
        let a = read(&[event("260814:113500", "goingToScreenSaver")]);
        let held = a.clone().witnessed(&[at("260814:112000")]);
        assert_eq!(
            held.between(at("260814:110000"), at("260814:114000")),
            15 * 60
        );
        // Neither `late`, past the sleep, nor `broken`, an hour short of it, opens one.
        let late = a.clone().witnessed(&[at("260814:113600")]);
        assert!(late.is_empty());
        let broken = a.witnessed(&[at("260814:101000"), at("260814:113000")]);
        assert!(broken.is_empty());
    }

    #[test]
    fn a_sleep_inside_the_window_comes_off_the_bound() {
        let a = read(&[
            event("260814:112000", "goingToScreenSaver"),
            event("260814:113000", "outOfScreenSaver"),
        ]);
        // 11:10:00 to 11:40:00 over a sleep of 11:20:00 to 11:30:00.
        assert_eq!(a.bound(at("260814:111000"), at("260814:114000")), 20 * 60);
        // 11:22:00 to 11:28:00, inside that sleep.
        assert_eq!(a.bound(at("260814:112200"), at("260814:112800")), 0);
    }

    #[test]
    fn slept_after_an_instant_is_a_sleep_begun_past_it() {
        let a = read(&[
            event("260814:112000", "goingToScreenSaver"),
            event("260814:113000", "outOfScreenSaver"),
        ]);
        assert!(a.slept_after(at("260814:111000"), at("260814:114000")));
        // 11:25:00 stands inside the sleep, begun at 11:20:00.
        assert!(!a.slept_after(at("260814:112500"), at("260814:114000")));
        assert!(!a.slept_after(at("260814:111000"), at("260814:112000")));
    }

    #[test]
    fn the_bound_outlives_the_wakes_witnessed_drops() {
        // `outOfScreenSaver` at 12:00:00, `goingToScreenSaver` two seconds on.
        let a = read(&[
            event("260814:110000", "goingToScreenSaver"),
            event("260814:120000", "outOfScreenSaver"),
            event("260814:120002", "goingToScreenSaver"),
        ])
        .witnessed(&[]);
        assert!(a.is_empty());
        assert_eq!(a.bound(at("260814:110000"), at("260814:120002")), 2);
    }

    #[test]
    fn a_wake_no_reading_line_falls_in_is_dropped() {
        let awake = Awake::from_events(EVENTS);
        assert_eq!(awake.between(at("260814:111900"), at("260814:113500")), 960);
        // One instant, inside the span.
        let held = awake.clone().witnessed(&[at("260814:112000")]);
        assert_eq!(held.between(at("260814:111900"), at("260814:113500")), 960);
        // No instant inside it.
        let dropped = awake.witnessed(&[at("260814:120000")]);
        assert!(dropped.is_empty());
        assert_eq!(Awake::default().witnessed(&[at("260814:112000")]).spans, []);
    }

    #[test]
    fn a_metric_pair_brackets_one_awake_span() {
        let a = Awake::from_events(METRICS);
        assert!(!a.is_empty());
        assert_eq!(a.between(at("260814:000000"), at("260814:235959")), 16 * 60);
    }

    #[test]
    fn a_kindle_writing_only_lipc_events_is_still_bounded() {
        let a = Awake::from_events(EVENTS);
        assert_eq!(a.between(at("260814:000000"), at("260814:235959")), 16 * 60);
    }

    #[test]
    fn a_kindle_writing_both_families_counts_the_span_once() {
        let both: Vec<&str> = METRICS.iter().chain(EVENTS.iter()).copied().collect();
        let a = Awake::from_events(both);
        assert_eq!(a.between(at("260814:000000"), at("260814:235959")), 16 * 60);
    }

    #[test]
    fn a_family_gone_quiet_leaves_the_other_stating_every_move() {
        // `fastmetrics` states the morning's span and then stops; `powerd` goes on through the
        // evening's, 20:00:00 to 20:30:00, and the sleep between.
        let mut lines: Vec<String> = METRICS.iter().map(|m| m.to_string()).collect();
        lines.extend(EVENTS.iter().map(|e| e.to_string()));
        lines.push(event("260814:200000", "outOfScreenSaver"));
        lines.push(event("260814:203000", "goingToScreenSaver"));
        lines.sort();
        let a = read(&lines);
        assert_eq!(
            a.between(at("260814:000000"), at("260814:235959")),
            (16 + 30) * 60
        );
        assert_eq!(a.bound(at("260814:113000"), at("260814:201000")), 15 * 60);
        assert!(a.slept_after(at("260814:113000"), at("260814:201000")));
    }

    #[test]
    fn a_wake_the_reader_had_no_part_in_opens_no_span() {
        let a = Awake::from_events(UNATTENDED);
        assert!(a.is_empty());
    }

    #[test]
    fn a_span_still_open_at_the_end_of_the_batch_runs_on_past_it() {
        // `ACTIVE` at 11:19:00 and nothing after: the Kindle a pass reads on is awake.
        let a = Awake::from_events([METRICS[0]]);
        assert!(!a.is_empty());
        assert_eq!(a.between(at("260814:112000"), at("260814:114000")), 20 * 60);
        assert_eq!(a.between(at("260814:110000"), at("260814:113000")), 11 * 60);
        let read = a.witnessed(&[at("260814:112000")]);
        assert_eq!(read.between(at("260814:112000"), at("260814:112031")), 31);
    }

    #[test]
    fn a_stream_awake_at_its_start_spans_from_there() {
        // A pass reading on from 11:10:00, its sleep at 11:35:00.
        let sleep = [event("260814:113500", "goingToScreenSaver")];
        let a = Awake::from_events_awake_at(at("260814:111000"), sleep.iter().map(String::as_str))
            .witnessed(&[at("260814:112000")]);
        assert_eq!(a.between(at("260814:110000"), at("260814:114000")), 25 * 60);
        // No change at all: awake from 11:10:00 on.
        let still = Awake::from_events_awake_at(
            at("260814:111000"),
            ["260814:112000 cvm[1]: I something else"],
        );
        assert_eq!(
            still.between(at("260814:110000"), at("260814:114000")),
            30 * 60
        );
        assert_eq!(
            still.bound(at("260814:110000"), at("260814:114000")),
            40 * 60
        );
    }

    #[test]
    fn a_stream_with_no_power_line_at_all_is_empty() {
        assert!(Awake::from_events(["260814:111900 cvm[1]: I something else"]).is_empty());
    }
}
