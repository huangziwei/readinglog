//! `settings`: the Kindle's settings in the sections, order and words of its config page, the
//! record's folder, Reset and the backups; and the welcome a record holding no sitting opens on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div, px,
    relative,
};

use readinglog_native::backup::{self, Backup};
use readinglog_native::lang::Strings;
use readinglog_native::record::Record;
use readinglog_native::view::backups::Row;
use readinglog_native::view::config::{self, Summary};

use super::act::{Act, Held, Ui};
use super::look::{self, Look, Stamp};
use super::style::{self, BOLD, MONO, c};
use super::{Shown, Words};
use crate::workspace::{self, RECORD, Workspace};

/// `rows`: a card of `rows`, each over a rule but the last.
fn rows(look: &Look, rows: Vec<Div>) -> Div {
    let last = rows.len().saturating_sub(1);
    style::card(look).children(rows.into_iter().enumerate().map(|(nth, row)| {
        row.flex()
            .justify_between()
            .items_center()
            .gap(px(16.))
            .py(px(7.))
            .text_size(px(13.))
            .when(nth < last, |this| {
                this.border_b_1().border_color(c(look.rule))
            })
    }))
}

/// `acts`: a row's buttons at its right, never wrapping.
fn acts() -> Div {
    div().flex().flex_none().items_center().whitespace_nowrap()
}

/// `act`: 6 px after what is before it, asking for `act`.
fn act(look: &Look, ui: &Ui, id: impl Into<SharedString>, act: Act, said: &str) -> AnyElement {
    ui.on(style::act(look).id(id.into()).ml(px(6.)), act)
        .child(said.to_string())
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn page(
    ws: &Workspace,
    shown: Option<&Shown>,
    s: &'static Strings,
    w: &Words,
    look: &Look,
    tag: &str,
    ui: &Ui,
    held: &Held,
) -> AnyElement {
    let offered = workspace::offered(ws.config.lang());
    let set = |key: &str| -> String {
        match key {
            "language" => ws.config.language.clone(),
            "week_start" => ws.config.week_start.clone(),
            "color_scheme" => ws.config.color_scheme.clone(),
            "figures" => ws.config.figures.clone(),
            "sitting_floor" => ws.config.sitting_floor.clone(),
            "show_unnamed" => ws.config.show_unnamed.clone(),
            "show_uncovered" => ws.config.show_uncovered.clone(),
            _ => String::new(),
        }
    };
    let summary = held.blocks.scrolling("settings-summary", || {
        shown.map(|shown| {
            let mut summary = Summary::of(&shown.record, &shown.stats, &ws.dir, false);
            for kindle in ws.kindles() {
                summary.backups += backup::list(&kindle).len();
                summary.backup_bytes += backup::sizes(&kindle).1;
            }
            summary
        })
    });
    let recorded = summary
        .as_ref()
        .as_ref()
        .and_then(|summary| config::recorded(summary, s));
    let mut out = div().child(style::head().child(style::title(tag, s.config)));
    let sections: [(&str, &[&str]); 3] = [
        (s.interface, &["language", "color_scheme"]),
        (s.the_calendar, &["week_start"]),
        (
            s.the_record,
            &["show_unnamed", "show_uncovered", "figures", "sitting_floor"],
        ),
    ];
    for (heading, keys) in sections {
        let said = match heading == s.the_record {
            true => recorded.clone().filter(|said| !said.is_empty()),
            false => None,
        };
        let mut lines: Vec<Div> = Vec::new();
        for key in keys.iter() {
            let Some(setting) = offered.iter().find(|o| o.key == *key) else {
                continue;
            };
            let chosen = set(setting.key);
            let chips = setting.picks.iter().enumerate().map(|(nth, pick)| {
                ui.on(
                    style::chip(look, pick.token == chosen.trim())
                        .id(SharedString::from(format!("set-{}-{nth}", setting.key))),
                    Act::Set(setting.key, pick.token.clone()),
                )
                .child(pick.label.clone())
            });
            lines.push(
                div()
                    .child(div().text_color(c(look.soft)).child(setting.label.clone()))
                    .child(style::chips().children(chips)),
            );
        }
        if heading == s.the_record {
            let dir = ws.dir.to_string_lossy().to_string();
            lines.push(
                div()
                    .child(
                        div()
                            .min_w_0()
                            .font_family(MONO)
                            .text_size(px(12.))
                            .text_color(c(look.soft))
                            .child(dir),
                    )
                    .child(
                        acts()
                            .child(act(
                                look,
                                ui,
                                "reveal",
                                Act::Reveal(ws.dir.clone()),
                                w.show_folder,
                            ))
                            .child(act(look, ui, "folder", Act::ChooseFolder, w.change_folder)),
                    ),
            );
            if !ws.kept().is_empty() {
                lines.push(
                    div()
                        .child(div().text_color(c(look.soft)).child(s.reset_row))
                        .child(acts().child(act(
                            look,
                            ui,
                            "reset",
                            Act::Reset,
                            w.remove_everything,
                        ))),
                );
            }
        }
        out = out.child(
            style::section()
                .child(style::section_head(look, heading, said))
                .child(rows(look, lines)),
        );
    }
    out.children(backups(ws, s, w, look, ui, held))
        .into_any_element()
}

/// `backups`: every backup in the record's folder, newest first, as the Kindle's own list states
/// it against its own folder's record, each with its delete, and under them the delete for them
/// all; `None` where the folder holds none.
fn backups(
    ws: &Workspace,
    s: &'static Strings,
    w: &Words,
    look: &Look,
    ui: &Ui,
    held: &Held,
) -> Option<AnyElement> {
    let listed = held.blocks.scrolling("settings-backups", || {
        let mut listed = reckoned(&ws.every_backup(), s);
        listed.sort_by(|a, b| b.0.stamp.cmp(&a.0.stamp));
        listed
    });
    if listed.is_empty() {
        return None;
    }
    let said = s.n_files.replace("{n}", &listed.len().to_string()).replace(
        "{size}",
        &config::bytes(listed.iter().map(|(b, _)| b.bytes).sum()),
    );
    let lines: Vec<Div> = listed
        .iter()
        .enumerate()
        .map(|(nth, (backup, row))| {
            div()
                .child(
                    div()
                        .text_color(c(look.soft))
                        .child(row.when.clone())
                        .child(div().text_size(px(10.8)).child(row.holds.clone())),
                )
                .child(acts().child(row.size.clone()).child(act(
                    look,
                    ui,
                    format!("delete-{nth}"),
                    Act::DeleteBackup(backup.path.clone()),
                    w.delete,
                )))
        })
        .collect();
    Some(
        style::section()
            .child(style::section_head(look, s.backups_row, Some(said)))
            .child(rows(look, lines))
            .child(div().mt(px(10.)).flex().justify_end().child(act(
                look,
                ui,
                "delete-all",
                Act::DeleteBackups,
                w.delete_all,
            )))
            .into_any_element(),
    )
}

/// `Rows`: each backup's row by path, beside its file's and record's [`Stamp`] and its strings.
type Rows = HashMap<PathBuf, ((Stamp, Option<Stamp>, usize), Row)>;

/// `ROWS`: the rows [`reckoned`] last made.
static ROWS: LazyLock<Mutex<Rows>> = LazyLock::new(Mutex::default);

/// `reckoned`: each backup `every` lists beside its [`config::row`] against the record of the folder
/// it is filed under, in `s`; a backup whose file and record stand as [`ROWS`] holds them is not
/// read again.
fn reckoned(every: &[(PathBuf, Backup)], s: &'static Strings) -> Vec<(Backup, Row)> {
    let mut rows = ROWS.lock().unwrap_or_else(PoisonError::into_inner);
    let mut kept = Rows::new();
    let mut out = Vec::new();
    for run in every.chunk_by(|a, b| a.0 == b.0) {
        let dir = run[0].0.join(RECORD);
        let own = Record::load(&dir);
        let held = look::stamp(&Record::file(&dir));
        for (_, backup) in run {
            let key =
                look::stamp(&backup.path).map(|file| (file, held, std::ptr::from_ref(s) as usize));
            let row = match (key, rows.remove(&backup.path)) {
                (Some(key), Some((was, row))) if was == key => row,
                _ => config::row(backup, &stated(&backup.path), &own, s),
            };
            if let Some(key) = key {
                kept.insert(backup.path.clone(), (key, row.clone()));
            }
            out.push((backup.clone(), row));
        }
    }
    *rows = kept;
    out
}

/// `stated`: what the backup at `at` states of itself, the record inside it standing in for the
/// sittings and days an `about.tsv` naming no first day leaves out.
fn stated(at: &Path) -> backup::About {
    let said = backup::about(at).unwrap_or_default();
    if said.is_empty() || !said.first.is_empty() {
        return said;
    }
    match backup::peek(at) {
        Ok(inside) => {
            let read = backup::About::of(&inside, &said.written);
            backup::About {
                sittings: read.sittings,
                first: read.first,
                last: read.last,
                ..said
            }
        }
        Err(_) => said,
    }
}

/// `welcome`: the page a record holding no sitting opens on, 12 % of the window's `height` down:
/// a backup to drop or pick, the card of the Kindle plugged in, and where a Kindle keeps its
/// backups.
pub(super) fn welcome(
    w: &Words,
    kindle: Option<&str>,
    look: &Look,
    tag: &str,
    ui: &Ui,
    held: &Held,
    height: f32,
) -> AnyElement {
    let drop = ui
        .on(
            div()
                .id("drop")
                .w_full()
                .mt(px(26.))
                .mb(px(18.))
                .py(px(46.))
                .px(px(20.))
                .border_2()
                .border_dashed()
                .border_color(c(look.rule))
                .rounded(px(14.))
                .bg(c(look.card))
                .text_color(c(look.soft))
                .text_size(px(15.))
                .hover(|this| this.border_color(c(look.accent)).text_color(c(look.ink))),
            Act::PickBackup,
        )
        .child(w.choose_backup);
    let card = kindle.map(|serial| {
        super::kindle_card(
            w,
            crate::kindles::model(serial),
            serial,
            look,
            ui,
            held,
            false,
        )
    });
    div()
        .max_w(px(560.))
        .mt(px(height * 0.12))
        .mx_auto()
        .text_center()
        .child(
            style::serif(div(), tag)
                .text_size(px(34.))
                .font_weight(BOLD)
                .line_height(relative(1.45))
                .mb(px(10.))
                .child("Reading Log"),
        )
        .child(style::lede(look).child(w.drop_hint))
        .child(drop)
        .children(card)
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(look.faint))
                .child(w.where_backups),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use readinglog_native::lang::Lang;

    use super::*;
    use crate::tests::{book, record_of, scratch, sitting};

    #[test]
    fn a_backup_or_its_record_rewritten_is_reckoned_again() {
        let s = Lang::English.strings();
        let kindle = scratch("backup-rows");
        let dir = kindle.join(RECORD);
        std::fs::create_dir_all(&dir).unwrap();
        let read = |days: &[&str]| {
            let sittings = (days.iter())
                .map(|day| sitting(&format!("{day}T09:00:00"), 100, 600))
                .collect();
            record_of(vec![book(100, "B0ROWS0001", "Rows")], sittings)
        };
        let (one, two) = (read(&["2026-12-01"]), read(&["2026-12-01", "2026-12-02"]));
        one.save(&dir).unwrap();
        let at = backup::keep_record(&kindle, &two, "261202:100000", false).unwrap();
        let every = || -> Vec<(PathBuf, Backup)> {
            let listed = backup::list(&kindle).into_iter();
            listed.map(|held| (kindle.clone(), held)).collect()
        };
        let rows = || -> Vec<Row> {
            reckoned(&every(), s)
                .into_iter()
                .map(|(_, row)| row)
                .collect()
        };
        let direct = |own: &Record| -> Vec<Row> {
            let made = every().into_iter();
            made.map(|(_, held)| config::row(&held, &stated(&held.path), own, s))
                .collect()
        };
        let first = rows();
        assert_eq!(first, direct(&one));
        assert_eq!(rows(), first);
        two.save(&dir).unwrap();
        let whole = rows();
        assert_eq!(whole, direct(&two));
        assert_ne!(whole, first);
        let smaller =
            backup::keep_record(&scratch("backup-rows-one"), &one, "261202:100000", false);
        std::fs::copy(smaller.unwrap(), &at).unwrap();
        let again = rows();
        assert_eq!(again, direct(&two));
        assert_ne!(again, whole);
    }
}
