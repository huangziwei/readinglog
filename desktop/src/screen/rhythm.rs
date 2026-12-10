//! `rhythm`: Rhythm as the Kindle states it at each zoom: the picker, the span between its
//! arrows, what it came to, its grid — a week's bars, a month's calendar, a year's strip — and
//! what was read; and All Time, a strip a year over its board.

use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, Div, IntoElement, ParentElement, SharedString, Styled, div, px};

use readinglog_native::date;
use readinglog_native::view::book as book_view;
use readinglog_native::view::{Shelf, Span, Window, alltime, covered, rhythm};

use super::chart::{self, Weeks};
use super::plot::Plot;
use super::style::{self, SEMIBOLD, c};
use super::{Card, Ctx, Route, in_year, tile};

/// `head`: the span picker: All Time, Year, Month and Week as the Kindle orders them, each a link
/// onto that span around `day`, `on` lit.
pub(super) fn head(cx: &Ctx, on: Option<Span>, day: i64) -> Div {
    let mut out = style::chips().mb(px(16.));
    for span in Span::ALL {
        let to = match span {
            Span::AllTime => Route::Span(Span::AllTime, 0),
            other => Route::Span(other, day),
        };
        out = out.child(cx.chip(
            SharedString::from(format!("picker-{}", span.label(cx.lang))),
            to,
            span.label(cx.lang),
            on == Some(span),
        ));
    }
    out
}

/// `spannav`: a span's name in the serif between what stands either side of it.
pub(super) fn spannav() -> Div {
    div().flex().items_center().gap(px(14.)).mb(px(6.))
}

/// `named`: the name of the span or the day shown.
pub(super) fn named(cx: &Ctx, name: impl Into<SharedString>) -> Div {
    style::serif(div(), &cx.tag)
        .text_size(px(30.))
        .font_weight(SEMIBOLD)
        .line_height(gpui::relative(1.45))
        .child(name.into())
}

/// `arrow`: the arrow stepping onto `to`, `key` naming the key it answers, or a faint one where
/// `to` is none.
pub(super) fn arrow(
    cx: &Ctx,
    key: &'static str,
    said: &'static str,
    to: Option<Route>,
) -> AnyElement {
    let look = &cx.look;
    let base = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded(px(8.))
        .text_size(px(22.))
        .line_height(px(22.))
        .bg(c(look.card));
    match to {
        Some(to) => cx
            .link(SharedString::from(format!("arrow-{key}")), to)
            .text_color(c(look.ink))
            .shadow(vec![style::drop(0., 0., 1., c(look.rule))])
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(30.))
            .rounded(px(8.))
            .text_size(px(22.))
            .line_height(px(22.))
            .bg(c(look.card))
            .child(said)
            .into_any_element(),
        None => base
            .text_color(c(look.rule))
            .shadow(vec![style::drop(0., 0., 1., c(look.edge))])
            .child(said)
            .into_any_element(),
    }
}

/// `span`: the span holding `day`: its name between the arrows, what it came to, its grid, and what
/// was read over it.
pub(super) fn span(cx: &Ctx, span: Span, day: i64) -> AnyElement {
    let days = span.days(day, cx.week);
    let grid = cx.block(("grid", 0), || {
        let grid = match span {
            Span::Week => chart::week(
                cx.stats,
                *days.start(),
                cx.today,
                &cx.look,
                cx.s,
                cx.width,
                &Route::Day,
                &cx.tag,
            ),
            Span::Month => chart::month(
                cx.stats,
                *days.start(),
                cx.week,
                cx.today,
                &cx.look,
                cx.s,
                cx.tones,
                cx.width,
                &Route::Day,
                &cx.tag,
            ),
            _ => year_strip(cx, day, cx.width, true),
        };
        style::card(&cx.look)
            .child(grid.draw("grid", cx.ui))
            .into_any_element()
    });
    let charted = matches!(span, Span::Year | Span::Month)
        .then(|| super::metadata::charts(cx, Some(days.clone()), Some(Window { span, day })));
    div()
        .child(head(cx, Some(span), day))
        .child(nav(cx, span, day))
        .child(lede(cx, span, day))
        .child(grid)
        .child(what_was_read(cx, days))
        .children(charted.into_iter().flatten())
        .into_any_element()
}

/// `nav`: the span's name between the arrows onto the span either side, an arrow standing only
/// where the record reaches that way, and `s.now` where the span does not hold `cx.today`.
fn nav(cx: &Ctx, span: Span, day: i64) -> Div {
    let days = span.days(day, cx.week);
    let prev = (*days.start() > cx.opened).then(|| Route::Span(span, span.step(day, -1)));
    let next = (*days.end() < cx.today).then(|| Route::Span(span, span.step(day, 1)));
    cx.drawn.borrow_mut().arrows = (prev.clone(), next.clone());
    spannav()
        .child(arrow(cx, "prev", "‹", prev))
        .child(named(cx, span.name(day, cx.week, cx.s)))
        .child(arrow(cx, "next", "›", next))
        .when(!days.contains(&cx.today), |this| {
            this.child(cx.chip("now", Route::Span(span, cx.today), cx.s.now, false))
        })
}

/// `rhythm::tallied` over the span holding `day`, as one line, its finished
/// books a link onto the Books list under the same window.
fn lede(cx: &Ctx, span: Span, day: i64) -> Div {
    let look = &cx.look;
    let days = span.days(day, cx.week);
    let finished = cx.stats.finished_over(days.clone());
    let mut out = style::lede(look).flex().flex_wrap().items_start();
    for (n, (value, name)) in rhythm::tallied(cx.stats, days, cx.s).iter().enumerate() {
        if n > 0 {
            out = out.child(style::sep(look));
        }
        let said = div()
            .flex()
            .items_start()
            .gap(px(4.))
            .child(style::strong(look, value.clone()))
            .child(name.to_string());
        out = match n == 3 && finished > 0 {
            true => out.child(super::underlined(
                cx,
                "finished",
                Route::shelf(Shelf::Finished, Some(Window { span, day })),
                said,
            )),
            false => out.child(said),
        };
    }
    out
}

/// `year_strip`: the year holding `day` as one strip, each day with reading a link onto its page
/// and each month's name onto that month at the day the arrows step `day` to.
fn year_strip(cx: &Ctx, day: i64, width: f32, months: bool) -> Plot {
    let (year, month, _) = date::civil_from_days(day);
    let weeks = Weeks::of(year, cx.week, 30.0, width);
    chart::strip(
        cx.stats,
        &weeks,
        cx.week,
        cx.s,
        &cx.look,
        cx.today,
        months,
        &Route::Day,
        &|first| {
            let (y, m, _) = date::civil_from_days(first);
            let to = Span::Month.step(day, (y - year) * 12 + m - month);
            Route::Span(Span::Month, to)
        },
        &cx.tag,
    )
}

/// `what_was_read`: every book read over `days` as its [`tile::tile`] over them, most recently put
/// down first, as the Kindle's grid under a span lists them. [`Ctx::unidentified`] closes it.
fn what_was_read(cx: &Ctx, days: std::ops::RangeInclusive<i64>) -> Div {
    let s = cx.s;
    let mut read = cx.stats.book_totals_recent(days.clone());
    covered(cx.stats, cx.uncovered, &mut read);
    let head = style::section_head(
        &cx.look,
        s.what_was_read,
        Some(date::duration(cx.stats.span_seconds(days.clone()), s)),
    );
    let body = match read.is_empty() {
        true => style::lede(&cx.look)
            .child(s.nothing_read)
            .into_any_element(),
        false => {
            let books: Vec<usize> = read.iter().map(|(at, _)| *at).collect();
            cx.covers("row", &books, |at| {
                tile::tile(cx, at, Some(days.clone()), false)
            })
            .into_any_element()
        }
    };
    style::section()
        .child(head)
        .child(body)
        .children(cx.unidentified(days))
}

/// `all_time`: all Time: what the record covers, a strip a year, the Kindle's four trends, and its
/// board, the finished books, the best day and the longest sitting each opening their own page.
pub(super) fn all_time(cx: &Ctx, years: &[i64]) -> AnyElement {
    let s = cx.s;
    let look = &cx.look;
    let strips = cx.block(("strips", 0), || {
        let mut strips = style::card(look).flex().flex_col().gap(px(14.));
        for (n, year) in years.iter().enumerate() {
            let day = in_year(cx.today, *year);
            let read = cx.stats.span_seconds(Span::Year.days(day, cx.week));
            let named = cx
                .link(
                    SharedString::from(format!("year-{year}")),
                    Route::Span(Span::Year, day),
                )
                .w(px(96.))
                .flex_none()
                .flex()
                .flex_col()
                .child(
                    style::serif(div(), &cx.tag)
                        .text_size(px(18.))
                        .font_weight(SEMIBOLD)
                        .child(year.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(look.soft))
                        .child(date::duration_coarse(read, s)),
                );
            let strip = year_strip(cx, day, cx.width - 110.0, n == 0);
            strips = strips.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(named)
                    .child(strip.draw(SharedString::from(format!("strip-{year}")), cx.ui)),
            );
        }
        strips.into_any_element()
    });
    let board = cx.block(("board", 0), || {
        let opens: [Option<Route>; 12] = {
            let finished = cx.stats.finished_in(i64::MIN..=i64::MAX).next().is_some();
            let best = cx.stats.busiest_day(i64::MIN..=i64::MAX);
            let longest = cx.stats.longest_sitting();
            let mut opens: [Option<Route>; 12] = Default::default();
            opens[4] = finished.then(|| Route::shelf(Shelf::Finished, None));
            opens[9] = best
                .filter(|(_, secs)| *secs > 0)
                .map(|(day, _)| Route::Day(day));
            opens[10] = longest
                .filter(|(_, secs)| *secs > 0)
                .map(|(day, _)| Route::Day(day));
            opens
        };
        let columns = cx.columns(cx.width, 120.0, 10.0);
        let mut board = style::card(look)
            .px(px(20.))
            .py(px(16.))
            .grid()
            .grid_cols(columns)
            .gap_x(px(10.))
            .gap_y(px(14.));
        let figures = alltime::board(cx.stats, cx.today, cx.week, s);
        for (nth, ((value, name), opens)) in figures.iter().zip(opens).enumerate() {
            if value == book_view::DASH {
                continue;
            }
            let dd = div()
                .text_size(px(16.))
                .font_weight(SEMIBOLD)
                .child(value.clone());
            let dt = div()
                .text_size(px(11.))
                .text_color(c(look.soft))
                .child(name.to_string());
            board = board.child(match opens {
                Some(to) => cx
                    .link(SharedString::from(format!("board-{nth}")), to)
                    .flex()
                    .flex_col()
                    .items_start()
                    .rounded(px(6.))
                    .child(dd.border_b_1().border_color(c(look.rule)))
                    .child(dt)
                    .into_any_element(),
                None => div()
                    .flex()
                    .flex_col()
                    .child(dd)
                    .child(dt)
                    .into_any_element(),
            });
        }
        board.into_any_element()
    });
    div()
        .child(head(cx, Some(Span::AllTime), cx.today))
        .child(spannav().child(named(cx, s.all_time)))
        .child(style::lede(look).child(alltime::since(cx.stats, cx.today, s)))
        .child(strips)
        .children(trends(cx))
        .children(super::metadata::charts(cx, None, None))
        .child(board.mt(px(30.)))
        .into_any_element()
}

/// `trends`: the Kindle's four trends, [`Ctx::per_row`] to a row: the average day and week, the
/// months, and the sittings by length.
fn trends(cx: &Ctx) -> Vec<AnyElement> {
    let s = cx.s;
    let width = cx.card_width(0, 4);
    let day = cx.stats.average_day(cx.today);
    let hours: Vec<String> = (0..24).map(|h| format!("{h:02}")).collect();
    let week = cx.stats.average_week(cx.today, cx.week);
    let weekdays: Vec<String> = (0..7)
        .map(|at| s.weekdays_short[cx.week.day_in(at)].to_string())
        .collect();
    let month = cx.stats.by_month(cx.today);
    let months: Vec<String> = s.months_short.iter().map(|m| m.to_string()).collect();
    let bands = cx.stats.sitting_bands();
    let total = bands.iter().sum();
    let sittings = cx.stats.fold(bands, total);
    let (first, floor) = (cx.stats.first_band(), cx.stats.sitting_floor);
    let lengths: Vec<String> = (0..sittings.values.len())
        .map(|at| alltime::sitting_name(at, first, floor, s))
        .collect();
    let cards = vec![
        trend(
            cx,
            0,
            s.an_average_day,
            chart::stated(&day, &hours, date::duration(day.each, s), s),
            || chart::fold(&day, &hours, 3, s, &cx.look, width, &cx.tag),
        ),
        trend(
            cx,
            1,
            s.an_average_week,
            chart::stated(&week, &weekdays, date::duration(week.each, s), s),
            || chart::fold(&week, &weekdays, 1, s, &cx.look, width, &cx.tag),
        ),
        trend(
            cx,
            2,
            s.by_month,
            chart::stated(&month, &months, date::duration(month.each, s), s),
            || chart::fold(&month, &months, 1, s, &cx.look, width, &cx.tag),
        ),
        trend(
            cx,
            3,
            s.sitting_lengths,
            chart::stated(&sittings, &lengths, format!("{total} {}", s.in_all), s),
            || {
                chart::columns(
                    &sittings.values,
                    &lengths,
                    6,
                    sittings.busiest,
                    &|n| match n {
                        0 => Vec::new(),
                        n => vec![n.to_string()],
                    },
                    &|at| format!("{} · {}", lengths[at], sittings.values[at]),
                    &|_| None,
                    &cx.look,
                    width,
                    120.0,
                    &cx.tag,
                )
            },
        ),
    ];
    super::split(cx, "trend", cards)
}

/// `trend`: the trend card `nth`: `name` and `said` over the chart `plot` draws.
fn trend<'a>(
    cx: &'a Ctx,
    nth: usize,
    name: &'static str,
    said: String,
    plot: impl FnOnce() -> Plot + 'a,
) -> Card<'a> {
    Box::new(move || {
        div()
            .flex()
            .flex_col()
            .child(style::section_head(&cx.look, name, Some(said)))
            .child(
                style::card(&cx.look)
                    .child(plot().draw(SharedString::from(format!("trend-{nth}")), cx.ui)),
            )
            .into_any_element()
    })
}
