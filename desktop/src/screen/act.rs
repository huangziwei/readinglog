//! `act`: what a page asks of the window: [`Act`], what a click asks for; [`Key`], what each field
//! is for; [`Ui`], how an element takes an act, states a tip and tells what its field said;
//! [`Held`], what the window holds open as a page is drawn.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, Bounds, ClickEvent, Entity, EntityId, InteractiveElement, MouseButton, MouseMoveEvent,
    Pixels, Point, ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    TouchPhase, Window,
};

use super::Route;
use crate::edits::HighlightId;
use crate::metadata::links::Linking;
use crate::metadata::{Named, Patch, Tag};
use crate::widget::field::{Field, Said};

/// `Act`: what a click asks of the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// `Go`: the page `Route` names.
    Go(Route),
    /// `Now`: All Time's strip back where it opens, on the clock's day.
    Now,
    /// `PickBackup`: a backup picked in a dialog, imported.
    PickBackup,
    /// `Sync`: the Kindle whose cut serial is given, synced again.
    Sync(String),
    /// `ChooseFolder`: a folder picked in a dialog, shown from here on.
    ChooseFolder,
    /// `Reveal`: the folder shown in the Finder.
    Reveal(PathBuf),
    /// `DeleteBackup`: the backup at the path deleted, once asked.
    DeleteBackup(PathBuf),
    /// `DeleteBackups`: every backup deleted, once asked.
    DeleteBackups,
    /// `Reset`: everything the folder keeps removed, once asked.
    Reset,
    /// `Set`: the setting keyed set to the token.
    Set(&'static str, String),
    /// `Whole`: the chart the key names shown whole, or short again.
    Whole(String),
    /// `Jump`: the part of a book page the id names scrolled into view.
    Jump(&'static str),
    /// `Edit`: the passage, or the Kindle's note where `note`, that `id` names in the record of
    /// `kindle` opened on `words`; `edited` where a correction stands over it.
    Edit {
        kindle: String,
        id: HighlightId,
        note: bool,
        edited: bool,
        words: String,
    },
    /// `EditWritten`: the note written here that `written` names, opened on its Markdown.
    EditWritten { kindle: String, written: String },
    /// `AddNote`: a note opened for writing on the passage `id` names.
    AddNote { kindle: String, id: HighlightId },
    /// `EditPassage`: a paper book's passage made at `made` opened on its words and page.
    EditPassage {
        kindle: String,
        made: String,
        words: String,
        page: String,
    },
    /// `AddPassage`: a card opened heading the Journal for a passage of the paper book `added`.
    AddPassage { kindle: String, added: String },
    /// `SavePassage`: the open passage editor kept.
    SavePassage,
    /// `DeletePassage`: the paper passage the open editor holds deleted, once asked.
    DeletePassage,
    /// `Save`: the open editor of words kept.
    Save,
    /// `Revert`: the open editor's passage or note given its Kindle's words back.
    Revert,
    /// `Cancel`: whatever is open closed, as it stood.
    Cancel,
    /// `SaveNote`: the open note editor kept.
    SaveNote,
    /// `CancelNote`: the note editor closed, or the book page's note field emptied.
    CancelNote,
    /// `DeleteNote`: the note written here that the open editor holds deleted, once asked.
    DeleteNote,
    /// `WriteNote`: what the book page's note field holds written as a note on the book alone.
    WriteNote {
        kindle: String,
        key: String,
        extent: i64,
    },
    /// `EditMeta`: the head's editor opened.
    EditMeta,
    /// `CloseMeta`: the head's editor, the bulk editor, Rename… or *Same as…* closed.
    CloseMeta,
    /// `SaveMeta`: the head's editor kept.
    SaveMeta,
    /// `RevertField`: the field of the book given its Kindle's words back.
    RevertField(Named, &'static str),
    /// `Untag`: the tag taken off the book.
    Untag(Named, Tag),
    /// `UntagEvery`: the tag taken off every book holding it.
    UntagEvery(Tag),
    /// `SameAs`: *Same as…* set out for the value it asks of.
    SameAs(Box<Same>),
    /// `SaveLink`: the value *Same as…* set out counted as one with the name typed.
    SaveLink,
    /// `Separate`: the names of a link counted apart again, `said` flashed with Undo.
    Separate(Box<Linking>, String),
    /// `Rename`: Rename… opened.
    Rename,
    /// `SaveRename`: every name Rename… holds changed.
    SaveRename,
    /// `Unpick`: no book picked on Books.
    Unpick,
    /// `Bulk`: the bulk editor opened on the books picked.
    Bulk,
    /// `BulkBack`: the bulk editor's field giving each book its own words back, or not.
    BulkBack(&'static str),
    /// `DropTag`: the tag at its place in `Sheet::tags` struck or put back, or dropped where `new`.
    DropTag(usize),
    /// `SaveTag`: the tag the bulk editor's adding fields hold put in its list.
    SaveTag,
    /// `ApplyBulk`: the bulk editor applied to the books picked.
    ApplyBulk,
    /// `Suggest`: each book's own patch set, Undo offered.
    Suggest(Vec<(Named, Patch)>),
    /// `Option`: the option `name` of the pick list under the field `Key` taken into it.
    Option(Key, String),
    /// `Tile`: the tile of the book at `at` clicked with Command, Control or Shift (`range`).
    Tile { at: usize, range: bool },
    /// `NoKindle`: why a paper book cannot be added, flashed.
    NoKindle(String),
    /// `AddPaper`: the form adding a paper book opened, or closed again.
    AddPaper,
    /// `PaperKindle`: the Kindle the form adds a paper book to.
    PaperKindle(String),
    /// `SavePaper`: the paper book the form states added, its page opened.
    SavePaper,
    /// `PickCover`: a picture picked in a dialog as the add form's cover.
    PickCover,
    /// `UnpickCover`: the add form's cover taken off.
    UnpickCover,
    /// `RemovePaperCover`: the paper book shown with no cover, its editor taking it off on Save.
    RemovePaperCover,
    /// `LogSitting`: the sitting the logging fields state logged on the paper book `added`.
    LogSitting { kindle: String, added: String },
    /// `EditSitting`: the logged sitting opened in its editor.
    EditSitting(Box<Sitting>),
    /// `SaveSitting`: the logged sitting set to what its editor states.
    SaveSitting,
    /// `DeleteSitting`: the logged sitting deleted, once asked.
    DeleteSitting { kindle: String, logged: String },
    /// `MarkPaper`: the reading marked finished, or the mark taken off.
    MarkPaper {
        kindle: String,
        added: String,
        finished: bool,
    },
    /// `RestartPaper`: the finished reading set aside, once asked.
    RestartPaper { kindle: String, added: String },
    /// `ReadOnPaper`: the card adding a paper copy opened, or closed again.
    ReadOnPaper,
    /// `SaveCopy`: a paper copy of the Kindle book `key` added, of the pages its field states.
    SaveCopy { kindle: String, key: String },
    /// `JoinPaper`: the paper book `added` joined to the Kindle book `key`, once asked.
    JoinPaper {
        kindle: String,
        added: String,
        key: String,
    },
    /// `SeparatePaper`: the paper book parted from its Kindle book, once asked.
    SeparatePaper { kindle: String, added: String },
    /// `DeletePaper`: the paper book deleted, once asked.
    DeletePaper { kindle: String, added: String },
}

/// `Same`: what a *Same as…* button sets the linking field out with: the value asked of, the
/// question its field states, the pick list it offers, the type it offers tags of and the names
/// it leaves out, lower case.
#[derive(Debug, Clone, PartialEq)]
pub struct Same {
    pub linking: Linking,
    pub ask: String,
    pub pick: Offer,
    pub r#type: String,
    pub not: Vec<String>,
}

/// `Offer`: the list a pick list offers: the types in use, the tags in use, or the names of the
/// field Books is narrowed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Offer {
    Types,
    Tags,
    Names,
}

/// `Sitting`: a paper sitting as its row states it, which its editor opens on.
#[derive(Debug, Clone, PartialEq)]
pub struct Sitting {
    pub kindle: String,
    pub logged: String,
    pub day: String,
    pub from: String,
    pub to: String,
    pub from_page: String,
    pub to_page: String,
}

/// `Key`: what a field on the page is for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    /// `Search`: the route's own search.
    Search,
    /// `Composer`: the book page's note field.
    Composer,
    /// `Editor`: the open editor's words.
    Editor,
    /// `Page`: the open passage editor's page.
    Page,
    /// `Meta`: the head editor's field: `title`, `authors`, `publisher` or `pages`.
    Meta(&'static str),
    /// `Type`: a tag table field renaming the type it holds on every book.
    Type(String),
    /// `Tag`: a tag table field renaming the tag of the type it holds on every book.
    Tag(String, String),
    /// `More`: a tag table row's field adding a tag of its type to the book.
    More(String),
    /// `FreshType` and `FreshTag`: the new type row's type and its first tag.
    FreshType,
    FreshTag,
    /// `Sheet`: the bulk editor's field: `authors` or `publisher`.
    Sheet(&'static str),
    /// `SheetType`: the bulk editor's field of a type as its group holds it.
    SheetType(String),
    /// `SheetTag`: the bulk editor's field of a tag, its type and words as held.
    SheetTag(String, String),
    /// `AddType` and `AddTag`: the bulk editor's adding fields.
    AddType,
    AddTag,
    /// `Rename`: Rename…'s field of the name given.
    Rename(String),
    /// `Link`: *Same as…*'s field.
    Link,
    /// `Paper`: the add form's field: `title`, `author` or `pages`.
    Paper(&'static str),
    /// `Copy`: the paper copy's pages.
    Copy,
    /// `Log`: a logging field: `day`, `from`, `to`, `from_page` or `to_page`.
    Log(&'static str),
    /// `Sitting`: the open sitting editor's field, named as [`Key::Log`]'s.
    Sitting(&'static str),
}

impl Key {
    /// `types`: whether the field stands in the tag table.
    pub fn types(&self) -> bool {
        matches!(
            self,
            Key::Type(_) | Key::Tag(..) | Key::More(_) | Key::FreshType | Key::FreshTag
        )
    }

    /// `same`: whether `other` names this field, the words of each folded to lower case.
    pub fn same(&self, other: &Key) -> bool {
        let fold = |key: &Key| format!("{key:?}").to_lowercase();
        fold(self) == fold(other)
    }
}

/// `Card`: the line the Kindle card of `serial` states: `busy` while a sync runs, `wrong` once one
/// stopped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Card {
    pub serial: String,
    pub line: String,
    pub busy: bool,
    pub wrong: bool,
}

/// `Editing`: what holds an editor open.
#[derive(Debug, Clone, PartialEq)]
pub enum Editing {
    /// `Words`: the editor on the passage, or the Kindle's note where `note`, that `id` names,
    /// Revert standing where `edited`, `was` the words it opened on.
    Words {
        kindle: String,
        id: HighlightId,
        note: bool,
        edited: bool,
        was: String,
    },
    /// `Written`: the note editor on the note written here that `written` names.
    Written { kindle: String, written: String },
    /// `Adding`: the note editor adding a note on the passage `id` names.
    Adding { kindle: String, id: HighlightId },
    /// `Passage`: the passage editor on the paper passage made at `made`, opened on `was`, its
    /// words and page.
    Passage {
        kindle: String,
        made: String,
        was: (String, String),
    },
    /// `Draft`: the card adding a passage to the paper book `added`.
    Draft { kindle: String, added: String },
    /// `Composer`: the book page's note field, holding words or the keys.
    Composer,
    /// `Meta`: the head's editor.
    Meta,
    /// `Types`: a field of the tag table.
    Types,
    /// `Sheet`: the bulk editor.
    Sheet(Box<Sheet>),
    /// `Renaming`: Rename….
    Renaming,
    /// `Linking`: *Same as…*, set out as asked.
    Linking(Box<Same>),
    /// `PaperAdd`: the form adding a paper book.
    PaperAdd,
    /// `PaperCopy`: the card adding a Kindle book's paper copy.
    PaperCopy,
    /// `Sitting`: a logged sitting's editor.
    Sitting(Box<Sitting>),
}

/// `SheetTag`: a tag of the bulk editor: its type and words, how many of the books picked hold
/// it, and whether it waits to be added (`new`) or stands struck through (`gone`).
#[derive(Debug, Clone, PartialEq)]
pub struct SheetTag {
    pub r#type: String,
    pub tag: String,
    pub held: usize,
    pub new: bool,
    pub gone: bool,
}

/// `Sheet`: the bulk editor as it stands: the books it edits, by their place in `Stats::books`,
/// the fields giving each book its own words back, and its tags.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub books: Vec<usize>,
    pub back: HashSet<&'static str>,
    pub tags: Vec<SheetTag>,
}

/// `Cover`: a picture shown before it is kept: the file picked, and the copy fitted as a paper
/// book's cover is.
#[derive(Debug, Clone, PartialEq)]
pub struct Cover {
    pub picture: PathBuf,
    pub shown: std::sync::Arc<gpui::Image>,
}

/// `Held`: what the window holds open, which a page reads as it is drawn.
#[derive(Default)]
pub struct Held {
    /// `card`: the Kindle card's line.
    pub card: Option<Card>,
    /// `whole`: the charts shown whole, by their key.
    pub whole: HashSet<String>,
    /// `editing`: what holds an editor open.
    pub editing: Option<Editing>,
    /// `picked`: the books picked on Books, by their place in `Stats::books`.
    pub picked: Vec<usize>,
    /// `picked_last`: the book a click with Shift picks from.
    pub picked_last: Option<usize>,
    /// `kindle`: the Kindle the add form adds a paper book to, where the folder holds several.
    pub kindle: Option<String>,
    /// `cover`: the add form's picture.
    pub cover: Option<Cover>,
    /// `staged`: the picture the head's editor shows in the hero's place.
    pub staged: Option<Cover>,
    /// `off`: whether the head's editor takes the paper book's cover off on Save.
    pub off: bool,
    /// `lit`: the cover a drag is over: `false` the add form's well, `true` a paper book's hero.
    pub lit: Option<bool>,
    /// `focused`: the field holding the keys as the page is drawn.
    pub focused: Option<Key>,
    /// `fields`: every field the page holds, by what it is for.
    pub fields: RefCell<HashMap<Key, Entity<Field>>>,
    /// `used`: the fields the page drawn holds, in the order it draws them.
    pub used: RefCell<Vec<Key>>,
    /// `was`: the words each field held as the page made it, which a change is reckoned against.
    pub was: RefCell<HashMap<Key, String>>,
    /// `shut`: the field whose pick list an option taken shuts until its words change.
    pub shut: Option<Key>,
    /// `slim`: the part in view of a book page scrolled past its hero, the slim bar standing.
    pub slim: Option<&'static str>,
    /// `marks`: the bounds each tracked part of the page was laid out at, by its name.
    pub marks: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    /// `blocks`: the blocks a long page is drawn in, as last laid out.
    pub blocks: Blocks,
    /// `strip`: how All Time's strip stands scrolled.
    pub strip: Rc<RefCell<Strip>>,
}

/// `SLIP`: how far across fingers slip, in px, as they start a scroll down.
const SLIP: f32 = 3.;

/// `WAY`: how much of a swipe's way, in px, tells whether it runs across or down.
const WAY: f32 = 40.;

/// `Strip`: how a strip wider than its view stands scrolled.
#[derive(Default)]
pub struct Strip {
    /// `from`: the column the view opens at, `None` until a scroll moves it.
    pub from: Option<f32>,
    /// `gone`: how far across and how far down the last [`WAY`] of the swipe under way went.
    gone: (f32, f32),
}

impl Strip {
    /// `scroll` moves the view by `event` where its swipe runs across, answering whether it does:
    /// a column `pitch` wide and a wheel's line `line`, from the column `opening` the first time
    /// and as far as the column `most`.
    pub fn scroll(
        &mut self,
        event: &ScrollEvent,
        line: Pixels,
        pitch: f32,
        opening: f32,
        most: f32,
    ) -> bool {
        let by = event.delta.pixel_delta(line).map(f32::from);
        let fingers = event.delta.precise();
        // `Moved` under fingers carries a swipe on; a touch, a lift and a wheel's notch start one.
        if !fingers || event.touch_phase != TouchPhase::Moved {
            self.gone = (0., 0.);
        }
        let (across, down) = (self.gone.0 + by.x.abs(), self.gone.1 + by.y.abs());
        let kept = (WAY / (across + down)).min(1.);
        self.gone = (across * kept, down * kept);
        if across <= down.max(if fingers { SLIP } else { 0. }) {
            return false;
        }
        let to = self.from.unwrap_or(opening) - by.x / pitch;
        self.from = Some(to.clamp(0., most));
        true
    }
}

/// `Block`: a block of a page, by its kind and its place among the blocks of that kind.
pub type Block = (&'static str, usize);

/// `Blocks`: the blocks a long page is drawn in, each built while it stands near the part of the
/// page column in view, a spacer its height while it stands further.
#[derive(Default)]
pub struct Blocks {
    /// `laid`: each block's top in the page column and its height, as last laid out.
    pub laid: Rc<RefCell<HashMap<Block, (f32, f32)>>>,
    /// `seen`: the stretch of the column in view as the frame is drawn; `None` builds every block.
    pub seen: Option<(f32, f32)>,
    /// `whole`: whether the frame keeps fields as a whole build does: every frame but a scroll.
    pub whole: bool,
    /// `scroll`: the page column's scroll handle, a block's top reckoned from its content's top.
    pub scroll: ScrollHandle,
    /// `window`: the view drawing the page, drawn again where a spacer is laid out in view.
    pub window: Option<EntityId>,
    /// `made`: what [`Blocks::kept`] keeps, by its name.
    made: Made,
    /// `scrolled`: what [`Blocks::scrolling`] keeps, by its name.
    scrolled: Made,
    /// `holding`: the block whose last build drew the field holding the keys, never a spacer.
    holding: Cell<Option<Block>>,
    /// `fielded`: the blocks whose last build drew a field.
    fielded: RefCell<HashSet<Block>>,
    /// `typed`: the words of each field the page read as it was built, by the field's key.
    typed: RefCell<HashMap<Key, String>>,
    /// `page`: the page the frame before drew, `None` once [`Blocks::forget`] runs.
    page: Option<Page>,
    /// `stale`: whether [`Blocks::stale`] ran since the frame before.
    stale: bool,
    /// `at`: the column's scroll offset as the frame before was drawn.
    at: f32,
    /// `visits`: the pages left for another link, latest first, [`VISITS`] at most.
    visits: Vec<Visit>,
}

/// `Made`: what a page reckons, by its name.
type Made = RefCell<HashMap<&'static str, Rc<dyn Any>>>;

/// `VISITS`: how many pages [`Blocks::visits`] holds.
const VISITS: usize = 16;

/// `Visit`: `page` as the frame leaving it laid it out: `laid`, its blocks' places; `fielded`,
/// those drawing a field; `typed`, the words its fields held as it read them; `holding`, the block
/// drawing the field holding the keys.
struct Visit {
    page: Page,
    laid: HashMap<Block, (f32, f32)>,
    fielded: HashSet<Block>,
    typed: HashMap<Key, String>,
    holding: Option<Block>,
}

/// `Drawn`: what a frame keeps of the frames before it, as [`Blocks::drawn`] finds it.
#[derive(Clone, Copy)]
pub enum Drawn {
    /// `Scrolled`: the page the frame before drew, built in part, its kept figures kept.
    Scrolled,
    /// `Resized`: that page at another size or scale factor, built whole, its kept figures kept.
    Resized,
    /// `Back`: the page `Blocks::visits` holds at this place, opened at its top, built in part.
    Back(usize),
    /// `Afresh`: built whole, nothing kept.
    Afresh,
}

/// `Page`: what a page is drawn from, its scroll offset aside: its link, the column's width and the
/// window's height, the window's scale factor, its record's `id`, the Kindle plugged in, and what
/// [`Held`] holds open.
#[derive(Clone, PartialEq)]
pub struct Page {
    pub link: String,
    pub size: [f32; 2],
    pub scale: f32,
    pub record: usize,
    pub plugged: Option<String>,
    card: Option<Card>,
    whole: HashSet<String>,
    editing: Option<Editing>,
    picked: Vec<usize>,
    picked_last: Option<usize>,
    kindle: Option<String>,
    cover: Option<Cover>,
    staged: Option<Cover>,
    off: bool,
    lit: Option<bool>,
    focused: Option<Key>,
    shut: Option<Key>,
    slim: Option<&'static str>,
}

impl Blocks {
    /// `kept`: what `make` reckons, made once for the frames drawing one [`Page`] at any size and
    /// scale factor, and kept under `name` while they last.
    pub fn kept<T: 'static>(&self, name: &'static str, make: impl FnOnce() -> T) -> Rc<T> {
        held_or_made(&self.made, name, make)
    }

    /// `scrolling`: what `make` reads, made again on every frame but a [`Drawn::Scrolled`] one
    /// whose column scrolled, and kept under `name` across those.
    pub fn scrolling<T: 'static>(&self, name: &'static str, make: impl FnOnce() -> T) -> Rc<T> {
        held_or_made(&self.scrolled, name, make)
    }

    /// `spacer`: the height `block` was last laid out at, where it stood further than half the
    /// column's height from the stretch in view; `None` builds it, as it does the block holding
    /// the keys and, on a [`Blocks::whole`] frame, a block whose last build drew a field.
    pub fn spacer(&self, block: Block) -> Option<f32> {
        let fielded = self.whole && self.fielded.borrow().contains(&block);
        if fielded || self.holding.get() == Some(block) {
            return None;
        }
        let (from, to) = self.seen?;
        let (top, height) = *self.laid.borrow().get(&block)?;
        let reach = (to - from) / 2.;
        (top + height < from - reach || top > to + reach).then_some(height)
    }

    /// `built` notes whether `block`, built, drew the field holding the keys and whether it drew a
    /// field.
    pub fn built(&self, block: Block, holds: bool, fields: bool) {
        if holds {
            self.holding.set(Some(block));
        } else if self.holding.get() == Some(block) {
            self.holding.set(None);
        }
        let mut fielded = self.fielded.borrow_mut();
        match fields {
            true => fielded.insert(block),
            false => fielded.remove(&block),
        };
    }

    /// `noting`: what notes `block`, a spacer where `spacer`, in [`Blocks::laid`] as laid out over
    /// the bounds it is given: the height noted kept while [`Blocks::seen`] is set and the two
    /// differ by a device pixel or less, the page drawn again where a spacer stands in view.
    pub fn noting(
        &self,
        block: Block,
        spacer: bool,
    ) -> impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static {
        let (laid, scroll, seen, view) = (
            self.laid.clone(),
            self.scroll.clone(),
            self.seen,
            self.window,
        );
        move |bounds, window, cx| {
            let origin = scroll.bounds().top() + scroll.offset().y;
            let top = f32::from(bounds.top() - origin);
            let height = f32::from(bounds.size.height);
            let pixel = 1. / window.scale_factor();
            let mut laid = laid.borrow_mut();
            let kept = laid
                .get(&block)
                .map(|(_, was)| *was)
                .filter(|was| seen.is_some() && (was - height).abs() <= pixel);
            laid.insert(block, (top, kept.unwrap_or(height)));
            let shown = seen.is_some_and(|(from, to)| top + height > from && top < to);
            if let (true, true, Some(view)) = (spacer, shown, view) {
                cx.defer(move |cx| cx.notify(view));
            }
        }
    }

    /// `read` notes `words` as what the field `key` names held as the page read it.
    pub fn read(&self, key: &Key, words: &str) {
        self.typed
            .borrow_mut()
            .insert(key.clone(), words.to_string());
    }

    /// `drawn`: what a frame of `page` keeps, `text` giving each field's words: the page the frame
    /// before drew, at any size, where no [`Blocks::stale`] ran since; else, where `top` opens the
    /// page at its top, a visit to it; either one where its fields hold the words it read.
    pub fn drawn(&self, page: &Page, top: bool, text: impl Fn(&Key) -> String) -> Drawn {
        let as_read =
            |typed: &HashMap<Key, String>| typed.iter().all(|(key, words)| text(key) == *words);
        let was = (self.page.as_ref()).filter(|_| !self.stale && as_read(&self.typed.borrow()));
        match was {
            Some(was) if was == page => return Drawn::Scrolled,
            Some(was) if was.resized(page) => return Drawn::Resized,
            _ => {}
        }
        let back = (self.visits.iter())
            .position(|visit| top && visit.page == *page && as_read(&visit.typed));
        back.map_or(Drawn::Afresh, Drawn::Back)
    }

    /// `stale` sets the next frame to keep nothing of the frame before it.
    pub fn stale(&mut self) {
        self.stale = true;
    }

    /// `forget`: [`Blocks::stale`], with every visit dropped and the page drawn kept out of them.
    pub fn forget(&mut self) {
        self.stale = true;
        self.page = None;
        self.visits.clear();
    }

    /// `frame` readies a frame of `page` as `drawn` has it, setting [`Blocks::seen`] and
    /// [`Blocks::whole`]; where `left` says the frame before drew another link, its page joins the
    /// visits, and visits to another record leave them.
    pub fn frame(&mut self, page: Page, drawn: Drawn, left: bool) {
        let back = match drawn {
            Drawn::Back(at) => Some(self.visits.remove(at)),
            _ => None,
        };
        if let Some(was) = self.page.take().filter(|_| left) {
            self.visits.retain(|visit| visit.page != was);
            let visit = Visit {
                page: was,
                laid: self.laid.take(),
                fielded: self.fielded.take(),
                typed: self.typed.take(),
                holding: self.holding.take(),
            };
            self.visits.insert(0, visit);
            self.visits.truncate(VISITS);
        }
        self.visits.retain(|visit| visit.page.record == page.record);
        let at = f32::from(self.scroll.offset().y);
        self.whole = !matches!(drawn, Drawn::Scrolled) || at == self.at;
        if self.whole {
            self.scrolled.borrow_mut().clear();
        }
        self.at = at;
        let gone = (-at).clamp(0., f32::from(self.scroll.max_offset().y));
        let tall = f32::from(self.scroll.bounds().size.height);
        self.seen = match (drawn, back) {
            (Drawn::Scrolled, _) => Some((gone, gone + tall)),
            (Drawn::Resized, _) => {
                self.laid.borrow_mut().clear();
                self.fielded.borrow_mut().clear();
                None
            }
            (_, Some(visit)) => {
                *self.laid.borrow_mut() = visit.laid;
                *self.fielded.borrow_mut() = visit.fielded;
                *self.typed.borrow_mut() = visit.typed;
                self.holding.set(visit.holding);
                self.made.borrow_mut().clear();
                Some((gone, gone + tall.max(page.size[1])))
            }
            _ => {
                self.laid.borrow_mut().clear();
                self.fielded.borrow_mut().clear();
                self.made.borrow_mut().clear();
                self.typed.borrow_mut().clear();
                None
            }
        };
        self.stale = false;
        self.page = Some(page);
    }
}

/// `held_or_made`: what `held` holds under `name`, else what `make` makes, held there.
fn held_or_made<T: 'static>(held: &Made, name: &'static str, make: impl FnOnce() -> T) -> Rc<T> {
    let was = held.borrow().get(name).cloned();
    if let Some(was) = was.and_then(|was| was.downcast::<T>().ok()) {
        return was;
    }
    let made = Rc::new(make());
    held.borrow_mut().insert(name, made.clone());
    made
}

impl Page {
    /// `resized`: whether `other` is `self` at another size or scale factor.
    fn resized(&self, other: &Page) -> bool {
        let at = Page {
            size: other.size,
            scale: other.scale,
            ..self.clone()
        };
        at == *other
    }
}

impl Held {
    /// `page`: the [`Page`] `self` draws at `link`, `size` the column's width and the window's
    /// height, `scale` the window's scale factor, off the record `record` names with `plugged`
    /// plugged in.
    pub fn page(
        &self,
        link: String,
        size: [f32; 2],
        scale: f32,
        record: usize,
        plugged: Option<String>,
    ) -> Page {
        let Held {
            card,
            whole,
            editing,
            picked,
            picked_last,
            kindle,
            cover,
            staged,
            off,
            lit,
            focused,
            fields: _,
            used: _,
            was: _,
            shut,
            slim,
            marks: _,
            blocks: _,
            strip: _,
        } = self;
        Page {
            link,
            size,
            scale,
            record,
            plugged,
            card: card.clone(),
            whole: whole.clone(),
            editing: editing.clone(),
            picked: picked.clone(),
            picked_last: *picked_last,
            kindle: kindle.clone(),
            cover: cover.clone(),
            staged: staged.clone(),
            off: *off,
            lit: *lit,
            focused: focused.clone(),
            shut: shut.clone(),
            slim: *slim,
        }
    }

    /// `close` closes whatever is held open: an editor, the cover it shows, a form.
    pub fn close(&mut self) {
        self.editing = None;
        self.staged = None;
        self.off = false;
    }

    /// `busy`: whether a field's input method is composing or an editor stands open, which a
    /// poll and a resync wait on.
    pub fn busy(&self, cx: &App) -> bool {
        let composing = self
            .fields
            .borrow()
            .values()
            .any(|field| field.read(cx).composing());
        composing || self.editing.is_some()
    }

    /// `field`: the field `key` names, where the page holds one.
    pub fn field(&self, key: &Key) -> Option<Entity<Field>> {
        self.fields.borrow().get(key).cloned()
    }

    /// `text`: the words of the field `key` names, empty where the page holds none.
    pub fn text(&self, key: &Key, cx: &App) -> String {
        self.field(key)
            .map(|field| field.read(cx).text().to_string())
            .unwrap_or_default()
    }

    /// `drop` lets go of each field `which` names, the page making it again as it draws it.
    pub fn drop(&self, which: impl Fn(&Key) -> bool) {
        self.fields.borrow_mut().retain(|key, _| !which(key));
        self.was.borrow_mut().retain(|key, _| !which(key));
    }

    /// `was`: the words the field `key` names held as the page made it, empty where it holds none.
    pub fn was(&self, key: &Key) -> String {
        self.was.borrow().get(key).cloned().unwrap_or_default()
    }
}

type Asked = Rc<dyn Fn(Act, &mut Window, &mut App)>;
type Tip = Rc<dyn Fn(Option<SharedString>, Point<Pixels>, &mut Window, &mut App)>;
type Told = Rc<dyn Fn(Key, Said, &mut Window, &mut App)>;

/// `Ui`: how a page's elements reach the window: a click's [`Act`], the tip a hover states, and
/// what a field says.
#[derive(Clone)]
pub struct Ui {
    asked: Asked,
    tip: Tip,
    told: Told,
}

impl Ui {
    /// `new`: a `Ui` answering each act through `asked`, each tip through `tip` (`None` taking it
    /// away), and each word a field says through `told`.
    pub fn new(
        asked: impl Fn(Act, &mut Window, &mut App) + 'static,
        tip: impl Fn(Option<SharedString>, Point<Pixels>, &mut Window, &mut App) + 'static,
        told: impl Fn(Key, Said, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            asked: Rc::new(asked),
            tip: Rc::new(tip),
            told: Rc::new(told),
        }
    }

    /// `ask`: `act`, as a click on an element taking it asks it.
    pub fn ask(&self, act: Act, window: &mut Window, cx: &mut App) {
        (self.asked)(act, window, cx)
    }

    /// `tell_tip`: `tip` stated beside the pointer at `at`, or taken away.
    pub fn tell_tip(
        &self,
        tip: Option<SharedString>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        (self.tip)(tip, at, window, cx)
    }

    /// `teller`: what the field `key` names says, told the window.
    pub fn teller(&self, key: Key) -> impl Fn(Said, &mut Window, &mut App) + 'static {
        let told = self.told.clone();
        move |said, window, cx| told(key.clone(), said, window, cx)
    }

    /// `on`: `el` taking `act` on a click, under a pointing hand, the innermost such element
    /// answering.
    pub fn on<E: StatefulInteractiveElement + Styled>(&self, el: E, act: Act) -> E {
        let asked = self.asked.clone();
        el.cursor_pointer()
            .on_click(move |_: &ClickEvent, window, cx| {
                cx.stop_propagation();
                asked(act.clone(), window, cx)
            })
    }

    /// `held`: `el` taking `act` as the mouse goes down on it, the field holding the keys keeping
    /// them.
    pub fn held<E: InteractiveElement + Styled>(&self, el: E, act: Act) -> E {
        let asked = self.asked.clone();
        el.cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                asked(act.clone(), window, cx)
            })
    }

    /// `kept`: `el` leaving the keys with the field holding them as the mouse goes down on it, a
    /// click on it taking its act.
    pub fn kept<E: InteractiveElement>(&self, el: E) -> E {
        el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    /// `tipped`: `el` stating `tip` beside the pointer while it is over it, the innermost tipped
    /// element under the pointer stating its own.
    pub fn tipped<E: InteractiveElement>(&self, el: E, tip: impl Into<SharedString>) -> E {
        let said: SharedString = tip.into();
        let tell = self.tip.clone();
        el.on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
            tell(Some(said.clone()), event.position, window, cx);
            cx.stop_propagation();
        })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{ScrollDelta, point, px};

    use super::*;

    /// `opened` readies `blocks` for a frame of `page` as the window does, `left` where the frame
    /// before drew another link, the fields holding `words`.
    fn opened(blocks: &mut Blocks, page: &Page, left: bool, words: &str) -> Drawn {
        let drawn = blocks.drawn(page, left, |_| words.to_string());
        blocks.frame(page.clone(), drawn, left);
        drawn
    }

    /// `at`: the page `Held::default` draws at `link`, `width` wide.
    fn at(link: &str, width: f32) -> Page {
        Held::default().page(link.to_string(), [width, 600.], 2., 1, None)
    }

    /// `scrolled` moves `strip` by `delta`, a column and a wheel's line both 10 px, from the column
    /// 20 as it opens and as far as the column 50.
    fn scrolled(strip: &mut Strip, delta: ScrollDelta) -> bool {
        let event = ScrollEvent {
            delta,
            ..ScrollEvent::default()
        };
        strip.scroll(&event, px(10.), 10., 20., 50.)
    }

    #[test]
    fn a_sideways_swipe_moves_a_strip_as_far_as_its_ends() {
        let mut strip = Strip::default();
        let swipe = |x: f32, y: f32| ScrollDelta::Pixels(point(px(x), px(y)));
        assert!(scrolled(&mut strip, swipe(30., 4.)));
        assert_eq!(strip.from, Some(17.));
        assert!(scrolled(&mut strip, swipe(-15., 0.)));
        assert_eq!(strip.from, Some(18.5));
        assert!(scrolled(&mut strip, swipe(-9000., 0.)));
        assert_eq!(strip.from, Some(50.));
        assert!(scrolled(&mut strip, swipe(9000., 0.)));
        assert_eq!(strip.from, Some(0.));
    }

    #[test]
    fn a_scroll_down_the_page_leaves_a_strip_where_it_opened() {
        let mut strip = Strip::default();
        let down = ScrollDelta::Pixels(point(px(4.), px(-30.)));
        assert!(!scrolled(&mut strip, down));
        assert!(!scrolled(&mut strip, ScrollDelta::Lines(point(0., -3.))));
        assert_eq!(strip.from, None);
        assert!(scrolled(&mut strip, ScrollDelta::Lines(point(-2., 0.))));
        assert_eq!(strip.from, Some(22.));
        assert!(scrolled(&mut strip, ScrollDelta::Lines(point(0.1, 0.))));
    }

    /// `swiped` runs `strip` through a swipe as a trackpad reports it, a touch, `first`, and
    /// `count` events of `by`, answering how many of those moved it.
    fn swiped(strip: &mut Strip, first: (f32, f32), by: (f32, f32), count: usize) -> usize {
        let mut sent = |touch_phase, (x, y): (f32, f32)| {
            let delta = ScrollDelta::Pixels(point(px(x), px(y)));
            let event = ScrollEvent {
                delta,
                touch_phase,
                ..ScrollEvent::default()
            };
            strip.scroll(&event, px(10.), 10., 20., 50.)
        };
        assert!(!sent(TouchPhase::Started, (0., 0.)));
        assert!(!sent(TouchPhase::Started, first));
        (0..count).filter(|_| sent(TouchPhase::Moved, by)).count()
    }

    #[test]
    fn a_swipe_runs_the_way_most_of_it_goes() {
        // `first`: a pixel astray, which settles nothing for the slow swipe or scroll after it.
        let mut strip = Strip::default();
        assert_eq!(swiped(&mut strip, (0., 1.), (-2.5, 0.), 30), 29);
        assert_eq!(strip.from, Some(27.25));
        assert_eq!(swiped(&mut strip, (1., 0.), (0., -2.5), 30), 0);
        assert_eq!(strip.from, Some(27.25));
        // `by`: a hand's drift, down in a swipe and across in a scroll.
        assert_eq!(swiped(&mut strip, (-1., -1.), (-10., -6.), 20), 20);
        assert_eq!(swiped(&mut strip, (-1., -1.), (-6., -10.), 20), 0);
    }

    #[test]
    fn a_swipe_turned_down_without_a_lift_is_the_pages_within_its_way() {
        let mut strip = Strip::default();
        assert_eq!(swiped(&mut strip, (-1., 0.), (-10., 0.), 20), 20);
        let down = ScrollDelta::Pixels(point(px(0.), px(-10.)));
        let held = (0..20).filter(|_| scrolled(&mut strip, down)).count();
        assert!(held as f32 * 10. <= WAY, "{held}");
    }

    #[test]
    fn a_page_opened_again_is_built_in_part_off_its_last_visit() {
        let (journal, today) = (at("/journal", 900.), at("/", 900.));
        let mut blocks = Blocks::default();
        assert!(matches!(
            opened(&mut blocks, &journal, true, ""),
            Drawn::Afresh
        ));
        let runs = (0..3).map(|nth| (("run", nth), (nth as f32 * 800., 800.)));
        blocks.laid.borrow_mut().extend(runs);
        assert!(matches!(
            opened(&mut blocks, &today, true, ""),
            Drawn::Afresh
        ));
        assert!(matches!(
            opened(&mut blocks, &journal, true, ""),
            Drawn::Back(0)
        ));
        assert_eq!(blocks.spacer(("run", 1)), None);
        assert_eq!(blocks.spacer(("run", 2)), Some(800.));
        blocks.forget();
        assert!(matches!(
            opened(&mut blocks, &today, true, ""),
            Drawn::Afresh
        ));
        assert!(matches!(
            opened(&mut blocks, &journal, true, ""),
            Drawn::Afresh
        ));
        assert_eq!(blocks.spacer(("run", 2)), None);
    }

    #[test]
    fn a_page_resized_keeps_its_figures_and_an_act_drops_them() {
        let mut blocks = Blocks::default();
        opened(&mut blocks, &at("/year/2026", 900.), true, "");
        let made = blocks.kept("figures", || 1);
        let resized = at("/year/2026", 700.);
        assert!(matches!(
            opened(&mut blocks, &resized, false, ""),
            Drawn::Resized
        ));
        assert!(Rc::ptr_eq(&blocks.kept("figures", || 2), &made));
        assert!(matches!(
            opened(&mut blocks, &resized, false, ""),
            Drawn::Scrolled
        ));
        blocks.stale();
        assert!(matches!(
            opened(&mut blocks, &resized, false, ""),
            Drawn::Afresh
        ));
        assert_eq!(*blocks.kept("figures", || 2), 2);
    }

    #[test]
    fn what_is_read_lasts_while_the_column_only_scrolls() {
        let settings = at("/settings", 900.);
        let mut blocks = Blocks::default();
        opened(&mut blocks, &settings, true, "");
        let read = blocks.scrolling("backups", || 1);
        let kept = blocks.kept("summary", || 1);
        blocks
            .scroll
            .set_offset(Point::new(Pixels::ZERO, Pixels::from(-40.)));
        assert!(matches!(
            opened(&mut blocks, &settings, false, ""),
            Drawn::Scrolled
        ));
        assert!(Rc::ptr_eq(&blocks.scrolling("backups", || 2), &read));
        assert!(matches!(
            opened(&mut blocks, &settings, false, ""),
            Drawn::Scrolled
        ));
        assert_eq!(*blocks.scrolling("backups", || 2), 2);
        assert!(Rc::ptr_eq(&blocks.kept("summary", || 3), &kept));
        blocks
            .scroll
            .set_offset(Point::new(Pixels::ZERO, Pixels::from(-80.)));
        opened(&mut blocks, &at("/settings", 700.), false, "");
        assert_eq!(*blocks.scrolling("backups", || 3), 3);
    }

    #[test]
    fn a_block_drawing_a_field_is_built_on_every_frame_but_a_scroll() {
        let (books, today) = (at("/books", 900.), at("/", 900.));
        let mut blocks = Blocks::default();
        opened(&mut blocks, &books, true, "");
        blocks.built(("listed", 0), false, true);
        blocks.built(("row", 0), false, false);
        let far = [(("listed", 0), (2000., 400.)), (("row", 0), (2400., 400.))];
        blocks.laid.borrow_mut().extend(far);
        assert!(matches!(
            opened(&mut blocks, &books, false, ""),
            Drawn::Scrolled
        ));
        assert!(blocks.whole);
        assert_eq!(blocks.spacer(("listed", 0)), None);
        assert_eq!(blocks.spacer(("row", 0)), Some(400.));
        blocks
            .scroll
            .set_offset(Point::new(Pixels::ZERO, Pixels::from(-40.)));
        opened(&mut blocks, &books, false, "");
        assert!(!blocks.whole);
        assert_eq!(blocks.spacer(("listed", 0)), Some(400.));
        opened(&mut blocks, &today, true, "");
        assert!(matches!(
            opened(&mut blocks, &books, true, ""),
            Drawn::Back(0)
        ));
        assert!(blocks.whole);
        assert_eq!(blocks.spacer(("listed", 0)), None);
        assert_eq!(blocks.spacer(("row", 0)), Some(400.));
    }

    #[test]
    fn a_page_whose_words_moved_is_built_whole() {
        let (books, today) = (at("/books", 900.), at("/", 900.));
        let mut blocks = Blocks::default();
        opened(&mut blocks, &books, true, "salt");
        blocks.read(&Key::Search, "salt");
        assert!(matches!(
            opened(&mut blocks, &books, false, "salt"),
            Drawn::Scrolled
        ));
        assert!(matches!(
            opened(&mut blocks, &books, false, "sal"),
            Drawn::Afresh
        ));
        blocks.read(&Key::Search, "sal");
        opened(&mut blocks, &today, true, "sal");
        assert!(matches!(
            blocks.drawn(&books, true, |_| "salt".into()),
            Drawn::Afresh
        ));
        assert!(matches!(
            blocks.drawn(&books, true, |_| "sal".into()),
            Drawn::Back(0)
        ));
    }
}
