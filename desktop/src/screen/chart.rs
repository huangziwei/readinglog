//! `chart`: the charts drawn off `Stats` series as [`Plot`]s: [`Look`] holds every colour,
//! `charts::level` gives a day's step, and `book_graphs::cut_to` cuts the columns a book's two
//! bands stand on.

use std::ops::RangeInclusive;

use gpui::FontWeight;

use readinglog_native::date;
use readinglog_native::lang::Strings;
use readinglog_native::settings::WeekStart;
use readinglog_native::stats::{Fold, Stats};
use readinglog_native::ui::{charts, chrome};
use readinglog_native::view::{alltime, book_graphs};

use super::look::Look;
use super::plot::{Anchor, Plot, char_wide, wide};
use super::style::{BOLD, SEMIBOLD, c, ca};
use super::{Act, Route};

const NORMAL: FontWeight = FontWeight::NORMAL;

/// `GAP`: the air between two days of a strip.
pub const GAP: f32 = 3.0;

/// `MONTHS`: the height a strip's months take over its days.
pub const MONTHS: f32 = 18.0;

/// `ROWS`: the width the names of a strip's rows take beside it.
pub const ROWS: f32 = 30.0;

/// `Weeks`: whole years end to end, a week to a column, `week` deciding the first row: the column
/// of each day, how wide one column is, and the columns in view.
#[derive(Clone, Copy)]
pub struct Weeks {
    pub first: i64,
    pub last: i64,
    pub week: WeekStart,
    /// `origin`: the day the first column's first row stands for.
    pub origin: i64,
    pub columns: i64,
    /// `view`: how many columns are in view, as many as the last year takes.
    pub view: i64,
    /// `from`: the column the view opens at, cut by its left edge where `from` is no whole number.
    pub from: f32,
    pub pitch: f32,
}

impl Weeks {
    /// `of`: every day of `years`, the last of them filling `width`, in view from the first column.
    pub fn of(years: RangeInclusive<i64>, week: WeekStart, width: f32) -> Self {
        let new_year = |year: i64| date::days_from_civil(year, 1, 1);
        let opens = |day: i64| day - week.column_of(date::weekday(day)) as i64;
        let (first, last) = (new_year(*years.start()), new_year(years.end() + 1) - 1);
        let origin = opens(first);
        let view = (last - opens(new_year(*years.end()))) / 7 + 1;
        Self {
            first,
            last,
            week,
            origin,
            columns: (last - origin) / 7 + 1,
            view,
            from: 0.0,
            pitch: width / view as f32,
        }
    }

    /// `opening`: where the view opens: `today` in its last column, or the first column where the
    /// strip holds too few before it.
    pub fn opening(&self, today: i64) -> f32 {
        (self.column(today) + 1 - self.view).clamp(0, self.columns - self.view) as f32
    }

    /// `most`: the furthest column the view opens at, the strip's last column its last.
    pub fn most(&self) -> f32 {
        (self.columns - self.view) as f32
    }

    /// `at`: the strip in view from the column `from`, held inside it.
    pub fn at(self, from: f32) -> Self {
        Self {
            from: from.clamp(0.0, self.most()),
            ..self
        }
    }

    pub fn column(&self, day: i64) -> i64 {
        (day - self.origin) / 7
    }

    /// `x`: the left edge of the column of `day`, off the view's.
    pub fn x(&self, day: i64) -> f32 {
        (self.column(day) as f32 - self.from) * self.pitch
    }

    /// `width`: the view's.
    pub fn width(&self) -> f32 {
        self.view as f32 * self.pitch
    }

    /// `height`: a strip's, its months over its seven rows.
    pub fn height(&self) -> f32 {
        MONTHS + 7.0 * self.pitch
    }

    /// `days`: the days whose columns are in view, a column cut by an edge among them.
    pub fn days(&self) -> RangeInclusive<i64> {
        let opens = self.origin + 7 * self.from.floor() as i64;
        let closes = self.origin + 7 * (self.from + self.view as f32).ceil() as i64 - 1;
        self.first.max(opens)..=self.last.min(closes)
    }

    /// `shows`: whether the middle of the column of `day` is in view.
    pub fn shows(&self, day: i64) -> bool {
        let middle = self.x(day) + self.pitch / 2.0;
        (0.0..=self.width()).contains(&middle)
    }
}

/// `rows`: the names of the first, third and fifth rows of a [`strip`], standing at its left.
pub fn rows(weeks: &Weeks, s: &Strings, look: &Look, tag: &str) -> Plot {
    let cell = weeks.pitch - GAP;
    let mut plot = Plot::new(ROWS, weeks.height(), tag);
    for row in [0usize, 2, 4] {
        plot.text(
            ROWS - 6.0,
            MONTHS + row as f32 * weeks.pitch + cell / 2.0 + 3.5,
            10.0,
            Anchor::End,
            c(look.faint),
            NORMAL,
            s.weekdays_short[weeks.week.day_in(row)],
        );
    }
    plot
}

/// `strip`: the days of `weeks` in view, each in its step against the busiest of `weeks` and opening
/// `day_link`, an outline before the record opened and after `today`; over them the months, each
/// opening `month_link`, one with no room in view for its whole name unnamed.
#[allow(clippy::too_many_arguments)]
pub fn strip(
    stats: &Stats,
    weeks: &Weeks,
    s: &Strings,
    look: &Look,
    today: i64,
    day_link: &dyn Fn(i64) -> Route,
    month_link: &dyn Fn(i64) -> Route,
    tag: &str,
) -> Plot {
    let cell = weeks.pitch - GAP;
    let days = weeks.days();
    let opened = stats.opened(today);
    let peak = stats
        .busiest_day(weeks.first..=weeks.last)
        .map_or(0, |(_, secs)| secs);
    let mut plot = Plot::new(weeks.width(), weeks.height(), tag);
    let (year, month, _) = date::civil_from_days(*days.start());
    let mut first = date::days_from_civil(year, month, 1);
    // `free`: where the name before has ended, the air after it counted in.
    let mut free = 0.0;
    while first <= *days.end() {
        let name = s.months_short[(date::civil_from_days(first).1 - 1) as usize];
        let next = date::shift_months(first, 1);
        let run = wide(name, 11.0) + GAP;
        // `at`: over the month's first column, held inside the view.
        let at = weeks.x(first).min(weeks.width() - run).max(free);
        if at + run <= weeks.x(next).min(weeks.width()) {
            plot.link(Some(Act::Go(month_link(first))));
            plot.text(at, 11.0, 11.0, Anchor::Start, c(look.soft), NORMAL, name);
            free = at + run;
        }
        first = next;
    }
    plot.link(None);
    for day in days {
        let x = weeks.x(day);
        let y = MONTHS + weeks.week.column_of(date::weekday(day)) as f32 * weeks.pitch;
        let secs = stats.day_seconds(day);
        if day < opened || (day > today && secs == 0) {
            plot.framed(
                x + 0.5,
                y + 0.5,
                cell - 1.0,
                cell - 1.0,
                None,
                c(look.rule),
                1.0,
                2.5,
            );
            continue;
        }
        let fill = c(look.level(charts::level(secs, peak)));
        let tip = match secs {
            0 => date::long_day(day, s),
            _ => format!("{} · {}", date::long_day(day, s), date::duration(secs, s)),
        };
        // `secs` 0 takes no link.
        plot.link((secs > 0).then(|| Act::Go(day_link(day))));
        match day == today {
            true => plot.framed(x, y, cell, cell, Some(fill), c(look.ink), 1.5, 2.5),
            false => plot.rect(x, y, cell, cell, fill, 2.5),
        }
        .tip(tip);
        plot.link(None);
    }
    plot
}

/// `ROW_H`: the widest a bar draws, the Kindle's `Theme::row_h` at the window's 14 px body.
const ROW_H: f32 = 38.0;

/// `FIGURE_PX`: the size a bar's figure and a cut's run are set at.
const FIGURE_PX: f32 = 11.0;

/// `FIGURE_FLOOR`: the least a figure shrinks to before [`thinned`] states fewer.
const FIGURE_FLOOR: f32 = 8.0;

/// `LINE`: how far one line of figures stands under the line over it.
const LINE: f32 = 14.0;

/// `INSET`: the air a figure keeps inside its bar's head, and twice what it keeps over one.
const INSET: f32 = 5.0;

/// `AXIS_PX`: the size an axis names its columns at.
const AXIS_PX: f32 = 10.0;

/// `cell_gap`: the air between two cells of a row `count` columns across.
fn cell_gap(count: usize) -> f32 {
    match count > 16 {
        true => 2.0,
        false => 6.0,
    }
}

/// `Row`: a row of columns as `charts::columns` lays one out: each cell's left edge and width, the
/// air between two, the cuts with the run each states, and the `width` every figure and name stays
/// inside.
struct Row<'a> {
    cells: &'a [(f32, f32)],
    gap: f32,
    breaks: &'a [usize],
    said: &'a [String],
    width: f32,
}

impl Row<'_> {
    fn holds(&self, at: usize) -> bool {
        self.breaks.contains(&at)
    }

    /// `figure`: the length of the run break `at` stands for, where it states one.
    fn figure(&self, at: usize) -> Option<&String> {
        let nth = self.breaks.iter().position(|b| *b == at)?;
        self.said.get(nth).filter(|said| !said.is_empty())
    }

    /// `ordinary`: the width of a cell standing for no break, the width a bar and a figure are cut
    /// to.
    fn ordinary(&self) -> f32 {
        (0..self.cells.len())
            .find(|at| !self.holds(*at))
            .map_or(1.0, |at| self.cells[at].1)
    }

    /// `bar`: how wide a bar stands: three quarters of its cell, never wider than a row.
    fn bar(&self) -> f32 {
        (self.ordinary() * 0.75).clamp(1.0, ROW_H)
    }

    /// `opens`: where the bar of column `at` opens, centred in its cell.
    fn opens(&self, at: usize) -> f32 {
        let (x, w) = self.cells[at];
        x + (w - self.bar()) / 2.0
    }

    /// `flanks`: the columns a break falls between, in the order they are named.
    fn flanks(&self) -> Vec<usize> {
        let last = self.cells.len().saturating_sub(1);
        let mut out = Vec::new();
        for at in self.breaks {
            out.extend(at.checked_sub(1));
            out.extend((*at < last).then_some(at + 1));
        }
        out.retain(|at| !self.holds(*at));
        out
    }
}

/// `Figures`: what each bar states, line by line, whether each stands inside its own bar's head,
/// the one size every figure is set at, and the air the band's head keeps over the tallest bars.
struct Figures {
    said: Vec<Vec<String>>,
    inside: Vec<bool>,
    px: f32,
    head: f32,
}

/// `holds`: whether a bar `h` tall holds `lines` lines with [`INSET`] round them.
fn holds(h: f32, lines: usize) -> bool {
    lines > 0 && h >= LINE * lines as f32 + INSET * 2.0
}

/// `clears`: whether `air` over a bar's head holds `lines` lines standing there.
fn clears(air: f32, lines: usize) -> bool {
    lines > 0 && air >= LINE * lines as f32 + INSET / 2.0
}

/// `heights`: how tall each of `values` stands in a plot `plot` high, `max` at the top.
fn heights(values: &[i64], max: i64, plot: f32) -> Vec<f32> {
    values
        .iter()
        .map(|value| plot * *value as f32 / max as f32)
        .collect()
}

/// `head_of`: the air the head of a band keeps for `rows` standing over its tallest bars.
fn head_of(rows: &[Vec<String>]) -> f32 {
    LINE * rows.iter().map(Vec::len).max().unwrap_or(0) as f32 + INSET / 2.0
}

/// `settle`: where a band `h` tall sets `rows`, as `charts::settle` does: inside each bar tall
/// enough and over the rest, at the one size all fit their [`rooms`] at; else as [`over`] sets
/// them.
fn settle(row: &Row, values: &[i64], max: i64, h: f32, rows: &[Vec<String>]) -> Figures {
    let (said, inside): (Vec<Vec<String>>, Vec<bool>) = values
        .iter()
        .zip(rows)
        .map(|(value, said)| {
            let tall = h * *value as f32 / max as f32;
            match holds(tall, said.len()) {
                true => (said.clone(), true),
                // `clears` answers for the air over the bar; with neither,
                // `said` joins onto one line.
                false => match clears(h - tall, said.len()) {
                    true => (said.clone(), false),
                    false => {
                        let one = match said.is_empty() {
                            true => Vec::new(),
                            false => vec![said.concat()],
                        };
                        let inside = holds(tall, one.len());
                        (one, inside)
                    }
                },
            }
        })
        .unzip();
    let room = rooms(row, &said, &inside, &heights(values, max, h));
    let (px, fits) = sized(&said, &|at| room[at]);
    if fits {
        return Figures {
            said,
            inside,
            px,
            head: 0.0,
        };
    }
    over(row, &heights(values, max, h - head_of(rows)), h, rows)
}

/// `over`: where a band `h` tall sets `rows` over bars `tall` high, its head keeping [`head_of`]
/// for them: every figure over its bar at the one size all fit their [`rooms`] at; else
/// [`thinned`].
fn over(row: &Row, tall: &[f32], h: f32, rows: &[Vec<String>]) -> Figures {
    let none = vec![false; tall.len()];
    let room = rooms(row, rows, &none, tall);
    let (px, fits) = sized(rows, &|at| room[at]);
    if fits {
        return Figures {
            said: rows.to_vec(),
            inside: none,
            px,
            head: head_of(rows),
        };
    }
    thinned(row, tall, h, rows).unwrap_or(Figures {
        said: vec![Vec::new(); tall.len()],
        inside: none,
        px,
        head: 0.0,
    })
}

/// `thinned`: the figures `charts::spread` spreads evenly over bars `tall` high, both ends always:
/// `stating` steps down until what is stated fits the room the skipped cells leave and clears its
/// own bar.
fn thinned(row: &Row, tall: &[f32], h: f32, rows: &[Vec<String>]) -> Option<Figures> {
    let bars = tall.len();
    if bars < 2 {
        return None;
    }
    let head = head_of(rows);
    for stating in (2..bars).rev() {
        let marks = charts::spread(bars, stating);
        let said: Vec<Vec<String>> = rows
            .iter()
            .enumerate()
            .map(|(at, lines)| match marks.contains(&at) {
                true => lines.clone(),
                false => Vec::new(),
            })
            .collect();
        // `even` spans the cells from one stated figure to the closest next.
        let step = marks
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .min()
            .unwrap_or(1);
        if step < 2 {
            continue;
        }
        let even = row.ordinary() * step as f32 - row.gap;
        let room = |at: usize| clear_of_bars(row, tall, at).map_or(even, |clear| even.min(clear));
        let (px, fits) = sized(&said, &room);
        let stands =
            (0..bars).all(|at| said[at].is_empty() || clears(h - tall[at], said[at].len()));
        if fits && stands {
            return Some(Figures {
                said,
                inside: vec![false; bars],
                px,
                head,
            });
        }
    }
    None
}

/// `rooms`: the width each figure of `said` has: its bar's own where `inside`, a cut's column for
/// its run, else the cells to the nearest figure either side, short of any bar at `heights`
/// standing taller than its foot.
fn rooms(row: &Row, said: &[Vec<String>], inside: &[bool], heights: &[f32]) -> Vec<f32> {
    let stated: Vec<usize> = (0..said.len()).filter(|at| !said[*at].is_empty()).collect();
    said.iter()
        .enumerate()
        .map(|(at, lines)| {
            if lines.is_empty() {
                return row.ordinary();
            }
            if row.holds(at) {
                return row.cells[at].1 - row.gap;
            }
            if inside[at] {
                return row.bar() - INSET / 2.0;
            }
            let before = stated.iter().rev().find(|o| **o < at).map(|o| at - o);
            let after = stated.iter().find(|o| **o > at).map(|o| o - at);
            let near = before.into_iter().chain(after).min().unwrap_or(said.len());
            let room = row.ordinary() * near as f32 - row.gap;
            clear_of_bars(row, heights, at).map_or(room, |clear| room.min(clear))
        })
        .collect()
}

/// `clear_of_bars`: the widest figure bar `at` carries over its head clear of every bar at
/// `heights` taller than the figure's foot, centred as [`bars`] centres it; `None` where no bar
/// beside it stands that tall.
fn clear_of_bars(row: &Row, heights: &[f32], at: usize) -> Option<f32> {
    let foot = heights[at] + INSET / 2.0;
    let left = (0..at).rev().find(|j| heights[*j] > foot);
    let right = (at + 1..heights.len()).find(|j| heights[*j] > foot);
    if left.is_none() && right.is_none() {
        return None;
    }
    let lo = left.map_or(0.0, |j| row.opens(j) + row.bar() + row.gap);
    let hi = right.map_or(row.width, |j| row.opens(j) - row.gap);
    let (x, w) = row.cells[at];
    let centre = x + w / 2.0;
    let (west, east) = (centre - lo, hi - centre);
    // `widest` spans `lo` to `hi` where the row's open side is the nearer.
    let widest = match (left, right) {
        (None, _) if west < east => hi - lo,
        (_, None) if east < west => hi - lo,
        _ => 2.0 * west.min(east),
    };
    Some(widest.max(0.0))
}

/// `sized`: the size `said` is set at, `chrome::shrink_to_fit` taking it from [`FIGURE_PX`] to no
/// less than [`FIGURE_FLOOR`], and whether every line lands inside the `room` its own bar has at
/// that size.
fn sized(said: &[Vec<String>], room: &dyn Fn(usize) -> f32) -> (f32, bool) {
    let (lines, at): (Vec<&str>, Vec<usize>) = said
        .iter()
        .enumerate()
        .flat_map(|(bar, lines)| lines.iter().map(move |line| (line.as_str(), bar)))
        .unzip();
    let px = chrome::shrink_to_fit(
        FIGURE_PX,
        FIGURE_FLOOR,
        &lines,
        &|nth| room(at[nth]) as i32,
        |px, line| wide(line, px).ceil() as i32,
    );
    let fits = lines
        .iter()
        .zip(&at)
        .all(|(line, bar)| wide(line, px) <= room(*bar));
    (px, fits)
}

/// `on`: the ink a figure inside a bar of `fill` reads in: `look.card`, or `look.ink` where that
/// stands further off `fill`.
fn on(fill: [u8; 3], look: &Look) -> [u8; 3] {
    let luma = |rgb: [u8; 3]| {
        let [r, g, b] = rgb.map(|c| {
            let c = c as f32 / 255.0;
            match c <= 0.04045 {
                true => c / 12.92,
                false => ((c + 0.055) / 1.055).powf(2.4),
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let apart = |a: f32, b: f32| (a.max(b) + 0.05) / (a.min(b) + 0.05);
    let bar = luma(fill);
    match apart(luma(look.card), bar) >= apart(luma(look.ink), bar) {
        true => look.card,
        false => look.ink,
    }
}

/// `clear_in`: where a box `w` wide opens inside the cell at `x`, `cell` wide, clear by `air` of
/// every box in `taken` between `top` and `bottom`: centred where that is clear, else flush with
/// either edge, else nowhere.
fn clear_in(
    (x, cell): (f32, f32),
    w: f32,
    (top, bottom): (f32, f32),
    air: f32,
    taken: &[[f32; 4]],
) -> Option<f32> {
    if w > cell {
        return None;
    }
    let clear = |at: f32| {
        taken.iter().all(|[tx, ty, tw, th]| {
            at + w + air <= *tx
                || tx + tw + air <= at
                || bottom + air <= *ty
                || ty + th + air <= top
        })
    };
    [x + (cell - w) / 2.0, x, x + cell - w]
        .into_iter()
        .find(|at| clear(*at))
}

/// `bars`: `values` as `charts::columns` draws them: bars [`Row::bar`] wide on the foot of a band
/// `top` down and `h` tall, in `fill` with `tip` on hover, each figure of `rows` where [`settle`]
/// sets it, and each cut's run over its mark.
#[allow(clippy::too_many_arguments)]
fn bars(
    plot: &mut Plot,
    row: &Row,
    values: &[i64],
    rows: &[Vec<String>],
    top: f32,
    h: f32,
    fill: &dyn Fn(usize) -> [u8; 3],
    tip: &dyn Fn(usize) -> String,
    look: &Look,
) {
    let max = values.iter().copied().max().unwrap_or(1).max(1);
    // `row.figure` puts each cut's run among the figures `settle` spaces.
    let rows: Vec<Vec<String>> = rows
        .iter()
        .enumerate()
        .map(|(at, lines)| match row.figure(at) {
            Some(said) => vec![said.clone()],
            None => lines.clone(),
        })
        .collect();
    let set = settle(row, values, max, h, &rows);
    let (foot, band, bar) = (top + h, h - set.head, row.bar());
    let (line, cap) = (set.px * LINE / FIGURE_PX, set.px * 0.72);
    let mut taken: Vec<[f32; 4]> = Vec::new();
    for (at, value) in values.iter().enumerate() {
        if row.holds(at) || *value <= 0 {
            continue;
        }
        let tall = band * *value as f32 / max as f32;
        let (x, y) = (row.opens(at), foot - tall);
        let colour = fill(at);
        plot.rect(x, y, bar, tall, c(colour), 0.0).tip(tip(at));
        let said = &set.said[at];
        if said.is_empty() {
            continue;
        }
        let first = match set.inside[at] {
            true => y + INSET + cap,
            false => y - INSET / 2.0 - line * (said.len() as f32 - 1.0),
        };
        let ink = match set.inside[at] {
            true => on(colour, look),
            false => look.ink,
        };
        let w = said.iter().map(|l| wide(l, set.px)).fold(0.0, f32::max);
        let centre = (x + bar / 2.0).clamp(w / 2.0, (row.width - w / 2.0).max(w / 2.0));
        for (nth, text) in said.iter().enumerate() {
            plot.text(
                centre,
                first + line * nth as f32,
                set.px,
                Anchor::Middle,
                c(ink),
                NORMAL,
                text.clone(),
            )
            .silent();
        }
        taken.push([
            centre - w / 2.0,
            first - cap,
            w,
            cap + line * (said.len() as f32 - 1.0),
        ]);
    }
    for at in row.breaks {
        let Some(said) = row.figure(*at) else {
            continue;
        };
        let baseline = foot - LINE / 2.0 - INSET / 2.0;
        let (w, cap) = (wide(said, FIGURE_PX), FIGURE_PX * 0.72);
        let spot = (baseline - cap, baseline);
        let Some(x) = clear_in(row.cells[*at], w, spot, INSET / 2.0, &taken) else {
            continue;
        };
        plot.text(
            x + w / 2.0,
            baseline,
            FIGURE_PX,
            Anchor::Middle,
            c(look.soft),
            NORMAL,
            said.clone(),
        );
    }
}

/// `names`: the axis at baseline `y` named as `charts::named` names it: from the right, one column
/// in `every` and the last, each [`INSET`] clear of the next; a cut unnamed, the columns either
/// side of it named first.
fn names(
    plot: &mut Plot,
    row: &Row,
    every: usize,
    name: &dyn Fn(usize) -> String,
    y: f32,
    look: &Look,
) {
    let Some(last) = row.cells.len().checked_sub(1) else {
        return;
    };
    let (left, right) = (row.cells[0].0, row.cells[last].0 + row.cells[last].1);
    let fouls = |x: f32, w: f32, held: &[(f32, f32)]| {
        held.iter()
            .any(|(hx, hw)| x < hx + hw + INSET && *hx < x + w + INSET)
    };
    let mut held: Vec<(f32, f32)> = row.breaks.iter().map(|at| row.cells[*at]).collect();
    let mut flanking: Vec<(usize, f32, f32, String)> = Vec::new();
    for at in row.flanks() {
        let said = name(at);
        let w = wide(&said, AXIS_PX);
        // `room` stops a name wider than its own cell at the mark's own column.
        let mut room = (left, right);
        for cut in row.breaks {
            let (x, cell) = row.cells[*cut];
            if cut.checked_sub(1) == Some(at) {
                room.1 = room.1.min(x - INSET);
            }
            if cut + 1 == at {
                room.0 = room.0.max(x + cell + INSET);
            }
        }
        let (x, cell) = row.cells[at];
        let x = (x + (cell - w) / 2.0).clamp(room.0, (room.1 - w).max(room.0));
        let x = x.clamp(left, (right - w).max(left));
        if fouls(x, w, &held) {
            continue;
        }
        held.push((x, w));
        flanking.push((at, x, w, said));
    }
    let mut marks: Vec<usize> = (0..=last).step_by(every.max(1)).collect();
    if marks.last() != Some(&last) {
        marks.push(last);
    }
    let mut named: Vec<(f32, f32, String)> = Vec::new();
    let mut reach = f32::MAX;
    for at in marks.into_iter().rev() {
        if row.holds(at) || flanking.iter().any(|(flank, ..)| *flank == at) {
            continue;
        }
        let said = name(at);
        let w = wide(&said, AXIS_PX);
        let (x, cell) = row.cells[at];
        let x = (x + (cell - w) / 2.0).clamp(left, (right - w).max(left));
        if fouls(x, w, &held)
            || named.last().is_some_and(|(_, _, last)| *last == said)
            || x + w + INSET > reach
        {
            continue;
        }
        reach = x;
        named.push((x, w, said));
    }
    let flanked = flanking.into_iter().map(|(_, x, w, said)| (x, w, said));
    for (x, w, said) in named.into_iter().chain(flanked) {
        plot.text(
            x + w / 2.0,
            y,
            AXIS_PX,
            Anchor::Middle,
            c(look.faint),
            NORMAL,
            said,
        );
    }
}

/// `fold`: `fold` drawn as [`columns`]: each bar states its time as `alltime::duration_rows` sets
/// it, and the busiest stands in the mark.
pub fn fold(
    fold: &Fold,
    axis: &[String],
    every: usize,
    s: &Strings,
    look: &Look,
    width: f32,
    tag: &str,
) -> Plot {
    columns(
        &fold.values,
        axis,
        every,
        fold.busiest,
        &|secs| alltime::duration_rows(secs, s),
        &|at| format!("{} · {}", axis[at], date::duration(fold.values[at], s)),
        &|_| None,
        look,
        width,
        120.0,
        tag,
    )
}

/// `stated`: what a fold's heading states beside its name, as the Kindle's `alltime::band` heads
/// one: `each`, then `s.most` and the fullest bucket of `axis`, where one is.
pub fn stated(fold: &Fold, axis: &[String], each: String, s: &Strings) -> String {
    match fold.busiest {
        Some(at) => format!("{each} · {} {}", s.most, axis[at]),
        None => each,
    }
}

/// `FOOT`: the height of the strip under a row of columns that [`names`] sets their names in.
const FOOT: f32 = 18.0;

/// `SEAM`: the air between two parts of a column [`stacked`] stacks.
const SEAM: f32 = 2.0;

/// `columns`: `values` as [`bars`] `width` wide and `plot` tall, `busiest` in the mark, each
/// stating `figure` and `tip` on hover, over [`names`] for every `every`th of `axis`; a cell `link`
/// answers for opens it, `tip` over the whole cell.
#[allow(clippy::too_many_arguments)]
pub fn columns(
    values: &[i64],
    axis: &[String],
    every: usize,
    busiest: Option<usize>,
    figure: &dyn Fn(i64) -> Vec<String>,
    tip: &dyn Fn(usize) -> String,
    link: &dyn Fn(usize) -> Option<Route>,
    look: &Look,
    width: f32,
    plot: f32,
    tag: &str,
) -> Plot {
    let gap = cell_gap(values.len());
    let cells = even_cells(values.len(), gap, width);
    let row = Row {
        cells: &cells,
        gap,
        breaks: &[],
        said: &[],
        width,
    };
    let rows: Vec<Vec<String>> = values.iter().map(|value| figure(*value)).collect();
    let mut out = Plot::new(width, plot + FOOT, tag);
    bars(
        &mut out,
        &row,
        values,
        &rows,
        0.0,
        plot,
        &|at| match busiest == Some(at) {
            true => look.mark,
            false => look.bar,
        },
        tip,
        look,
    );
    axis_under(&mut out, &row, axis, every, plot, look);
    for (at, (x, cell)) in cells.iter().enumerate() {
        let Some(to) = link(at) else {
            continue;
        };
        out.link(Some(Act::Go(to)));
        out.rect(*x, 0.0, *cell, plot + FOOT, ca(look.card, 0.0), 0.0)
            .tip(tip(at));
        out.link(None);
    }
    out
}

/// `spacing`: how many columns apart [`names`] names `axis` laid across `width`, the widest name
/// [`INSET`] clear of the next: each column where it fits its own.
pub fn spacing(axis: &[String], width: f32) -> usize {
    let gap = cell_gap(axis.len());
    let cell = even_cells(axis.len(), gap, width)
        .first()
        .map_or(width, |(_, cell)| *cell);
    let widest = axis
        .iter()
        .map(|name| wide(name, AXIS_PX))
        .fold(0.0, f32::max);
    ((widest + INSET) / (cell + gap)) as usize + 1
}

/// `stacked`: `parts` in a row laid out as [`columns`] lays one, a column of `axis` each, its parts
/// stacked from the foot [`SEAM`] apart in `fill` with `tip` on hover, its whole stating `figure`
/// over its head as [`over`] sets it, and [`names`] for every [`spacing`]th.
#[allow(clippy::too_many_arguments)]
pub fn stacked(
    parts: &[Vec<i64>],
    axis: &[String],
    fill: &dyn Fn(usize) -> [u8; 3],
    tip: &dyn Fn(usize, usize) -> String,
    figure: &dyn Fn(i64) -> Vec<String>,
    look: &Look,
    width: f32,
    plot: f32,
    tag: &str,
) -> Plot {
    let gap = cell_gap(parts.len());
    let cells = even_cells(parts.len(), gap, width);
    let row = Row {
        cells: &cells,
        gap,
        breaks: &[],
        said: &[],
        width,
    };
    let sums: Vec<i64> = parts.iter().map(|column| column.iter().sum()).collect();
    let rows: Vec<Vec<String>> = sums.iter().map(|secs| figure(*secs)).collect();
    let max = sums.iter().copied().max().unwrap_or(1).max(1);
    let seams = |column: &[i64]| {
        let stood = column.iter().filter(|secs| **secs > 0).count();
        SEAM * stood.saturating_sub(1) as f32
    };
    // `scale` keeps the tallest column, seams and all, under the figures' air.
    let most_seams = parts.iter().map(|column| seams(column)).fold(0.0, f32::max);
    let scale = (plot - head_of(&rows) - most_seams).max(0.0) / max as f32;
    let tall: Vec<f32> = parts
        .iter()
        .zip(&sums)
        .map(|(column, sum)| *sum as f32 * scale + seams(column))
        .collect();
    let set = over(&row, &tall, plot, &rows);
    let (bar, line) = (row.bar(), set.px * LINE / FIGURE_PX);
    let mut out = Plot::new(width, plot + FOOT, tag);
    for (at, column) in parts.iter().enumerate() {
        let x = row.opens(at);
        let mut top = plot;
        for (part, secs) in column.iter().enumerate().filter(|(_, secs)| **secs > 0) {
            if top < plot {
                top -= SEAM;
            }
            let h = *secs as f32 * scale;
            top -= h;
            out.rect(x, top, bar, h, c(fill(part)), 0.0)
                .tip(tip(at, part));
        }
        let said = &set.said[at];
        if said.is_empty() {
            continue;
        }
        let first = plot - tall[at] - INSET / 2.0 - line * (said.len() as f32 - 1.0);
        let w = said.iter().map(|l| wide(l, set.px)).fold(0.0, f32::max);
        let centre = (x + bar / 2.0).clamp(w / 2.0, (width - w / 2.0).max(w / 2.0));
        for (nth, text) in said.iter().enumerate() {
            out.text(
                centre,
                first + line * nth as f32,
                set.px,
                Anchor::Middle,
                c(look.ink),
                NORMAL,
                text.clone(),
            )
            .silent();
        }
    }
    axis_under(&mut out, &row, axis, spacing(axis, width), plot, look);
    out
}

/// `axis_under`: the rule under a row of columns a band `plot` tall, and [`names`] for every
/// `every`th of `axis` in the strip under it.
fn axis_under(out: &mut Plot, row: &Row, axis: &[String], every: usize, plot: f32, look: &Look) {
    out.line(0.0, plot + 0.5, row.width, plot + 0.5, c(look.rule));
    names(
        out,
        row,
        every,
        &|at| axis[at].clone(),
        plot + FOOT - 4.0,
        look,
    );
}

/// `count` cells, each as wide as the rest, that fill `width` with `gap`
/// between each two.
fn even_cells(count: usize, gap: f32, width: f32) -> Vec<(f32, f32)> {
    let cell = (width - gap * (count as f32 - 1.0)) / count.max(1) as f32;
    (0..count)
        .map(|at| (at as f32 * (cell + gap), cell))
        .collect()
}

/// `BookStrip`: one reading of a book, `from` to `to`, cut by `book_graphs::cut_to` and laid across
/// `width` as the Kindle's `Strip` lays it: a cut stating its run as wide as
/// `book_graphs::labelled` makes it, every other column one width.
pub struct BookStrip {
    pub from: i64,
    pub to: i64,
    pub values: Vec<i64>,
    pub edges: Vec<i64>,
    pub breaks: Vec<usize>,
    /// `said`: what each break states, empty where `book_graphs::labelled` states nothing.
    pub said: Vec<String>,
    pub grain: book_graphs::Grain,
    pub year: bool,
    pub cells: Vec<(f32, f32)>,
    pub gap: f32,
    pub width: f32,
}

impl BookStrip {
    pub fn of(
        stats: &Stats,
        at: usize,
        (from, to): (i64, i64),
        week: WeekStart,
        s: &Strings,
        width: f32,
    ) -> Self {
        let most = ((width / 4.0) as usize).max(2);
        let (values, edges, breaks, ran, grain) =
            book_graphs::cut_to(&stats.book_days(at), from, to, most, week);
        let count = values.len().max(1);
        let gap = cell_gap(count);
        let room = (width - gap * (count as f32 - 1.0)).max(1.0);
        let said: Vec<String> = ran
            .iter()
            .map(|run| s.days_plain.replace("{d}", &run.to_string()))
            .collect();
        let widths: Vec<i32> = said
            .iter()
            .map(|said| wide(said, FIGURE_PX).ceil() as i32)
            .collect();
        let (stated, share) = book_graphs::labelled(&widths, count, room as i32, INSET as i32);
        let said: Vec<String> = said
            .into_iter()
            .zip(stated)
            .map(|(said, on)| match on {
                true => said,
                false => String::new(),
            })
            .collect();
        // `weight` gives a cut that states its run `share` of an ordinary column.
        let weight = |column: usize| match breaks.iter().position(|b| *b == column) {
            Some(nth) if !said[nth].is_empty() => share,
            _ => 1.0,
        };
        let whole: f32 = (0..count).map(weight).sum();
        let mut cells = Vec::with_capacity(count);
        let mut x = 0.0;
        for column in 0..count {
            let w = room * weight(column) / whole;
            cells.push((x, w));
            x += w + gap;
        }
        Self {
            from,
            to,
            year: date::civil_from_days(from).0 != date::civil_from_days(to).0,
            said,
            values,
            edges,
            breaks,
            grain,
            cells,
            gap,
            width,
        }
    }

    fn name(&self, column: usize, s: &Strings) -> String {
        self.grain.name(self.edges[column], self.year, s)
    }

    fn row(&self) -> Row<'_> {
        Row {
            cells: &self.cells,
            gap: self.gap,
            breaks: &self.breaks,
            said: &self.said,
            width: self.width,
        }
    }

    /// `axis`: the axis at `axis`: two slashes over each cut, and one column in a quarter of them
    /// named by [`names`].
    fn axis(&self, out: &mut Plot, axis: f32, s: &Strings, look: &Look) {
        for column in &self.breaks {
            let (x, w) = self.cells[*column];
            let mid = x + w / 2.0;
            out.rect(x, axis - 2.0, w, 4.0, c(look.card), 0.0);
            out.slashes(mid - 5.0, axis + 4.5, c(look.soft));
        }
        let every = (self.values.len() / 4).max(1);
        names(
            out,
            &self.row(),
            every,
            &|at| self.name(at, s),
            axis + 16.0,
            look,
        );
    }
}

/// `book_days`: the seconds of each column of the reading as the Kindle's Graphs tab draws the
/// days: [`bars`] in the book's `tone` stating their time as `alltime::duration_rows` sets it,
/// over the strip's own axis.
pub fn book_days(strip: &BookStrip, s: &Strings, look: &Look, tone: [u8; 3], tag: &str) -> Plot {
    let (band, foot) = (150.0, 24.0);
    let mut out = Plot::new(strip.width, band + foot, tag);
    let rows: Vec<Vec<String>> = strip
        .values
        .iter()
        .map(|secs| alltime::duration_rows(*secs, s))
        .collect();
    bars(
        &mut out,
        &strip.row(),
        &strip.values,
        &rows,
        0.0,
        band,
        &|_| tone,
        &|at| {
            format!(
                "{} · {}",
                strip.name(at, s),
                date::duration(strip.values[at], s)
            )
        },
        look,
    );
    let base = band + 0.5;
    out.line(0.0, base, strip.width, base, c(look.rule));
    strip.axis(&mut out, base, s, look);
    out
}

/// `book_graphs::placed` on the days' own columns, 0 % at the foot: each
/// stretch a bar, a sitting stating none a mark at its progress, a column's
/// sittings side by side, a tick under each.
pub fn book_sat(
    stats: &Stats,
    at: usize,
    strip: &BookStrip,
    s: &Strings,
    look: &Look,
    tone: [u8; 3],
    tag: &str,
) -> Plot {
    let (top, plot, foot) = (16.0, 140.0, 24.0);
    let height = top + plot + foot;
    let (side, air) = (7.0f32, 3.0f32);
    let y = |share: i64| top + plot - plot * share.clamp(0, 100) as f32 / 100.0;
    let mut out = Plot::new(strip.width, height, tag);
    for share in [0, 25, 50, 75, 100] {
        out.line(
            0.0,
            y(share) + 0.5,
            strip.width,
            y(share) + 0.5,
            c(look.rule),
        );
    }
    // 0, 50 and 100 named at the closing end, over their lines, as `charts::scatter` names them.
    for share in [0, 50, 100] {
        out.text(
            strip.width,
            y(share) - 3.0,
            10.0,
            Anchor::End,
            c(look.faint),
            NORMAL,
            s.percent_plain.replace("{d}", &share.to_string()),
        );
    }
    let placed = book_graphs::placed(stats, at, &strip.edges, strip.from, strip.to);
    let days: Vec<i64> = stats
        .book_progress(at)
        .into_iter()
        .map(|(day, _)| day)
        .filter(|day| (strip.from..=strip.to).contains(day))
        .collect();
    let mut from = 0;
    while from < placed.len() {
        let column = placed[from].column;
        let to = placed[from..]
            .iter()
            .position(|p| p.column != column)
            .map_or(placed.len(), |n| from + n);
        let held = &placed[from..to];
        let (cx, cw) = strip.cells[column];
        let deep = held.len() as f32;
        let (step, broad, left) = match deep > cw {
            true => (0.0, side, cx + (cw - side) / 2.0),
            false => {
                let step = (side + air).min(cw / deep);
                (step, step.min(side).max(1.0), cx + (cw - step * deep) / 2.0)
            }
        };
        for (nth, sitting) in held.iter().enumerate() {
            let x = left + step * nth as f32;
            let day = date::short_day(days.get(from + nth).copied().unwrap_or(strip.to), s);
            out.rect(x, top + plot + air, broad, 1.5, c(tone), 0.0);
            let mark = |out: &mut Plot, share: i64, tip: String| {
                out.rect(x, y(share) - side / 2.0, broad, side, c(tone), 0.0)
                    .tip(tip);
            };
            if sitting.stretches.is_empty() {
                let tip = format!(
                    "{day} · {}",
                    s.percent_plain
                        .replace("{d}", &sitting.progress.to_string())
                );
                mark(&mut out, sitting.progress, tip);
                continue;
            }
            for (opened, closed) in &sitting.stretches {
                let tip = format!("{day} · {opened}% – {closed}%");
                let (a, b) = (y(*opened), y(*closed));
                let (high, tall) = (a.min(b), (a - b).abs());
                match tall < side {
                    true => mark(&mut out, *closed, tip),
                    false => {
                        out.rect(x, high, broad, tall, c(tone), 0.0).tip(tip);
                    }
                }
            }
        }
        from = to;
    }
    strip.axis(&mut out, top + plot + 0.5, s, look);
    out
}

/// `secs` into a day as `HH:MM`.
fn clock(secs: i64) -> String {
    format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

/// `MOMENT`: the width a stretch draws at where its own is less: a line at its moment.
const MOMENT: f32 = 2.0;

/// `hour_x`: where `secs` into a day stands across `width`.
fn hour_x(secs: i64, width: f32) -> f32 {
    width * secs.clamp(0, 86_400) as f32 / 86_400.0
}

/// `timeline`: one day's reading along its twenty-four hours, as `charts::timeline` draws it: a
/// block for each stretch `Stats::day_blocks` holds, [`MOMENT`] at the least, the hours named
/// every six, each block's times its tip.
pub fn timeline(blocks: &[(i64, i64)], look: &Look, width: f32, s: &Strings, tag: &str) -> Plot {
    let (strip, axis) = (34.0, 18.0);
    let mut out = Plot::new(width, strip + axis, tag);
    out.framed(
        0.5,
        0.5,
        width - 1.0,
        strip - 1.0,
        None,
        c(look.rule),
        1.0,
        0.0,
    );
    for hour in (0..=24).step_by(6) {
        let x = hour_x(hour * 3600, width);
        let anchor = match hour {
            0 => Anchor::Start,
            24 => Anchor::End,
            _ => Anchor::Middle,
        };
        out.line(x, 1.0, x, strip - 1.0, c(look.edge));
        out.text(
            x,
            strip + 13.0,
            10.0,
            anchor,
            c(look.faint),
            NORMAL,
            format!("{hour:02}"),
        );
    }
    for (from, to) in blocks {
        let (x0, x1) = (hour_x(*from, width), hour_x(*to, width));
        out.rect(
            x0,
            3.0,
            (x1 - x0).max(MOMENT),
            strip - 6.0,
            c(look.accent),
            0.0,
        )
        .tip(format!(
            "{}–{} · {}",
            clock(*from),
            clock(*to),
            date::duration(to - from, s)
        ));
    }
    out
}

/// `spans`: one book's stretches of a day across the twenty-four hours of [`timeline`],
/// [`MOMENT`] at the least, in the book's `tone`, over a track the width of the day.
pub fn spans(blocks: &[(i64, i64)], look: &Look, tone: [u8; 3], width: f32, tag: &str) -> Plot {
    let mut out = Plot::new(width, 8.0, tag);
    out.rect(0.0, 3.0, width, 2.0, c(look.l0), 0.0);
    for (from, to) in blocks {
        let (x0, x1) = (hour_x(*from, width), hour_x(*to, width));
        out.rect(x0, 0.0, (x1 - x0).max(MOMENT), 8.0, c(tone), 0.0)
            .tip(format!("{}–{}", clock(*from), clock(*to)));
    }
    out
}

/// `week`: the week opening on `first`, as `rhythm::week_columns` draws it: each day's name over a
/// bar against the busiest day, its figure over it and its hours cut into its foot; `link` opens
/// each day with reading.
#[allow(clippy::too_many_arguments)]
pub fn week(
    stats: &Stats,
    first: i64,
    today: i64,
    look: &Look,
    s: &Strings,
    width: f32,
    link: &dyn Fn(i64) -> Route,
    tag: &str,
) -> Plot {
    let (head, plot, gap) = (24.0, 170.0, 10.0);
    let height = head + plot + 4.0;
    let column = (width - gap * 6.0) / 7.0;
    let most = stats
        .busiest_day(first..=first + 6)
        .map_or(0, |(_, secs)| secs)
        .max(1);
    let mut out = Plot::new(width, height, tag);
    for at in 0..7 {
        let day = first + at;
        let x = at as f32 * (column + gap);
        let name = readinglog_native::view::rhythm::day_name(day, s);
        let secs = stats.day_seconds(day);
        // `secs` over 0 sets the day in a link, its whole column stating the day.
        if secs > 0 {
            out.link(Some(Act::Go(link(day))));
            out.rect(x, 0.0, column, height, ca(look.card, 0.0), 0.0)
                .tip(format!(
                    "{} · {}",
                    date::long_day(day, s),
                    date::duration(secs, s)
                ));
        }
        // `past` days hold no data: `name` stands faint over no line.
        let past = day > today;
        out.text(
            x + column / 2.0,
            14.0,
            12.0,
            Anchor::Middle,
            c(if past { look.faint } else { look.ink }),
            if day == today { BOLD } else { NORMAL },
            name,
        );
        let base = head + plot;
        if !past {
            out.line(x, base, x + column, base, c(look.rule));
        }
        if secs > 0 {
            let label_h = 16.0;
            let h = ((plot - label_h) * secs as f32 / most as f32).max(2.0);
            let bw = column * 7.0 / 8.0;
            let (bx, by) = (x + (column - bw) / 2.0, base - h);
            out.rect(bx, by, bw, h, c(look.bar), 0.0);
            // `hours` cut into the bar's foot in `look.card`.
            let hours = stats.hours_over(day..=day);
            let busiest = hours.iter().copied().max().unwrap_or(0).max(1);
            let pad = 3.0;
            let step = ((bw - pad * 2.0) / 24.0).floor().max(1.0);
            let box_w = step * 24.0;
            let box_h = (h / 3.0).min(28.0) - pad;
            let left = bx + (bw - box_w) / 2.0;
            for (hour, at_hour) in hours.iter().enumerate() {
                if *at_hour <= 0 || box_h <= 1.0 {
                    continue;
                }
                let hh = (box_h * *at_hour as f32 / busiest as f32).max(2.0);
                out.rect(
                    left + hour as f32 * step,
                    base - pad - hh,
                    step,
                    hh,
                    c(look.card),
                    0.0,
                );
            }
            out.text(
                x + column / 2.0,
                by - 5.0,
                12.0,
                Anchor::Middle,
                c(look.ink),
                SEMIBOLD,
                date::duration_tight(secs, s),
            );
        }
        out.link(None);
    }
    out
}

/// `LANES`: how many books a day of a month names in lanes, the rest counted in `+n`.
const LANES: usize = 4;

/// `text` as it stands inside `room` at `px`, which [`char_wide`] measures:
/// cut, and closed by `…`, where it runs longer.
fn clip(text: &str, room: f32, px: f32) -> String {
    if wide(text, px) <= room {
        return text.to_string();
    }
    let mut out = String::new();
    let mut taken = char_wide('…', px);
    for c in text.chars() {
        taken += char_wide(c, px);
        if taken > room {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

/// `tone` taken most of the way to white, the ground a lane's title is set on.
fn wash([r, g, b]: [u8; 3]) -> [u8; 3] {
    let lift = |c: u8| (c as f32 + (255.0 - c as f32) * 0.72).round() as u8;
    [lift(r), lift(g), lift(b)]
}

/// `month`: the month opening on `first`, as `rhythm::month_grid` draws it: each cell its date,
/// total and level, its books in lanes off `charts::lanes` and its hours along its foot; `link`
/// opens each day with reading.
#[allow(clippy::too_many_arguments)]
pub fn month(
    stats: &Stats,
    first: i64,
    week: WeekStart,
    today: i64,
    look: &Look,
    s: &Strings,
    tones: &[[u8; 3]],
    width: f32,
    link: &dyn Fn(i64) -> Route,
    tag: &str,
) -> Plot {
    let (year, month, _) = date::civil_from_days(first);
    let last = first + date::days_in_month(year, month) - 1;
    let (head, gap, cell_h) = (22.0, 6.0, 112.0);
    let rows = charts::month_rows(year, month, week) as usize;
    let cell_w = (width - gap * 6.0) / 7.0;
    let height = head + rows as f32 * (cell_h + gap);
    let peak = stats.busiest_day(first..=last).map_or(0, |(_, secs)| secs);
    let tallest = (first..=last)
        .filter_map(|day| stats.hours_over(day..=day).into_iter().max())
        .max()
        .unwrap_or(0)
        .max(1);
    let lead = week.column_of(date::weekday(first)) as i64;
    let mut out = Plot::new(width, height, tag);
    for column in 0..7 {
        out.text(
            column as f32 * (cell_w + gap) + cell_w / 2.0,
            14.0,
            11.0,
            Anchor::Middle,
            c(look.faint),
            NORMAL,
            s.weekdays_short[week.day_in(column)],
        );
    }
    let (lane_top, lane_h) = (30.0, 17.0);
    for row in 0..rows {
        let days: Vec<Option<i64>> = (0..7)
            .map(|column| {
                let day = first + (row * 7 + column) as i64 - lead;
                (first..=last).contains(&day).then_some(day)
            })
            .collect();
        let books: Vec<Vec<usize>> = days
            .iter()
            .map(|day| match day {
                Some(day) => stats
                    .book_totals(*day..=*day)
                    .into_iter()
                    .map(|(b, _)| b)
                    .collect(),
                None => Vec::new(),
            })
            .collect();
        let lanes = charts::lanes(&books, LANES);
        let y = head + row as f32 * (cell_h + gap);
        for (column, day) in days.iter().enumerate() {
            let Some(day) = day else { continue };
            let x = column as f32 * (cell_w + gap);
            let secs = stats.day_seconds(*day);
            // `secs` over 0 sets the cell in a link, a clear cover over it stating the day.
            out.link((secs > 0).then(|| Act::Go(link(*day))));
            let (ring, ringed) = match *day == today {
                true => (look.ink, 1.5),
                false => (look.rule, 1.0),
            };
            out.framed(
                x + 0.5,
                y + 0.5,
                cell_w - 1.0,
                cell_h - 1.0,
                Some(c(look.card)),
                c(ring),
                ringed,
                5.0,
            );
            let level = charts::level(secs, peak);
            if level > 0 {
                out.rect(
                    x + 1.0,
                    y + 1.0,
                    cell_w - 2.0,
                    5.0,
                    c(look.level(level)),
                    2.0,
                );
            }
            let (_, _, dom) = date::civil_from_days(*day);
            out.text(
                x + 7.0,
                y + 21.0,
                12.0,
                Anchor::Start,
                c(look.ink),
                SEMIBOLD,
                dom.to_string(),
            );
            if secs > 0 {
                out.text(
                    x + cell_w - 7.0,
                    y + 21.0,
                    11.0,
                    Anchor::End,
                    c(look.soft),
                    NORMAL,
                    date::duration_tight(secs, s),
                );
                let hours = stats.hours_over(*day..=*day);
                let step = ((cell_w - 14.0) / 24.0).max(1.0);
                let foot = y + cell_h - 6.0;
                for (hour, at) in hours.iter().enumerate() {
                    if *at <= 0 {
                        continue;
                    }
                    let h = (10.0 * *at as f32 / tallest as f32).max(1.5);
                    out.rect(
                        x + 7.0 + hour as f32 * step,
                        foot - h,
                        step,
                        h,
                        c(look.bar),
                        0.0,
                    );
                }
                out.rect(x, y, cell_w, cell_h, ca(look.card, 0.0), 0.0)
                    .tip(format!(
                        "{} · {}",
                        date::long_day(*day, s),
                        date::duration(secs, s)
                    ));
            }
            out.link(None);
        }
        // `lanes` runs reach past their own cell, each bar drawn over the cells.
        for (column, here) in lanes.iter().enumerate() {
            let x = column as f32 * (cell_w + gap) + 6.0;
            for (lane, run) in here.iter().enumerate() {
                let Some(run) = run else { continue };
                if run.start != column {
                    continue;
                }
                let w = cell_w - 12.0 + (cell_w + gap) * (run.span as f32 - 1.0);
                let ly = y + lane_top + lane as f32 * lane_h;
                let book = &stats.books[run.book];
                let named = super::language_of(&book.language, &book.title);
                out.rect(x, ly, w, lane_h - 3.0, c(wash(tones[run.book])), 0.0)
                    .tip(book.title.clone());
                out.text_in(
                    x + 4.0,
                    ly + 10.5,
                    10.5,
                    Anchor::Start,
                    c(look.ink),
                    NORMAL,
                    clip(&book.title, w - 8.0, 10.5),
                    &named,
                )
                .silent();
            }
            let named = here.iter().flatten().count();
            let over = books[column].len().saturating_sub(named);
            if over > 0 {
                let ly = y + lane_top + named.min(LANES - 1) as f32 * lane_h;
                out.text(
                    x + cell_w - 12.0,
                    ly + 10.5 + if named >= LANES { lane_h } else { 0.0 },
                    10.5,
                    Anchor::End,
                    c(look.soft),
                    NORMAL,
                    format!("+{over}"),
                )
                .silent();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use readinglog_native::lang::Lang;
    use readinglog_native::settings::{ColorScheme, SittingFloor, StatsFrom};
    use readinglog_native::ui::paint::Palette;

    use super::*;
    use crate::tests::{record_of, sitting};

    const STARTS: [WeekStart; 2] = [WeekStart::Monday, WeekStart::Sunday];

    fn day(year: i64, month: i64, day: i64) -> i64 {
        date::days_from_civil(year, month, day)
    }

    /// `drawn`: the [`strip`] of `weeks` on `today`, for a record opened in September 2026.
    fn drawn(weeks: &Weeks, today: i64, s: &Strings) -> Plot {
        let record = record_of(Vec::new(), vec![sitting("2026-09-10T09:00:00", 100, 2880)]);
        let stats = Stats::build(&record, today, true, StatsFrom::Kindle, SittingFloor::All);
        let look = Look::light(&Palette::of(ColorScheme::default()));
        let to = |_| Route::Today;
        strip(&stats, weeks, s, &look, today, &to, &to, "en")
    }

    #[test]
    fn a_year_draws_every_one_of_its_days_from_its_first() {
        let boxes = |years, today| {
            let weeks = Weeks::of(years, WeekStart::Sunday, 900.);
            let weeks = weeks.at(weeks.opening(today));
            drawn(&weeks, today, Lang::English.strings()).boxes()
        };
        for (year, days) in [(2026, 365), (2027, 365), (2028, 366)] {
            assert_eq!(boxes(year..=year, day(year, 1, 1)).len(), days, "{year}");
        }
        // `both`: 53 columns, the first opening on 2026-01-01, a Thursday.
        let both = boxes(2026..=2027, day(2027, 1, 1));
        assert_eq!(both.len(), 53 * 7 - 4);
        assert!(both.iter().all(|[x, _, w, _]| *x >= 0. && x + w <= 900.));
    }

    #[test]
    fn a_month_is_named_whole_wherever_the_strip_stands() {
        for lang in Lang::ALL {
            // `502.`: the strip's width in the narrowest window.
            let weeks = Weeks::of(2026..=2028, WeekStart::Sunday, 502.);
            for third in 0..=(weeks.most() * 3.) as i64 {
                let weeks = weeks.at(third as f32 / 3.);
                let names = drawn(&weeks, day(2027, 6, 1), lang.strings()).texts();
                let ends = |[x, _, w, _]: [f32; 4]| x + w;
                assert!(names[0][0] >= 0. && ends(names[names.len() - 1]) <= 502.);
                assert!(names.windows(2).all(|two| ends(two[0]) < two[1][0]));
                // `11`: the months a year of columns holds whole, wherever it opens.
                assert!(names.len() >= 11, "{lang:?} at {}", weeks.from);
            }
        }
    }

    #[test]
    fn a_year_alone_stands_in_view_whole() {
        for (year, week) in (2020..=2060).flat_map(|year| STARTS.map(|week| (year, week))) {
            let weeks = Weeks::of(year..=year, week, 900.);
            assert_eq!(weeks.days(), day(year, 1, 1)..=day(year, 12, 31));
            assert!(weeks.days().all(|day| weeks.shows(day)), "{year} {week:?}");
            assert_eq!((weeks.columns, weeks.most()), (weeks.view, 0.));
            assert_eq!(weeks.at(9.).from, 0., "{year} {week:?}");
        }
    }

    #[test]
    fn each_day_follows_the_one_before_it_across_every_new_year() {
        for week in STARTS {
            let weeks = Weeks::of(2026..=2076, week, 900.);
            let at = |day: i64| (weeks.column(day), week.column_of(date::weekday(day)));
            for day in weeks.first..weeks.last {
                let (column, row) = at(day);
                let next = match row {
                    6 => (column + 1, 0),
                    _ => (column, row + 1),
                };
                assert_eq!(at(day + 1), next, "{week:?}: {}", date::stamp(day, 0));
            }
            assert_eq!(at(weeks.first).0, 0);
            assert_eq!(at(weeks.last).0, weeks.columns - 1);
        }
    }

    #[test]
    fn a_strip_of_fifty_years_stands_no_taller_than_one() {
        let high = |first: i64| Weeks::of(first..=2076, WeekStart::Sunday, 900.).height();
        assert_eq!(high(2026), high(2076));
    }

    #[test]
    fn a_strip_opens_on_today_and_scrolls_to_both_its_ends() {
        let today = day(2076, 7, 15);
        for week in STARTS {
            let weeks = Weeks::of(2026..=2076, week, 900.);
            let opened = weeks.at(weeks.opening(today));
            assert!(opened.shows(today) && !opened.shows(today + 7), "{week:?}");
            let (first, last) = (weeks.at(-40.), weeks.at(weeks.most() + 40.));
            assert!(first.shows(weeks.first) && !first.shows(today));
            assert!(last.shows(weeks.last) && last.shows(today));
            assert_eq!(*first.days().start(), weeks.first);
            assert_eq!(*last.days().end(), weeks.last);
        }
        // `opening`: a strip too short to bring `today` to its last column opens on its first.
        let weeks = Weeks::of(2026..=2027, WeekStart::Sunday, 900.);
        assert_eq!(weeks.opening(day(2026, 3, 1)), 0.);
    }
}
