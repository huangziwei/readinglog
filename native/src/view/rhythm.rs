//! [`draw`]: the record at whichever zoom the picker is set to: `alltime` draws a board of
//! figures over the whole log, a week seven columns of hours, a month a grid of weeks naming its
//! books, a year one column a week.

use crate::date;
use crate::font::Script;
use crate::lang::{DateOrder, Strings, named};
use crate::settings::WeekStart;
use crate::stats::Stats;
use crate::ui::paint::{self, INK, LIGHT, PALE, Rect, WHITE, WHITE_RGB};
use crate::ui::text::TextRenderer;
use crate::ui::{charts, chrome, cover, theme::Theme};

use super::{Ctx, Hit, Shelf, Span, State, Window, alltime, daybooks, home};

/// `LANES`: books a day of a month names, the rest counted in `+n`.
const LANES: usize = 4;

/// `bar_height`: the bar the span's name stands in.
fn bar_height(theme: &Theme) -> i32 {
    theme.row_h * 3 / 4
}

/// `bands`: the five bands of the page, top to bottom: the picker, the span's name between its
/// arrows, what the span comes to as figures, the grid, and the books. `grid` is what the span asks
/// for, clamped to what the page holds.
fn bands(area: Rect, theme: &Theme, figures: i32, grid: i32, listed: bool) -> [Rect; 5] {
    let air = theme.gap * 2;
    // `tabs`: the spans are picked off a row of chips, at `chrome::chip_height`.
    let tabs = chrome::chip_height(theme);
    let bar = bar_height(theme);
    let (picker, rest) = area.split_top(tabs + air);
    let (nav, rest) = rest.split_top(bar + air);
    // `stated`: the span's name stands clear of the figures under it: a heading over its body.
    let (stated, rest) = rest.split_top(figures + air * 2);

    let grid = match listed {
        true => grid.clamp(0, rest.h),
        false => rest.h,
    };
    let list = (rest.h - grid - air).max(0) * listed as i32;
    // `under`: a span listing no books takes a band, clamped to the foot of `rest`.
    let under = (rest.y + grid + air).min(rest.bottom());
    [
        Rect::new(picker.x, picker.y, picker.w, tabs),
        Rect::new(nav.x, nav.y, nav.w, bar),
        Rect::new(stated.x, stated.y, stated.w, figures),
        Rect::new(rest.x, rest.y, rest.w, grid),
        Rect::new(rest.x, under, rest.w, list),
    ]
}

/// `lists_books`: whether a span states its books under the grid; a month names them in the cells
/// themselves.
fn lists_books(span: Span) -> bool {
    !matches!(span, Span::Month)
}

/// `grid_height`: the height the grid for one span asks for.
fn grid_height(span: Span, area: Rect, theme: &Theme, day: i64, week: WeekStart) -> i32 {
    match span {
        Span::AllTime | Span::Month => area.h,
        // `Span::Week`: seven columns over a row of covers, a share of the page, at least its own.
        Span::Week => week_height(theme).max(area.h * 2 / 5),
        Span::Year => {
            let (year, _, _) = date::civil_from_days(day);
            let box_ = Rect::new(area.x, area.y, area.w - gutter(theme), area.h);
            year_map(box_, year, theme, week).height
        }
    }
}

/// `YEAR_BLOCKS`: the bands a year's weeks are cut into, stacked down the page.
const YEAR_BLOCKS: i32 = 2;

/// `gutter`: the column the weekday names stand in beside a year.
fn gutter(theme: &Theme) -> i32 {
    theme.small_px as i32 * 3
}

pub fn draw(cx: &mut Ctx, area: Rect, state: &State) {
    let theme: &Theme = cx.theme;
    if !opens_page_whole(state) {
        span_page(cx, area, state);
        return;
    }
    let tabs = chrome::chip_height(theme);
    let bar = Rect::new(area.x, area.y, area.w, tabs);
    let rest = page_box(theme, area);
    picker(cx, bar, state);
    match state.picked {
        true => day_page(cx, rest, state),
        false => alltime::draw(cx, rest, state),
    }
}

/// `page_box`: the box under the picker in `area` that a page opened whole draws into.
pub fn page_box(theme: &Theme, area: Rect) -> Rect {
    area.split_top(chrome::chip_height(theme) + theme.gap * 2).1
}

/// `opens_page_whole`: whether `draw` gives the box under `picker` to one page: `Span::AllTime`, or
/// a day picked off a span whose grid has no room to state it.
fn opens_page_whole(state: &State) -> bool {
    state.span == Span::AllTime || (state.picked && (state.opened_day || !lists_books(state.span)))
}

/// `span_page`: the span holding `state.day`: its name, its grid, its average day, and the books
/// read over it.
fn span_page(cx: &mut Ctx, area: Rect, state: &State) {
    let theme: &Theme = cx.theme;
    let s = cx.s();
    let (span, day) = (state.span, state.day);
    let days = span.days(day, cx.week);

    let listed = lists_books(span);
    let figures = chrome::figure_height_at(cx.text, theme, span_figure_px(theme));
    let want = grid_height(span, area, theme, day, cx.week);
    let [bar, nav, stated, grid, list] = bands(area, theme, figures, want, listed);

    picker(cx, bar, state);
    // `adrift`: the chip stands only where the span showing does not hold today.
    let adrift = !days.contains(&cx.today);
    span_nav(cx, nav, &span.name(day, cx.week, s), adrift);
    span_figures(cx, stated, span, day);

    match span {
        // `alltime::draw` takes the page ahead of `span_page`.
        Span::AllTime => {}
        Span::Week => week_columns(cx, grid, day, state.picked),
        Span::Month => month_grid(cx, grid, day),
        Span::Year => year_heatmap(cx, grid, day, state.picked),
    }
    // `listed`: a year and a week name their books by their covers under the grid; a month
    // names them in its own cells and lists none.
    if listed {
        cover_grid(cx, list, state, days);
    }
}

/// `day_page`: one day in full on `home::bands`: its figures, its timeline under the day it fell
/// on, and the books read on it; a day of more books than the list holds pages them from its
/// heading.
fn day_page(cx: &mut Ctx, area: Rect, state: &State) {
    let theme: &Theme = cx.theme;
    let s = cx.s();
    let day = state.day;
    let figures = chrome::figure_height(cx.text, theme);
    let head = chrome::section_height(cx.text, theme);
    let [top, strip, list] = home::bands(area, theme, figures, head);

    let stated = day_figures(cx.stats, day, s);
    chrome::figures(cx.fb, cx.text, theme, top, &stated);

    let named = date::long_day(day, s).to_uppercase();
    let inner = chrome::section(cx.fb, cx.text, theme, strip, &named);
    let spans = cx.stats.day_blocks(day);
    let now = (day == cx.today).then_some(cx.now);
    charts::timeline(cx.fb, cx.text, theme, inner, &spans, now);

    daybooks::paged(cx, list, day, state.list_from);
}

/// `day_figures`: what one day picked off a span came to, each figure with its name: the reading,
/// the pages turned and the longest sitting.
pub fn day_figures(stats: &Stats, day: i64, s: &Strings) -> [(String, &'static str); 3] {
    [
        (date::duration(stats.day_seconds(day), s), s.total_read),
        (stats.turns_on(day).to_string(), s.pages_turned),
        (date::duration(stats.longest_on(day), s), s.longest_sitting),
    ]
}

/// `picker`: the four spans as a segmented control, each its own hit box; a day open over the
/// calendar lights none of them, and a tap on one closes it.
fn picker(cx: &mut Ctx, area: Rect, state: &State) {
    let theme: &Theme = cx.theme;
    let cells = area.columns(Span::ALL.len() as i32, 0);
    cx.text.set_px(theme.body_px);
    let baseline = area.center_y() + cx.text.cap_height() as i32 / 2;
    let script = cx.ui_script();
    let lit = state.span;
    let dark = state.picked && opens_page_whole(state);
    for (span, cell) in Span::ALL.iter().zip(cells) {
        let on = *span == lit && !dark;
        match on {
            true => paint::fill(cx.fb, cell, INK),
            false => paint::stroke(cx.fb, cell, LIGHT, 1),
        }
        let label = span.label(cx.lang);
        let w = cx.text.measure_width_in(script, label) as i32;
        cx.text.draw_in(
            script,
            cx.fb,
            cell.x + (cell.w - w) / 2,
            baseline,
            label,
            on,
        );
        cx.hit(Hit::Span(*span), cell);
    }
}

/// `span_figure_px`: the largest a span's figures are set, which is under [`Theme::display_px`]:
/// they stand as one band over a grid and a list, not as the head of the page, and the band is
/// sized to what they take.
fn span_figure_px(theme: &Theme) -> f32 {
    theme.head_px
}

/// `tallied`: what `days` came to, each figure with its name: the reading, the days it fell on,
/// what one of those days averaged, and the books read through inside it.
pub fn tallied(
    stats: &Stats,
    days: std::ops::RangeInclusive<i64>,
    s: &Strings,
) -> [(String, &'static str); 4] {
    let tally = stats.tally(days);
    [
        (date::duration_coarse(tally.read, s), s.total_read),
        (
            tally.days_read.to_string(),
            named(tally.days_read, s.day_read, s.days_read),
        ),
        (date::duration(tally.a_day, s), s.a_day),
        (tally.finished.to_string(), s.finished),
    ]
}

/// [`tallied`] over the span holding `day`; the last figure opens the Books list under this same
/// span.
fn span_figures(cx: &mut Ctx, area: Rect, span: Span, day: i64) {
    let days = span.days(day, cx.week);
    let stated = tallied(cx.stats, days.clone(), cx.s());
    let opens = [false, false, false, cx.stats.finished_over(days) > 0];
    let ceiling = span_figure_px(cx.theme);
    let cells = chrome::figures_at(cx.fb, cx.text, cx.theme, area, &stated, ceiling, &opens);
    if let (true, Some(cell)) = (opens[3], cells.get(3)) {
        let window = Window { span, day };
        cx.hit(Hit::Shelved(Shelf::Finished, Some(window)), *cell);
    }
}

/// `arrow_floor`: the least of the row the forward arrow answers to beside a chip.
fn arrow_floor(area: Rect) -> i32 {
    area.w / 12
}

/// `name_set`: the size a span's name is set at on the row `area`, and the columns it takes, a
/// chip `chip` wide after it where one stands: centred at [`Theme::head_px`] wherever both clear
/// the arrows, then short of centre, then smaller.
fn name_set(
    text: &mut TextRenderer,
    theme: &Theme,
    script: Script,
    area: Rect,
    title: &str,
    chip: Option<i32>,
) -> (f32, std::ops::Range<i32>) {
    text.set_px(theme.head_px);
    let arrow = text.measure_width("›") as i32;
    let from = area.x + arrow + theme.gap;
    // `to`: the last column the name may end on.
    let to = match chip {
        Some(chip) => area.right() - arrow_floor(area) - theme.gap - chip - chip_air(theme),
        None => area.right() - arrow - theme.gap,
    };
    let px = fitting_px(text, script, &[title], to - from, theme.head_px);
    text.set_px(px);
    let wide = text.measure_width_in(script, title) as i32;
    let at = (area.x + (area.w - wide) / 2).min(to - wide);
    (px, at..at + wide)
}

/// `chip_air`: what stands between a span's name and the chip after it.
fn chip_air(theme: &Theme) -> i32 {
    theme.gap * 3
}

/// `title` between two arrows, each its own hit box. `back` draws the chip
/// returning to the span that holds today, clear of both arrow boxes.
fn span_nav(cx: &mut Ctx, area: Rect, title: &str, back: bool) {
    let theme: &Theme = cx.theme;
    let script = cx.ui_script();
    let chip = back.then(|| chip_width(cx, cx.s().now));
    let (px, name) = name_set(cx.text, theme, script, area, title, chip);
    cx.text.set_px(px);
    let baseline = area.center_y() + cx.text.cap_height() as i32 / 2;
    cx.text
        .draw_in(script, cx.fb, name.start, baseline, title, false);
    let chip = back.then(|| now_chip(cx, area, name.end + chip_air(theme)));

    cx.text.set_px(theme.head_px);
    let baseline = area.center_y() + cx.text.cap_height() as i32 / 2;
    let next = cx.text.measure_width("›") as i32;
    cx.text.draw(cx.fb, area.x, baseline, "‹", false);
    cx.text
        .draw(cx.fb, area.right() - next, baseline, "›", false);

    // `reach`: the forward arrow takes a sixth of the row, or whatever the chip beside a long name
    // leaves it; the two share no pixel.
    let reach = area.w / 6;
    let opens = chip.map_or(area.right() - reach, |chip| {
        (chip.right() + theme.gap).max(area.right() - reach)
    });
    cx.hit(Hit::Prev, Rect::new(area.x, area.y, reach, area.h));
    cx.hit(
        Hit::Next,
        Rect::new(opens, area.y, area.right() - opens, area.h),
    );
}

/// `now_chip`: the chip returning to the span holding today, opening at `x`. `now_chip` answers the
/// box it took.
fn now_chip(cx: &mut Ctx, area: Rect, x: i32) -> Rect {
    let theme: &Theme = cx.theme;
    let script = cx.ui_script();
    let said = cx.s().now;
    let w = chip_width(cx, said);
    let h = cx.text.line_height() as i32 + theme.gap;
    let chip = Rect::new(x, area.center_y() - h / 2, w, h);
    paint::stroke(cx.fb, chip, LIGHT, 1);
    let tw = cx.text.measure_width_in(script, said) as i32;
    let baseline = chip.center_y() + cx.text.cap_height() as i32 / 2;
    cx.text
        .draw_in(script, cx.fb, chip.x + (w - tw) / 2, baseline, said, false);
    cx.hit(Hit::Now, chip);
    chip
}

/// `WEEK_BARS`: rows of `theme.row_h` a week's bars are never drawn shorter than.
const WEEK_BARS: (i32, i32) = (2, 1);

/// `WEEK_CLOCK`: the share of a bar its own hours are cut into, and that share's ceiling.
const WEEK_CLOCK: (i32, i32) = (1, 3);
const WEEK_CLOCK_CAP: (i32, i32) = (2, 5);

/// `WEEK_BAR_WIDTH`: the share of its column a day's bar is drawn at.
const WEEK_BAR_WIDTH: (i32, i32) = (7, 8);

/// `week_rows`: the two rows a week's grid stacks: the dates, and one bar to a day with that day's
/// own hours in its foot.
fn week_rows(area: Rect, theme: &Theme) -> [Rect; 2] {
    let (head, bars) = area.split_top(theme.small_px as i32 * 2);
    [head, bars]
}

/// `week_height`: the least [`week_rows`] is drawn into, which a taller page passes.
fn week_height(theme: &Theme) -> i32 {
    theme.small_px as i32 * 2 + theme.row_h * WEEK_BARS.0 / WEEK_BARS.1
}

/// `week_columns`: the week holding `day`: its dates, and how long was read on each with the hours
/// that reading fell in drawn inside the bar.
fn week_columns(cx: &mut Ctx, area: Rect, day: i64, picked: bool) {
    let theme: &Theme = cx.theme;
    let [head, bars] = week_rows(area, theme);
    let first = day - cx.week.column_of(date::weekday(day)) as i64;
    let most = peak_of(cx, first..=first + 6);

    let names = charts::week_cells(head, first, theme.gap);
    let plots = charts::week_cells(bars, first, theme.gap);
    for ((at, name), (_, plot)) in names.into_iter().zip(plots) {
        let on = picked && at == day;
        let column = Rect::new(name.x, name.y, name.w, plot.bottom() - name.y);
        if on {
            paint::fill(cx.fb, column, PALE);
        }
        day_head(cx, name, at);
        day_bar(cx, plot, at, most, on);
        cx.hit(Hit::Day(at), column);
    }
}

/// `day_name`: what a week's column calls its day: the weekday and the day of the month, "Mo 3."
/// where `s.dates` runs day first.
pub fn day_name(day: i64, s: &Strings) -> String {
    let (_, _, dom) = date::civil_from_days(day);
    let weekday = s.weekdays_short[date::weekday(day)];
    match s.dates {
        DateOrder::DayMonth => format!("{weekday} {dom}."),
        DateOrder::MonthDay | DateOrder::YearMonthDay => format!("{weekday} {dom}"),
    }
}

/// `day_head`: a day's weekday and date, centred over its column.
fn day_head(cx: &mut Ctx, area: Rect, day: i64) {
    let theme: &Theme = cx.theme;
    let name = day_name(day, cx.s());
    let script = cx.ui_script();
    cx.text.set_px(theme.small_px);
    let w = cx.text.measure_width_in(script, &name) as i32;
    let baseline = area.y + cx.text.line_height() as i32;
    let today = day == cx.today;
    cx.text.draw_in(
        script,
        cx.fb,
        area.x + (area.w - w) / 2,
        baseline,
        &name,
        false,
    );
    if today {
        let rule = theme.rule();
        paint::hline(cx.fb, area.x, area.bottom() - rule, area.w, INK, rule);
    }
}

/// `clock_box`: the box a day's hours are cut into, inside its own bar; a whole number of hours
/// wide, each hour owning its pixels, and held clear of the bar's edges, where a mark opens onto
/// the page and reads as a broken bar.
fn clock_box(theme: &Theme, bar: Rect) -> Rect {
    let pad = (theme.gap / 2).max(1);
    let w = ((bar.w - pad * 2).max(0) / 24) * 24;
    // `cap`: a share of the bar, capped at a strip: a short day keeps a bar and not a row of
    // notches, a long one a bar and not a comb.
    let cap = theme.row_h * WEEK_CLOCK_CAP.0 / WEEK_CLOCK_CAP.1;
    let h = (bar.h * WEEK_CLOCK.0 / WEEK_CLOCK.1).min(cap) - pad;
    Rect::new(bar.x + (bar.w - w) / 2, bar.bottom() - pad - h, w, h.max(0))
}

/// `day_bar`: one day's total, as a bar up its own column with the figure over it and the hours cut
/// into its foot — see [`clock_box`]; the bar scales against the week; the foot against the day's
/// own busiest hour.
fn day_bar(cx: &mut Ctx, area: Rect, day: i64, most: i64, on: bool) {
    let theme: &Theme = cx.theme;
    let secs = cx.stats.day_seconds(day);
    paint::hline(cx.fb, area.x, area.bottom(), area.w, LIGHT, 1);
    if secs <= 0 {
        return;
    }
    cx.text.set_px(theme.small_px);
    let label = date::duration_tight(secs, cx.s());
    let lw = cx.text.measure_width(&label) as i32;
    let label_h = cx.text.line_height() as i32;

    // `room`: the bar takes what the figure over it leaves.
    let room = (area.h - label_h).max(1);
    let h = ((room as i64 * secs / most.max(1)) as i32).max(2);
    let bw = (area.w * WEEK_BAR_WIDTH.0 / WEEK_BAR_WIDTH.1).max(2);
    let bar = Rect::new(area.x + (area.w - bw) / 2, area.bottom() - h, bw, h);
    let ink = if on {
        cx.palette.mark
    } else {
        cx.palette.bar()
    };
    paint::fill_rgb(cx.fb, bar, ink);
    let hours = cx.stats.hours_over(day..=day);
    let busiest = hours.iter().copied().max().unwrap_or(0);
    // `WHITE_RGB` cuts the hours out of the bar, the marks reading as part of it.
    charts::hour_shape(cx.fb, clock_box(theme, bar), &hours, busiest, WHITE_RGB);
    cx.text.draw(
        cx.fb,
        area.x + (area.w - lw) / 2,
        bar.y - theme.gap / 3,
        &label,
        false,
    );
}

/// `month_grid`: the month holding `day`, in weeks of seven, each day naming its own books.
fn month_grid(cx: &mut Ctx, area: Rect, day: i64) {
    let theme: &Theme = cx.theme;
    let (year, month, _) = date::civil_from_days(day);
    let (head, grid) = area.split_top(charts::weekday_head_height(theme));
    charts::weekday_head(cx.fb, cx.text, theme, cx.s(), head, cx.week);

    let first = date::days_from_civil(year, month, 1);
    let last = first + date::days_in_month(year, month) - 1;
    let peak = peak_of(cx, first..=last);
    let tallest = hour_peak(cx, first..=last);
    let cells = charts::month_cells(grid, year, month, theme.gap, cx.week);

    // `row`: a week of the grid shares its lanes: a book read two days running draws one bar across
    // them.
    for row in cells.chunk_by(|a, b| a.1.y == b.1.y) {
        let days: Vec<Vec<usize>> = row.iter().map(|(day, _)| books_on(cx, *day)).collect();
        let depth = lane_count(theme, cell_inner(theme, row[0].1));
        let lanes = charts::lanes(&days, depth);
        for (day, cell) in row.iter() {
            let (_, _, dom) = date::civil_from_days(*day);
            head_line(cx, *cell, *day, &dom.to_string(), peak);
            let inner = cell_inner(theme, *cell);
            let hours = cx.stats.hours_over(*day..=*day);
            charts::hour_shape(
                cx.fb,
                shape_box(theme, inner),
                &hours,
                tallest,
                cx.palette.bar(),
            );
            cx.hit(Hit::Day(*day), *cell);
        }
        // `column`: a run reaches past its own cell; every bar of the week is drawn over the cells
        // the whole week laid down.
        for (column, (_, cell)) in row.iter().enumerate() {
            let inner = cell_inner(theme, *cell);
            let step = cell.w + theme.gap;
            for (lane, run) in lanes[column].iter().enumerate() {
                let Some(run) = run else { continue };
                if run.start != column {
                    continue;
                }
                let width = inner.w + step * (run.span as i32 - 1);
                book_bar(cx, lane_box(theme, inner, lane, width), run.book);
            }
            let named = lanes[column].iter().flatten().count();
            more_books(
                cx,
                inner,
                named.saturating_sub(1),
                days[column].len() - named,
            );
        }
    }
}

/// `year_map`: a year's blocks inside `area`, the month names over each one.
fn year_map(area: Rect, year: i64, theme: &Theme, week: WeekStart) -> charts::Heatmap {
    charts::heatmap(
        area,
        year,
        theme.gap / 2,
        week,
        YEAR_BLOCKS,
        theme.small_px as i32 * 2,
        theme.gap * 2,
    )
}

/// `year_heatmap`: the year holding `day`, one column to a week.
fn year_heatmap(cx: &mut Ctx, area: Rect, day: i64, picked: bool) {
    let theme: &Theme = cx.theme;
    let (year, _, _) = date::civil_from_days(day);
    let (side, grid) = area.split_left(gutter(theme));
    let map = year_map(grid, year, theme, cx.week);

    cx.text.set_px(theme.small_px);
    for (month, box_) in &map.months {
        let name = cx.s().months_short[(*month - 1).clamp(0, 11) as usize];
        let baseline = box_.y + cx.text.line_height() as i32;
        cx.text.draw(cx.fb, box_.x, baseline, name, false);
    }
    // `block`: Monday, Wednesday and Friday are named; the rows between have no room.
    for block in 0..YEAR_BLOCKS as usize {
        for weekday in [0usize, 2, 4] {
            let Some(box_) = map.rows.get(block * 7 + cx.week.column_of(weekday)) else {
                continue;
            };
            let name = cx.s().weekdays_short[weekday];
            let w = cx.text.measure_width(name) as i32;
            let baseline = box_.center_y() + cx.text.cap_height() as i32 / 2;
            cx.text
                .draw(cx.fb, side.right() - w - theme.gap, baseline, name, false);
        }
    }

    let peak = map
        .cells
        .iter()
        .map(|(day, _)| cx.stats.day_seconds(*day))
        .max()
        .unwrap_or(0);
    let rule = theme.rule();
    for (at, cell) in &map.cells {
        let secs = cx.stats.day_seconds(*at);
        match cx.palette.level(charts::level(secs, peak)) {
            Some(rgb) => paint::fill_rgb(cx.fb, *cell, rgb),
            None => {
                paint::fill(cx.fb, *cell, WHITE);
                paint::stroke(cx.fb, *cell, PALE, 1);
            }
        }
        if *at == cx.today {
            paint::stroke(cx.fb, *cell, INK, rule);
        }
        if picked && *at == day {
            paint::stroke(cx.fb, cell.inset(-rule), INK, rule);
        }
        // `secs > 0`: a day with nothing on it takes no tap, an empty cell between two read days
        // holding nothing to open.
        if secs > 0 {
            cx.hit(Hit::Day(*at), *cell);
        }
    }
}

/// `HEAD_BAND`: the band of a day's level across the head of its cell, in design pixels.
const HEAD_BAND: i32 = 12;

/// [`HEAD_BAND`] on this panel.
fn head_band(theme: &Theme) -> i32 {
    theme.px(HEAD_BAND)
}

/// `cell_inner`: the box a day's cell draws into: inside its own outline, and under the band across
/// its head. [`HEAD_BAND`] is spent out of the height the lanes stand in.
fn cell_inner(theme: &Theme, cell: Rect) -> Rect {
    let air = theme.gap / 2;
    // `_`: the air below the band is measured from the band, which runs to the cell's own edges;
    // every cell takes the same offset, band or none.
    let (_, under) = cell.split_top(head_band(theme) + air);
    Rect::new(
        cell.x + air,
        under.y,
        (cell.w - air * 2).max(0),
        (under.h - air).max(0),
    )
}

/// `head_line`: the date across the head of a day's cell, with the total against it; a `peak` above
/// zero lays [`head_band`] along the top edge at the day's own level.
fn head_line(cx: &mut Ctx, cell: Rect, day: i64, date: &str, peak: i64) {
    let theme: &Theme = cx.theme;
    let secs = cx.stats.day_seconds(day);
    paint::fill(cx.fb, cell, WHITE);
    paint::stroke(cx.fb, cell, if day == cx.today { INK } else { PALE }, 1);
    // `head_band`: the day's level along the cell's top edge.
    if let Some(rgb) = cx.palette.level(charts::level(secs, peak)) {
        let band = Rect::new(cell.x, cell.y, cell.w, head_band(theme));
        paint::fill_rgb(cx.fb, band, rgb);
    }

    let inner = cell_inner(theme, cell);
    let script = cx.ui_script();
    cx.text.set_px(theme.small_px);
    let baseline = inner.y + cx.text.cap_height() as i32;
    cx.text
        .draw_in(script, cx.fb, inner.x, baseline, date, false);
    if secs <= 0 {
        return;
    }
    let total = date::duration_tight(secs, cx.s());
    let w = cx.text.measure_width(&total) as i32;
    cx.text
        .draw(cx.fb, inner.right() - w, baseline, &total, false);
}

/// `over` more books than the lanes named, set against the right of the last
/// of them where the head line has no room for it.
fn more_books(cx: &mut Ctx, inner: Rect, lane: usize, over: usize) {
    if over == 0 {
        return;
    }
    let theme: &Theme = cx.theme;
    let bar = lane_box(theme, inner, lane, inner.w);
    let more = format!("+{over}");
    cx.text.set_px(theme.small_px);
    let w = cx.text.measure_width(&more) as i32;
    let baseline = bar.center_y() + cx.text.cap_height() as i32 / 2;
    paint::fill(
        cx.fb,
        Rect::new(bar.right() - w - theme.gap, bar.y, w + theme.gap, bar.h),
        WHITE,
    );
    cx.text.draw(cx.fb, bar.right() - w, baseline, &more, false);
}

/// `COVER_FLOOR`: rows of `theme.row_h` the shortest cover is drawn at.
const COVER_FLOOR: i32 = 3;

/// `cover_air`: the air the cover grid keeps: between one cover and the next, under the heading
/// before the first row, and under a cover before its figures.
fn cover_air(theme: &Theme) -> i32 {
    theme.gap * 2
}

/// `cover_grid`: every book read over `days` as its cover, what was read of it under each, as many
/// to a row as the width holds and as many rows as the band allows; a grid too small for them all
/// is paged from its heading.
fn cover_grid(cx: &mut Ctx, area: Rect, state: &State, days: std::ops::RangeInclusive<i64>) {
    let theme: &Theme = cx.theme;
    let s = cx.s();
    // `picked`: a day picked off the heatmap narrows the grid to that day.
    let picked = state.picked.then_some(state.day);
    let over = picked.map_or(days, |day| day..=day);
    let total = date::duration(cx.stats.span_seconds(over.clone()), s);
    let title = match picked {
        Some(day) => format!("{} · {total}", date::long_day(day, s).to_uppercase()),
        None => format!("{} · {total}", s.what_was_read),
    };
    let head = Rect::new(
        area.x,
        area.y,
        area.w,
        chrome::section_height(cx.text, theme),
    );
    let whole = chrome::section(cx.fb, cx.text, theme, area, &title);
    // `read`: most recently put down first, which is the order a shelf is read in.
    let mut read = cx.stats.book_totals_recent(over.clone());
    super::covered(cx.stats, cx.uncovered, &mut read);
    if picked.is_some() {
        open_day_chip(cx, head);
    }

    let (unidentified, seconds) = cx.stats.unidentified_over(over.clone());
    let foot = (unidentified > 0) as i32 * daybooks::note_height(cx);
    let inner = Rect::new(whole.x, whole.y, whole.w, (whole.h - foot).max(0));

    if read.is_empty() {
        cx.text.set_px(theme.body_px);
        let baseline = inner.y + cx.text.line_height() as i32;
        let script = cx.ui_script();
        cx.text
            .draw_in(script, cx.fb, inner.x, baseline, s.nothing_read, false);
        daybooks::note(
            cx,
            Rect::new(whole.x, baseline + theme.gap * 2, whole.w, foot),
            unidentified,
            seconds,
        );
        return;
    }

    // `reach`: the arrows take the ends of the grid's own row and the grid the middle, under a row
    // of `cover_air` below the heading.
    let reach = arrow_reach(cx);
    let air = cover_air(theme);
    let (_, inner) = inner.split_top(air.min(inner.h));
    let grid = Rect::new(
        inner.x + reach,
        inner.y,
        (inner.w - reach * 2).max(1),
        inner.h,
    );
    let (rows, columns, cell) = grid_of(cx, grid);
    let deep = (rows * columns).max(1) as usize;
    let from = state.list_from.min(super::last_page_at(read.len(), deep));
    let to = (from + deep).min(read.len());
    let paged = read.len() > deep;
    if paged {
        counted(cx, head, from, to, read.len(), picked.is_some());
        let last = super::last_page_at(read.len(), deep);
        let rows_h = (to - from).div_ceil(columns as usize) as i32 * (cell.h + air);
        let band = Rect::new(inner.x, inner.y, inner.w, rows_h.min(inner.h));
        step_arrow(
            cx,
            band,
            true,
            (from > 0).then(|| from.saturating_sub(deep)),
        );
        step_arrow(
            cx,
            band,
            false,
            (to < read.len()).then(|| (from + deep).min(last)),
        );
    }

    // `left`: a paged grid centres its covers between the arrows; a list that fits whole opens at
    // `inner`'s own left edge, level with the heading over it.
    let left = match paged {
        true => row_left(grid, cell, air, columns, to - from),
        false => inner.x,
    };
    for (slot, (book, secs)) in read[from..to].iter().enumerate() {
        let at = slot as i32;
        let box_ = Rect::new(
            left + (at % columns) * (cell.w + air),
            grid.y + (at / columns) * (cell.h + air),
            cell.w,
            cell.h,
        );
        let percent = cx.stats.percent_over(*book, over.clone());
        cover(cx, box_, *book, *secs, percent);
        cx.hit(Hit::Book(*book), box_);
    }
    let under = inner.y + (to - from).div_ceil(columns as usize) as i32 * (cell.h + air);
    daybooks::note(
        cx,
        Rect::new(whole.x, under, whole.w, whole.bottom() - under),
        unidentified,
        seconds,
    );
}

/// `arrow_reach`: the width an arrow beside the cover grid takes, its air included.
fn arrow_reach(cx: &mut Ctx) -> i32 {
    let theme: &Theme = cx.theme;
    cx.text.set_px(theme.head_px);
    cx.text.measure_width("›") as i32 + theme.gap * 2
}

/// `step_arrow`: an arrow at one end of `band`, opening the list at `at`; nothing is drawn where
/// there is no page that way.
fn step_arrow(cx: &mut Ctx, band: Rect, at_left: bool, at: Option<usize>) {
    let theme: &Theme = cx.theme;
    let Some(at) = at else { return };
    let reach = arrow_reach(cx);
    let said = match at_left {
        true => "‹",
        false => "›",
    };
    let box_ = match at_left {
        true => Rect::new(band.x, band.y, reach, band.h),
        false => Rect::new(band.right() - reach, band.y, reach, band.h),
    };
    cx.text.set_px(theme.head_px);
    let w = cx.text.measure_width(said) as i32;
    let baseline = box_.center_y() + cx.text.cap_height() as i32 / 2;
    cx.text
        .draw(cx.fb, box_.x + (box_.w - w) / 2, baseline, said, false);
    cx.hit(Hit::ListPage(at), box_);
}

/// `from`–`to` of `count` at the right of the heading the grid stands under,
/// left of the chip where one stands there.
fn counted(cx: &mut Ctx, head: Rect, from: usize, to: usize, count: usize, chipped: bool) {
    let theme: &Theme = cx.theme;
    let of = format!("{}–{to} {} {count}", from + 1, cx.s().of);
    cx.text.set_px(theme.small_px);
    let w = cx.text.measure_width(&of) as i32;
    let taken = chipped as i32 * (chip_width(cx, cx.s().open_day) + theme.gap);
    let row = chrome::heading_row(cx.text, theme, head);
    cx.text.set_px(theme.small_px);
    let baseline = row.center_y() + cx.text.cap_height() as i32 / 2;
    cx.text
        .draw(cx.fb, head.right() - taken - w, baseline, &of, false);
}

/// `chip_width`: how wide a chip carrying `said` stands, its padding included.
fn chip_width(cx: &mut Ctx, said: &str) -> i32 {
    let theme: &Theme = cx.theme;
    let script = cx.ui_script();
    cx.text.set_px(theme.small_px);
    cx.text.measure_width_in(script, said) as i32 + theme.gap * 2
}

/// `open_day_chip`: the chip opening the day the grid is narrowed to as its own page, at the right
/// of the heading naming that day.
fn open_day_chip(cx: &mut Ctx, head: Rect) {
    let theme: &Theme = cx.theme;
    let script = cx.ui_script();
    let said = cx.s().open_day;
    let w = chip_width(cx, said);
    let row = chrome::heading_row(cx.text, theme, head);
    let chip = Rect::new(row.right() - w, row.y, w, row.h);
    paint::stroke(cx.fb, chip, LIGHT, 1);
    let tw = cx.text.measure_width_in(script, said) as i32;
    let baseline = chip.center_y() + cx.text.cap_height() as i32 / 2;
    cx.text
        .draw_in(script, cx.fb, chip.x + (w - tw) / 2, baseline, said, false);
    cx.hit(Hit::OpenDay, chip);
}

/// `grid_of`: how the grid cuts `inner`: the rows and columns it holds, and one cell; a cell is a
/// cover with two lines under it, and the cover keeps its own two-to-three shape: the columns
/// follow from the height the rows leave.
fn grid_of(cx: &mut Ctx, inner: Rect) -> (i32, i32, Rect) {
    let theme: &Theme = cx.theme;
    cx.text.set_px(theme.small_px);
    let air = cover_air(theme);
    let under = cx.text.line_height() as i32 * 2 + air;
    let least = theme.row_h * COVER_FLOOR + under;

    let rows = ((inner.h + air) / (least + air)).max(1);
    let cell_h = (inner.h - air * (rows - 1)) / rows;
    let cover_h = (cell_h - under).max(1);
    let cell_w = cover::width_for(cover_h).max(figure_floor(cx));
    let columns = ((inner.w + air) / (cell_w + air)).max(1);
    (rows, columns, Rect::new(0, 0, cell_w, cell_h))
}

/// `row_left`: where a paged grid opens its covers inside `grid`; a page of fewer than `columns`,
/// and the remainder no whole number of cells covers, both leave the same air either side.
fn row_left(grid: Rect, cell: Rect, air: i32, columns: i32, shown: usize) -> i32 {
    let across = columns.min(shown as i32).max(1);
    let taken = across * cell.w + (across - 1) * air;
    grid.x + (grid.w - taken).max(0) / 2
}

/// `SMALLEST`: how far under the size it is given [`fitting_px`] sets.
const SMALLEST: f32 = 0.6;

/// `figure_floor`: the narrowest a cell is cut: `percent_reached` at 100, set at the size
/// [`fitting_px`] stops at; a cover narrower than this leaves its cell wide and stands centred in
/// it.
fn figure_floor(cx: &mut Ctx) -> i32 {
    let said = crate::lang::counted(cx.s().percent_reached, 100);
    cx.text.set_px(cx.theme.small_px * SMALLEST);
    let w = cx.text.measure_width(&said) as i32;
    cx.text.set_px(cx.theme.small_px);
    w
}

/// `cover`: one book of the grid: its cover, the reading under it, and `percent`.
fn cover(cx: &mut Ctx, box_: Rect, book: usize, secs: i64, percent: Option<i64>) {
    let theme: &Theme = cx.theme;
    let s = cx.s();
    cx.text.set_px(theme.small_px);
    let line = cx.text.line_height() as i32;
    // `under_h`: the cover keeps clear air under it before the figures start.
    let under_h = line * 2 + cover_air(theme);
    let (cover_box, under) = box_.split_top((box_.h - under_h).max(1));
    // `w`: a cell cut wide by `figure_floor` keeps `cover_box` at a cover's own shape.
    let w = cover::width_for(cover_box.h).min(cover_box.w);
    let cover_box = Rect::new(
        cover_box.x + (cover_box.w - w) / 2,
        cover_box.y,
        w,
        cover_box.h,
    );
    let stat = &cx.stats.books[book];
    // `cover::titled` sets the title into a box no cover draws into.
    if !cx.covers.draw(cx.fb, cover_box, &stat.thumbnail) {
        let script = crate::font::Script::of_language(&stat.language);
        cover::titled(cx, cover_box, &stat.title, script);
    }

    let read = date::duration_tight(secs, s);
    let percent = percent.map_or(String::new(), |p| {
        crate::lang::counted(s.percent_reached, p)
    });
    // `px`: both lines are set to the cover's own width: a title read for a hundred hours states a
    // wider figure than the cover beside it.
    let said: [&str; 2] = [&read, &percent];
    let px = fitting_px(cx.text, Script::Unknown, &said, box_.w, theme.small_px);
    cx.text.set_px(px);
    let mut baseline = under.y + theme.gap + cx.text.cap_height() as i32;
    for said in said {
        if said.is_empty() {
            continue;
        }
        let w = cx.text.measure_width(said) as i32;
        cx.text
            .draw(cx.fb, box_.x + (box_.w - w) / 2, baseline, said, false);
        baseline += cx.text.line_height() as i32;
    }
}

/// `fitting_px`: the largest size at or under `most` that sets every one of `said` inside `room`,
/// floored at [`SMALLEST`] of it.
fn fitting_px(text: &mut TextRenderer, script: Script, said: &[&str], room: i32, most: f32) -> f32 {
    let floor = most * SMALLEST;
    let mut px = most;
    while px > floor {
        text.set_px(px);
        let widest = said
            .iter()
            .map(|s| text.measure_width_in(script, s) as i32)
            .max()
            .unwrap_or(0);
        if widest <= room {
            break;
        }
        px = (px * room as f32 / widest.max(1) as f32)
            .min(px - 1.0)
            .max(floor);
    }
    px
}

/// `books_on`: the books read on one day, longest first.
fn books_on(cx: &Ctx, day: i64) -> Vec<usize> {
    cx.stats
        .book_totals(day..=day)
        .into_iter()
        .map(|(book, _)| book)
        .collect()
}

/// `peak_of`: the busiest day of a span, which every level on the page is banded against.
fn peak_of(cx: &Ctx, days: std::ops::RangeInclusive<i64>) -> i64 {
    cx.stats.busiest_day(days).map_or(0, |(_, secs)| secs)
}

/// `hour_peak`: the busiest single hour of any day of `days`; one scale under the whole grid: a
/// day's shape states how much was read in that hour.
fn hour_peak(cx: &Ctx, days: std::ops::RangeInclusive<i64>) -> i64 {
    days.filter_map(|day| cx.stats.hours_over(day..=day).into_iter().max())
        .max()
        .unwrap_or(0)
}

/// `lane_count`: Lanes a cell `inner` tall has room for, of [`LANES`].
fn lane_count(theme: &Theme, inner: Rect) -> usize {
    let room = shape_box(theme, inner).y - lane_box(theme, inner, 0, 1).y;
    ((room / lane_height(theme)).max(1) as usize).min(LANES)
}

/// `lane_height`: the height one lane takes, its air under it included.
fn lane_height(theme: &Theme) -> i32 {
    theme.small_px as i32 * 6 / 5
}

/// `lane_box`: where one lane's bar sits inside a cell, `width` across.
fn lane_box(theme: &Theme, inner: Rect, lane: usize, width: i32) -> Rect {
    let head = theme.small_px as i32 * 3 / 2;
    let each = lane_height(theme);
    Rect::new(
        inner.x,
        inner.y + head + lane as i32 * each,
        width,
        each - 2,
    )
}

/// `shape_box`: the hours strip across the foot of a cell.
fn shape_box(theme: &Theme, inner: Rect) -> Rect {
    let h = theme.small_px as i32 * 2 / 3;
    Rect::new(inner.x, inner.bottom() - h, inner.w, h)
}

/// `book_bar`: one book's bar: its title on a pale ground, clipped to the bar.
fn book_bar(cx: &mut Ctx, bar: Rect, index: usize) {
    let theme: &Theme = cx.theme;
    let book = &cx.stats.books[index];
    let script = Script::of_language(&book.language);
    let title = book.title.clone();
    paint::fill(cx.fb, bar, PALE);
    cx.text.set_px(theme.small_px);
    let room = (bar.w - theme.gap).max(1) as u32;
    let lines = cx.text.wrap_and_clamp_in(script, &title, room, 1);
    let baseline = bar.center_y() + cx.text.cap_height() as i32 / 2;
    cx.text.draw_in(
        script,
        cx.fb,
        bar.x + theme.gap / 2,
        baseline,
        lines.first().map(String::as_str).unwrap_or_default(),
        false,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::lang::Lang;
    use crate::settings::{SittingFloor, StatsFrom, TextSize};
    use crate::stats::tests::on_days;
    use crate::ui::theme::tests::PANELS;

    /// `HEAD`: a stand-in for `section_height`, in design pixels.
    const HEAD: i32 = 40;

    /// `FIGURES`: a stand-in for `chrome::figure_height`, in design pixels.
    const FIGURES: i32 = 90;

    fn page(w: u32, h: u32) -> (Theme, Rect) {
        let theme = Theme::for_screen(w, h);
        let area = chrome::content(&theme, theme.screen);
        (theme, area)
    }

    /// [`FIGURES`] on `theme`'s own panel.
    fn figures(theme: &Theme) -> i32 {
        theme.px(FIGURES)
    }

    /// [`HEAD`] on `theme`'s own panel.
    fn head(theme: &Theme) -> i32 {
        theme.px(HEAD)
    }

    /// `tall_page`: whether the page is a 7-inch one, which every band below stands one row deeper
    /// on.
    fn tall_page(theme: &Theme, area: Rect) -> bool {
        area.h >= theme.px(1400)
    }

    /// `wanted`: what `span_page` asks `bands` for at this span.
    fn wanted(span: Span, area: Rect, theme: &Theme) -> i32 {
        let day = date::days_from_civil(2026, 9, 3);
        grid_height(span, area, theme, day, WeekStart::Monday)
    }

    #[test]
    fn a_figure_of_one_is_named_in_the_singular() {
        let (new_year, week) = (date::days_from_civil(2027, 1, 1), WeekStart::Monday);
        let said = |days: &[i64]| {
            let record = on_days(days, 600);
            let from = StatsFrom::Kindle;
            let stats = Stats::build(&record, new_year, true, from, SittingFloor::All);
            let en = Lang::English.strings();
            let year = tallied(&stats, Span::Year.days(new_year, week), en);
            let board = alltime::board(&stats, new_year, week, en);
            [&year[1], &board[1], &board[3], &board[8]].map(|(n, name)| format!("{n} {name}"))
        };
        assert_eq!(
            said(&[new_year]),
            ["1 day read", "1 day read", "1 book", "1 week running"]
        );
        // `new_year - 7` stands in 2026, outside the year `tallied` is asked for.
        assert_eq!(
            said(&[new_year - 7, new_year]),
            ["1 day read", "2 days read", "1 book", "2 weeks running"]
        );
    }

    #[test]
    fn a_week_and_the_chip_after_it_stand_clear_of_both_arrows() {
        let Ok(mut text) = TextRenderer::load(24.0) else {
            return;
        };
        // `days`: an ordinary week, and one running into a new year.
        let days = [(2026, 12, 16), (2027, 1, 1)].map(|(y, m, d)| date::days_from_civil(y, m, d));
        for ((w, h), size) in PANELS
            .iter()
            .flat_map(|at| TextSize::ALL.map(|size| (*at, size)))
        {
            let theme = Theme::sized(w, h, size);
            let area = chrome::content(&theme, theme.screen);
            text.set_px(theme.head_px);
            let arrow = text.measure_width("›") as i32;
            for (lang, day) in Lang::ALL.iter().flat_map(|l| days.map(|day| (*l, day))) {
                let (s, script) = (lang.strings(), Script::of_language(lang.language_tag()));
                let title = Span::Week.name(day, WeekStart::Monday, s);
                text.set_px(theme.small_px);
                let chip = text.measure_width_in(script, s.now) as i32 + theme.gap * 2;
                text.set_px(theme.head_px);
                let wide = text.measure_width_in(script, &title) as i32;
                let centred = area.x + (area.w - wide) / 2;
                for (chip, next) in [(None, arrow), (Some(chip), arrow_floor(area))] {
                    let beside = chip.map_or(0, |chip| chip_air(&theme) + chip);
                    let clear = |name: &std::ops::Range<i32>| {
                        name.start >= area.x + arrow + theme.gap
                            && name.end + beside + theme.gap <= area.right() - next
                    };
                    let (px, name) = name_set(&mut text, &theme, script, area, &title, chip);
                    let at = format!("{w}x{h} {size:?} {title:?} {chip:?}: {name:?} at {px}");
                    assert!(clear(&name), "{at}");
                    // `whole`: the name centred at its full size, left there wherever it is clear.
                    let whole = centred..centred + wide;
                    if clear(&whole) {
                        assert_eq!((px, name), (theme.head_px, whole), "{at}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_bands_run_in_order_down_the_page() {
        for (w, h) in PANELS {
            let (theme, area) = page(w, h);
            for span in Span::CALENDAR {
                let listed = lists_books(span);
                let [picker, nav, stated, grid, list] = bands(
                    area,
                    &theme,
                    figures(&theme),
                    wanted(span, area, &theme),
                    listed,
                );
                assert_eq!(picker.y, area.y, "{w}x{h} {span:?}");
                assert_eq!(stated.h, figures(&theme), "{w}x{h} {span:?}");
                let order = match listed {
                    true => [picker, nav, stated, grid, list],
                    false => [picker, nav, stated, grid, grid],
                };
                for pair in order.windows(2).filter(|p| p[0] != p[1]) {
                    let air = pair[1].y - pair[0].bottom();
                    assert!(air >= theme.gap, "{w}x{h} {span:?}: bands touch, {air}");
                }
                assert!(list.bottom() <= area.bottom(), "{w}x{h} {span:?}");
                assert_eq!(list.h > 0, listed, "{w}x{h} {span:?}");
            }
        }
    }

    #[test]
    fn the_spans_are_picked_off_a_row_one_chip_tall() {
        for (w, h) in PANELS {
            let (theme, area) = page(w, h);
            for span in Span::CALENDAR {
                let want = wanted(span, area, &theme);
                let [picker, ..] = bands(area, &theme, figures(&theme), want, lists_books(span));
                assert_eq!(picker.h, chrome::chip_height(&theme), "{w}x{h} {span:?}");
            }
        }
    }

    #[test]
    fn every_span_states_its_figures_over_the_grid() {
        for (w, h) in PANELS {
            let (theme, area) = page(w, h);
            for span in Span::CALENDAR {
                let want = wanted(span, area, &theme);
                let [_, nav, stated, grid, _] =
                    bands(area, &theme, figures(&theme), want, lists_books(span));
                assert!(stated.y > nav.bottom(), "{w}x{h} {span:?}");
                assert!(stated.bottom() < grid.y, "{w}x{h} {span:?}");
                assert!(grid.h > stated.h, "{w}x{h} {span:?}: the grid is crowded");
            }
        }
    }

    #[test]
    fn a_month_gives_its_grid_the_whole_page() {
        for (w, h) in PANELS {
            let (theme, area) = page(w, h);
            let [_, nav, _, grid, list] = bands(area, &theme, figures(&theme), area.h, false);
            assert_eq!(list.h, 0, "{w}x{h}");
            assert_eq!(grid.bottom(), area.bottom(), "{w}x{h}");
            assert!(
                grid.h > (nav.bottom() - area.y) * 2,
                "{w}x{h}: the grid takes {} of {}",
                grid.h,
                area.h
            );
        }
    }

    #[test]
    fn a_week_and_a_year_leave_room_for_books_under_them() {
        for (w, h) in PANELS {
            let (theme, area) = page(w, h);
            for span in [Span::Week, Span::Year] {
                let want = wanted(span, area, &theme);
                let [_, _, _, grid, list] = bands(area, &theme, figures(&theme), want, true);
                assert_eq!(grid.h, want, "{w}x{h} {span:?}: the grid was cut");
                let room = list.h - head(&theme);
                let deep = tall_page(&theme, area) as i32;
                match span {
                    // `Span::Year` names its books by their covers: a cover deep enough to
                    // recognise, and the two lines under it.
                    Span::Year => assert!(
                        room >= theme.row_h * (2 + deep),
                        "{w}x{h}: {room} px for a row of covers"
                    ),
                    // `_`, a week, lists them, and the note goes under them.
                    _ => {
                        let rows = room / theme.row_h;
                        assert!(rows >= 3 + deep, "{w}x{h}: room for {rows} books");
                    }
                }
            }
        }
    }

    #[test]
    fn a_day_picked_off_a_year_narrows_its_books_before_it_opens() {
        let mut state = State::new(date::days_from_civil(2026, 9, 16));
        state.span = Span::Year;
        state.picked = true;
        assert!(
            !opens_page_whole(&state),
            "a picked day narrows the covers to it"
        );
        state.opened_day = true;
        assert!(opens_page_whole(&state), "and opens as its own page on ask");

        // `state.span`: a span with no book list under it opens a picked day either way.
        state.span = Span::Month;
        state.opened_day = false;
        assert!(opens_page_whole(&state));
    }

    #[test]
    fn a_week_bar_holds_its_own_hours_inside_it() {
        for (w, h) in PANELS {
            let (theme, area) = page(w, h);
            let want = wanted(Span::Week, area, &theme);
            let [_, _, _, grid, _] = bands(area, &theme, figures(&theme), want, true);
            let [dates, bars] = week_rows(grid, &theme);
            assert_eq!(dates.bottom(), bars.y, "{w}x{h}");
            assert_eq!(bars.bottom(), grid.bottom(), "{w}x{h}");

            let laid = charts::week_cells(bars, 0, theme.gap);
            assert_eq!(laid.len(), 7, "{w}x{h}");

            let cell = laid[0].1;
            let bw = cell.w * WEEK_BAR_WIDTH.0 / WEEK_BAR_WIDTH.1;
            assert!(bw < cell.w, "{w}x{h}: bar {bw} fills its column {}", cell.w);
            assert!(bw > cell.w * 3 / 4, "{w}x{h}: bar {bw} of {}", cell.w);
            for tall in [2, 8, 30, bars.h / 2, bars.h] {
                let bar = Rect::new(cell.x, cell.bottom() - tall, bw, tall);
                let clock = clock_box(&theme, bar);
                if clock.w <= 0 || clock.h <= 0 {
                    continue;
                }
                // `clock.w % 24`: every hour its own column of pixels, none of the box left over.
                assert_eq!(clock.w % 24, 0, "{w}x{h} {tall}: {} wide", clock.w);
                // `clock` stands inside `bar` on all four sides: no mark opens onto the page.
                assert!(clock.x > bar.x, "{w}x{h} {tall}");
                assert!(clock.right() < bar.right(), "{w}x{h} {tall}");
                assert!(clock.y > bar.y, "{w}x{h} {tall}");
                assert!(clock.bottom() < bar.bottom(), "{w}x{h} {tall}");
            }
            // `tallest`: a bar wide enough to state its hours at every height it reaches.
            let tallest = Rect::new(cell.x, cell.y, bw, bars.h);
            assert!(clock_box(&theme, tallest).w >= 24, "{w}x{h}: too narrow");
        }
    }

    #[test]
    fn a_paged_grid_leaves_the_same_air_either_side_of_its_covers() {
        let grid = Rect::new(100, 0, 1000, 400);
        let cell = Rect::new(0, 0, 140, 200);
        let (air, columns) = (20, 6);
        // `taken`: a full row: the remainder no whole number of cells covers splits.
        let taken = 6 * 140 + 5 * 20;
        let left = row_left(grid, cell, air, columns, 6);
        assert_eq!(left - grid.x, grid.right() - (left + taken));
        // `taken`: a page one short of the row centres the five it draws.
        let taken = 5 * 140 + 4 * 20;
        let left = row_left(grid, cell, air, columns, 5);
        assert_eq!(left - grid.x, grid.right() - (left + taken));
        // `full`: more books than one row holds opens where a full row opens.
        let full = row_left(grid, cell, air, columns, 6);
        assert_eq!(row_left(grid, cell, air, columns, 30), full);
        // `wide`: a cell wider than the grid opens at its left edge, never outside it.
        let wide = Rect::new(0, 0, 4000, 200);
        assert_eq!(row_left(grid, wide, air, columns, 1), grid.x);
    }

    /// `a_week_leaves_its_covers_a_band_a_cover_fits`: a cover is as tall as the band it stands in:
    /// the week's grid leaves one deep enough to draw a cover at.
    #[test]
    fn a_week_leaves_its_covers_a_band_a_cover_fits() {
        for (w, h) in PANELS {
            let (theme, area) = page(w, h);
            let want = wanted(Span::Week, area, &theme);
            let [_, _, _, grid, list] = bands(area, &theme, figures(&theme), want, true);
            assert_eq!(grid.h, want, "{w}x{h}: the grid took what it was given");
            let under = theme.small_px as i32 * 2 + cover_air(&theme);
            let least = theme.row_h * COVER_FLOOR + under;
            assert!(
                list.h >= least,
                "{w}x{h}: {} under a grid of {}",
                list.h,
                grid.h
            );
        }
    }

    /// `the_head_band_costs_the_cell_no_book`: the band stands at the head of the cell and the
    /// lanes under it, out of one height: [`HEAD_BAND`] may not be widened past the point where a
    /// cell stops holding the books its own panel has the room for.
    #[test]
    fn the_head_band_costs_the_cell_no_book() {
        for (w, h) in PANELS {
            let (theme, area) = page(w, h);
            let [_, _, _, grid, _] = bands(area, &theme, figures(&theme), area.h, false);
            let (_, cells) = grid.split_top(charts::weekday_head_height(&theme));
            let laid = charts::month_cells(cells, 2026, 8, theme.gap, WeekStart::Monday);
            let cell = laid[0].1;
            // `band`: the band is a share of the cell, never the half of it.
            let band = head_band(&theme);
            assert!(band >= 1, "{w}x{h}: the band rounded away");
            assert!(
                band * 8 <= cell.h,
                "{w}x{h}: a {band} px band over a {} px cell",
                cell.h
            );
            // `inner`: two books on a cell half an inch tall, one on any cell.
            let inner = cell_inner(&theme, cell);
            let want = 1 + (inner.h >= theme.px(150)) as usize;
            assert!(
                lane_count(&theme, inner) >= want,
                "{w}x{h}: the band left room for {} books",
                lane_count(&theme, inner)
            );
        }
    }

    #[test]
    fn a_month_cell_stacks_its_date_its_lanes_and_its_hours() {
        for (w, h) in PANELS {
            let (theme, area) = page(w, h);
            let [_, _, _, grid, _] = bands(area, &theme, figures(&theme), area.h, false);
            let (_, cells) = grid.split_top(charts::weekday_head_height(&theme));
            let laid = charts::month_cells(cells, 2026, 8, theme.gap, WeekStart::Monday);
            let inner = cell_inner(&theme, laid[0].1);

            // `depth`: half an inch of cell buys a second book; every cell holds one.
            let depth = lane_count(&theme, inner);
            let want = 1 + (inner.h >= theme.px(150)) as usize;
            assert!(depth >= want, "{w}x{h}: a cell holds {depth} books");
            assert!(
                lane_box(&theme, inner, 0, inner.w).y >= inner.y + theme.small_px as i32,
                "{w}x{h}: the first lane sits on the date"
            );
            assert!(
                lane_box(&theme, inner, depth - 1, inner.w).bottom() <= shape_box(&theme, inner).y,
                "{w}x{h}: lane {} runs into the hours",
                depth - 1
            );
        }
    }

    /// `day_list`: the list `day_page` draws the day's books into, on a `w` by `h` panel.
    fn day_list(w: u32, h: u32) -> (Theme, Rect) {
        let (theme, area) = page(w, h);
        let (_, rest) = area.split_top(chrome::chip_height(&theme) + theme.gap * 2);
        let [_, _, list] = home::bands(rest, &theme, figures(&theme), head(&theme));
        let head = head(&theme);
        (
            theme,
            Rect::new(list.x, list.y + head, list.w, list.h - head),
        )
    }

    #[test]
    fn a_day_page_holds_more_than_one_book_under_its_timeline() {
        for (w, h) in PANELS {
            let (theme, list) = day_list(w, h);
            let shown = daybooks::fits(daybooks::tests::set(&theme).floor(&theme), list.h, 9);
            assert!(shown >= 2, "{w}x{h}: room for {shown} books");
        }
    }

    #[test]
    fn paging_a_day_tiles_its_books_and_repeats_none() {
        for (w, h) in PANELS {
            let (theme, list) = day_list(w, h);
            for books in 0..=20usize {
                let deep =
                    daybooks::fits(daybooks::tests::set(&theme).floor(&theme), list.h, books);
                let last = super::super::last_page_at(books, deep);
                let (mut from, mut seen) = (0usize, 0usize);
                loop {
                    assert_eq!(from, seen, "{w}x{h}, {books} books: {from} repeats");
                    seen = (from + deep).min(books);
                    let next = (from + deep).min(last);
                    if next == from {
                        break;
                    }
                    from = next;
                }
                assert_eq!(seen, books, "{w}x{h}: {seen} of {books} books reached");
                assert_eq!(from, last, "{w}x{h}: paging stops short of {last}");
            }
        }
    }

    #[test]
    fn a_page_too_short_for_every_band_keeps_them_all_on_it() {
        let theme = Theme::for_screen(1264, 1680);
        let area = Rect::new(0, 0, 1186, 300);
        for listed in [true, false] {
            let out = bands(area, &theme, figures(&theme), 900, listed);
            for band in out {
                assert!(band.h >= 0, "{band:?}");
                assert!(band.y >= area.y, "{band:?} starts above the page");
                assert!(band.bottom() <= area.bottom(), "{band:?} runs off the page");
            }
        }
    }
}
