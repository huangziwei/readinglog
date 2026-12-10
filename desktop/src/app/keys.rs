//! The keys: what a field says as it is typed in, stepped, kept or left, and what the page takes
//! itself while no field holds them: `ArrowLeft` and `ArrowRight` stepping a span or a day,
//! Command-A and `Escape` picking Books' tiles.

use std::ops::Range;
use std::time::Duration;

use gpui::{Context, KeyDownEvent, Window};

use readinglog_native::date;

use super::Root;
use crate::metadata::By;
use crate::screen::Route;
use crate::screen::act::{Editing, Key};
use crate::widget::field::Said;

/// `Follow`: the route's tag filters naming `from`, a type or a type and its tag, set as `to`, a
/// type standing alone keeping the tag a filter names; dropped where `to` is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Follow {
    pub from: (String, Option<String>),
    pub to: Option<(String, Option<String>)>,
}

impl Follow {
    /// `of`: `route` with its filters following.
    pub fn of(&self, route: &Route) -> Route {
        let fold = |words: &str| words.to_lowercase();
        refilter(route, |by| match by {
            By::Tag(r#type, is)
                if fold(r#type) == fold(&self.from.0)
                    && self
                        .from
                        .1
                        .as_ref()
                        .is_none_or(|tag| fold(is.as_deref().unwrap_or_default()) == fold(tag)) =>
            {
                let (to_type, to_tag) = self.to.as_ref()?;
                Some(By::Tag(
                    to_type.clone(),
                    to_tag.clone().or_else(|| is.clone()),
                ))
            }
            other => Some(other.clone()),
        })
    }

    /// `back`: the filters following back from `to` to `from`; `None` where they were dropped.
    pub fn back(&self) -> Option<Follow> {
        let to = self.to.clone()?;
        Some(Follow {
            from: to,
            to: Some(self.from.clone()),
        })
    }
}

/// `refilter`: `route` with each value it narrows Books to as `change` answers, dropped where it
/// answers none; any other route as it stands.
pub(super) fn refilter(route: &Route, change: impl Fn(&By) -> Option<By>) -> Route {
    let mut out = route.clone();
    if let Route::Books { by, .. } = &mut out {
        *by = by.iter().filter_map(change).collect();
    }
    out
}

/// `clock_of`: `said`, a time typed as its hour alone, its hour and minutes run together (`930`,
/// `2130`) or split by `:` or `.`, in full-width digits too, as `HH:MM` on a 24-hour clock;
/// `None` where it names no time.
pub(super) fn clock_of(said: &str) -> Option<String> {
    let narrow: String = said
        .chars()
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{3000}' => ' ',
            c => c,
        })
        .collect();
    let typed = narrow.trim();
    let digits = |run: &str| !run.is_empty() && run.bytes().all(|b| b.is_ascii_digit());
    let (h, m) = match typed.split_once([':', '.']) {
        Some((h, m)) if digits(h) && h.len() <= 2 && digits(m) && m.len() == 2 => (h, m),
        _ if digits(typed) && typed.len() <= 4 => match typed.len() > 2 {
            true => typed.split_at(typed.len() - 2),
            false => (typed, "0"),
        },
        _ => return None,
    };
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 23 && m <= 59).then(|| format!("{h:02}:{m:02}"))
}

/// `page_number`: a page field's number, -1 for an empty one or none, which the record refuses.
pub(super) fn page_number(said: &str) -> i64 {
    said.trim().parse().unwrap_or(-1)
}

/// `clock_step`: `said`, a time [`clock_of`] reads, its hour stepped `up` or down a step, or its
/// minute where `caret` stands past the hour, each wrapping round on its own; and the part stepped.
fn clock_step(said: &str, caret: usize, up: bool) -> Option<(String, Range<usize>)> {
    let at = clock_of(said)?;
    let by: i64 = if up { 1 } else { -1 };
    let (h, m): (i64, i64) = (at[..2].parse().ok()?, at[3..].parse().ok()?);
    let two = |n: i64, round: i64| format!("{:02}", (n + by).rem_euclid(round));
    Some(match caret > 2 {
        true => (format!("{}:{}", &at[..2], two(m, 60)), 3..5),
        false => (format!("{}:{}", two(h, 24), &at[3..]), 0..2),
    })
}

/// `days_in`: how many days month `m` of year `y` holds.
fn days_in(y: i64, m: i64) -> i64 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `day_step`: `said`, a day as `YYYY-MM-DD`, its year, month or day stepped `up` or down, the
/// one `caret` stands in, the month and the day wrapping round on their own and the day held in
/// its month; and the part stepped.
fn day_step(said: &str, caret: usize, up: bool) -> Option<(String, Range<usize>)> {
    date::parse_day(said).filter(|_| said.len() == 10)?;
    let by: i64 = if up { 1 } else { -1 };
    let (y, m, d): (i64, i64, i64) = (
        said[..4].parse().ok()?,
        said[5..7].parse().ok()?,
        said[8..].parse().ok()?,
    );
    let (y, m, d, range) = match caret {
        0..=4 => ((y + by).clamp(1, 9999), m, d, 0..4),
        5..=7 => (y, (m - 1 + by).rem_euclid(12) + 1, d, 5..7),
        _ => (y, m, (d - 1 + by).rem_euclid(days_in(y, m)) + 1, 8..10),
    };
    let d = d.min(days_in(y, m));
    Some((format!("{y:04}-{m:02}-{d:02}"), range))
}

impl Root {
    /// `key`: a key pressed while no field holds the keys: Command-A picking every tile of Books
    /// and `Escape` letting them go, `ArrowLeft` and `ArrowRight` going where the page's arrows go.
    pub(super) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(window) {
            return;
        }
        let keys = &event.keystroke;
        let held = &keys.modifiers;
        if !self.pickable.is_empty() {
            if keys.key == "a" && (held.platform || held.control) {
                self.held.picked = self.pickable.clone();
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if keys.key == "escape" && !self.held.picked.is_empty() {
                self.held.picked.clear();
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }
        if held.platform || held.control || held.alt {
            return;
        }
        let to = match keys.key.as_str() {
            "left" => self.arrows.0.clone(),
            "right" => self.arrows.1.clone(),
            _ => None,
        };
        if let Some(to) = to {
            cx.stop_propagation();
            self.go(to, cx);
        }
    }

    /// `said`: what the field `key` names says: a change, a key keeping, closing or stepping it.
    pub(super) fn said(
        &mut self,
        key: Key,
        said: Said,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if said == Said::Changed {
            if self.held.shut.as_ref() == Some(&key) {
                self.held.shut = None;
            }
            match key {
                Key::Search => self.search(cx),
                Key::Composer | Key::Editor => {}
                _ => cx.notify(),
            }
            return;
        }
        let multi = matches!(key, Key::Composer | Key::Editor);
        let said = match said {
            Said::Keep if !multi => Said::Enter,
            said => said,
        };
        let editing = self.held.editing.clone();
        match (&key, said) {
            (Key::Search, Said::Cancel) => {
                if let Some(field) = self.held.field(&Key::Search) {
                    field.update(cx, |field, cx| {
                        field.set_text("");
                        cx.notify();
                    });
                }
                self.search(cx);
            }
            (Key::Composer | Key::Editor, Said::Cancel) if editing.is_some() => {
                self.close_any(window, cx)
            }
            (Key::Composer | Key::Editor, Said::Keep) => match editing {
                Some(Editing::Composer) => {
                    if let Some(at) = self.at() {
                        self.keep_composed(at, cx);
                    }
                }
                Some(Editing::Written { .. } | Editing::Adding { .. }) if key == Key::Editor => {
                    self.keep_note(window, cx)
                }
                Some(Editing::Passage { .. } | Editing::Draft { .. }) if key == Key::Editor => {
                    self.keep_passage(window, cx)
                }
                Some(_) => self.keep(false, window, cx),
                None => {}
            },
            (Key::Page, Said::Enter) => self.keep_passage(window, cx),
            (Key::Page, Said::Cancel) => {
                if matches!(
                    editing,
                    Some(Editing::Passage { .. } | Editing::Draft { .. })
                ) {
                    self.close_any(window, cx)
                }
            }
            (Key::Meta(_), Said::Enter) => self.save_meta(cx),
            (Key::Meta(_), Said::Cancel) => self.close_meta(cx),
            (key, Said::Cancel) if key.types() => {
                self.put_back(key, cx);
                window.focus(&self.focus, cx);
            }
            (Key::FreshType, Said::Enter) => {
                if !self.held.text(&Key::FreshType, cx).trim().is_empty() {
                    self.refocus = Some((Key::FreshTag, false));
                    cx.notify();
                }
            }
            (key, Said::Enter) if key.types() => {
                if self.ask_of(key, cx).is_none() {
                    self.put_back(key, cx);
                    window.focus(&self.focus, cx);
                } else {
                    let again =
                        matches!(key, Key::More(_) | Key::FreshTag).then(|| self.again_of(key, cx));
                    self.keep_type(key.clone(), again, cx);
                }
            }
            (
                Key::Sheet(_)
                | Key::SheetType(_)
                | Key::SheetTag(..)
                | Key::AddType
                | Key::AddTag
                | Key::Rename(_)
                | Key::Link,
                Said::Cancel,
            ) => self.close_meta(cx),
            (Key::AddType | Key::AddTag, Said::Enter) => self.add_tag(cx),
            (Key::Rename(_), Said::Enter) => self.rename(Some(key.clone()), cx),
            (Key::Link, Said::Enter) => self.link(cx),
            (Key::Paper(_), Said::Enter) => self.add_paper(cx),
            (Key::Paper(_), Said::Cancel) => {
                if matches!(editing, Some(Editing::PaperAdd)) {
                    self.close_any(window, cx)
                }
            }
            (Key::Copy, Said::Enter) => {
                if let Some(at) = self.at() {
                    self.save_copy(at, cx);
                }
            }
            (Key::Copy, Said::Cancel) => {
                if matches!(editing, Some(Editing::PaperCopy)) {
                    self.close_any(window, cx)
                }
            }
            (Key::Log(_), Said::Enter) => {
                if let Some(at) = self.at() {
                    self.log_sitting(at, cx);
                }
            }
            (Key::Sitting(_), Said::Enter) => self.save_sitting(cx),
            (Key::Sitting(_), Said::Cancel) => {
                if matches!(editing, Some(Editing::Sitting(_))) {
                    self.close_any(window, cx)
                }
            }
            (Key::Log(name) | Key::Sitting(name), Said::Step(up)) => self.step(&key, name, up, cx),
            _ => {}
        }
    }

    /// `search` draws the route asking what the search holds once 220 ms pass with no change to
    /// it, unless an input method is composing in it.
    fn search(&mut self, cx: &mut Context<Self>) {
        self.searching = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(220))
                .await;
            let _ = this.update(cx, |root, cx| {
                let Some(field) = root.held.field(&Key::Search) else {
                    return;
                };
                if field.read(cx).composing() {
                    return;
                }
                let asked = field.read(cx).text().to_string();
                root.route = root.route.asking(&asked);
                root.show(cx);
            });
        }));
    }

    /// `step` steps the day or the time the field `key`, a logging or sitting field `name`, holds,
    /// the part its caret stands in selected after.
    fn step(&mut self, key: &Key, name: &str, up: bool, cx: &mut Context<Self>) {
        let Some(field) = self.held.field(key) else {
            return;
        };
        let (text, caret) = {
            let field = field.read(cx);
            (field.text().to_string(), field.selection().start)
        };
        let stepped = match name {
            "day" => day_step(&text, caret, up),
            _ => clock_step(&text, caret, up),
        };
        let Some((value, range)) = stepped else {
            return;
        };
        field.update(cx, |field, cx| {
            field.set_text(&value);
            field.select(range);
            cx.notify();
        });
    }

    /// `moved`: the keys gone from the field `was` names to the one `now` names, either none.
    /// The note field holding the keys stands as an open editor until it is left empty; a field of
    /// the tag table stands as one while it holds them and keeps what it asks for once they leave
    /// it for anywhere but the new type row's other field; a time is set as [`clock_of`] reads it.
    /// A page drawn afresh on the way opens nothing for `now`, whose field it makes again.
    pub(super) fn moved(&mut self, was: Option<Key>, now: Option<Key>, cx: &mut Context<Self>) {
        if was == Some(Key::Composer)
            && matches!(self.held.editing, Some(Editing::Composer))
            && self.held.text(&Key::Composer, cx).trim().is_empty()
        {
            self.held.editing = None;
        }
        if let Some(Key::Log(name) | Key::Sitting(name)) = &was
            && matches!(*name, "from" | "to")
            && let Some(field) = was.as_ref().and_then(|key| self.held.field(key))
        {
            let typed = field.read(cx).text().to_string();
            if let Some(clock) = clock_of(&typed).filter(|clock| *clock != typed) {
                field.update(cx, |field, cx| {
                    field.set_text(&clock);
                    cx.notify();
                });
            }
        }
        if let Some(left) = was.filter(Key::types) {
            let fresh = |key: &Key| matches!(key, Key::FreshType | Key::FreshTag);
            if !(fresh(&left) && now.as_ref().is_some_and(fresh)) {
                self.held.editing = None;
                let then = now.clone().filter(Key::types);
                self.keep_type(left, then, cx);
            }
        }
        if self.was != now {
            cx.notify();
            return;
        }
        if now == Some(Key::Composer) && self.held.editing.is_none() {
            self.held.editing = Some(Editing::Composer);
        }
        if now.as_ref().is_some_and(Key::types) {
            self.held.editing = Some(Editing::Types);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_read_as_typed_on_a_24_hour_clock() {
        assert_eq!(clock_of("930").as_deref(), Some("09:30"));
        assert_eq!(clock_of("2130").as_deref(), Some("21:30"));
        assert_eq!(clock_of("7").as_deref(), Some("07:00"));
        assert_eq!(clock_of(" 9.05 ").as_deref(), Some("09:05"));
        assert_eq!(clock_of("２１：３０").as_deref(), Some("21:30"));
        assert_eq!(clock_of("24:00"), None);
        assert_eq!(clock_of("9:5"), None);
        assert_eq!(clock_of("12345"), None);
    }

    #[test]
    fn a_step_wraps_the_part_the_caret_stands_in() {
        assert_eq!(clock_step("23:59", 0, true), Some(("00:59".into(), 0..2)));
        assert_eq!(clock_step("23:59", 4, true), Some(("23:00".into(), 3..5)));
        assert_eq!(
            day_step("2026-12-31", 9, true),
            Some(("2026-12-01".into(), 8..10))
        );
        assert_eq!(
            day_step("2026-01-31", 6, true),
            Some(("2026-02-28".into(), 5..7))
        );
        assert_eq!(
            day_step("2026-12-10", 2, false),
            Some(("2025-12-10".into(), 0..4))
        );
    }

    #[test]
    fn a_renamed_tag_is_followed_and_followed_back() {
        let route = Route::parse("/books?by=tag&type=Genre&is=Fantasy&by=author&is=Le%20Guin");
        let follow = Follow {
            from: ("genre".into(), Some("fantasy".into())),
            to: Some(("Genre".into(), Some("High Fantasy".into()))),
        };
        let followed = follow.of(&route);
        let Route::Books { by, .. } = &followed else {
            panic!("{followed:?}");
        };
        assert_eq!(by[0], By::Tag("Genre".into(), Some("High Fantasy".into())));
        assert_eq!(by[1], By::Author(Some("Le Guin".into())));
        let back = Route::parse("/books?by=tag&type=genre&is=fantasy&by=author&is=Le%20Guin");
        assert_eq!(follow.back().unwrap().of(&followed), back);
    }
}
