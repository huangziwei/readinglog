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
    Pixels, Point, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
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
    /// `picked`: the books picked on Books, by their place in `Stats::books`; `picked_last`, the
    /// one a click with Shift picks from.
    pub picked: Vec<usize>,
    pub picked_last: Option<usize>,
    /// `kindle`: the Kindle the add form adds a paper book to, where the folder holds several.
    pub kindle: Option<String>,
    /// `cover`: the add form's picture; `staged`, the one the head's editor shows in the hero's
    /// place; `off`, the editor taking a paper book's cover off.
    pub cover: Option<Cover>,
    pub staged: Option<Cover>,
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
    /// `scroll`: the page column's scroll handle, a block's top reckoned from its content's top.
    pub scroll: ScrollHandle,
    /// `window`: the view drawing the page, drawn again where a spacer is laid out in view.
    pub window: Option<EntityId>,
    /// `made`: what [`Blocks::kept`] keeps, by its name.
    made: RefCell<HashMap<&'static str, Rc<dyn Any>>>,
    /// `holding`: the block whose last build drew the field holding the keys, never a spacer.
    holding: Cell<Option<Block>>,
    /// `page` and `at`: the page the frame before drew, by its link, the column's width and the
    /// window's height and its record's address, and the column's scroll offset then.
    page: Option<(String, [f32; 2], usize)>,
    at: f32,
}

impl Blocks {
    /// `kept`: what `make` reckons, made once for the frames that scroll the page and kept under
    /// `name` while they last.
    pub fn kept<T: 'static>(&self, name: &'static str, make: impl FnOnce() -> T) -> Rc<T> {
        let held = self.made.borrow().get(name).cloned();
        if let Some(held) = held.and_then(|held| held.downcast::<T>().ok()) {
            return held;
        }
        let made = Rc::new(make());
        self.made.borrow_mut().insert(name, made.clone());
        made
    }

    /// `spacer`: the height `block` was last laid out at, where it stood further than half the
    /// column's height from the stretch in view; `None` builds it, as it does the block holding
    /// the keys.
    pub fn spacer(&self, block: Block) -> Option<f32> {
        if self.holding.get() == Some(block) {
            return None;
        }
        let (from, to) = self.seen?;
        let (top, height) = *self.laid.borrow().get(&block)?;
        let reach = (to - from) / 2.;
        (top + height < from - reach || top > to + reach).then_some(height)
    }

    /// `built` notes whether `block`, built, drew the field holding the keys.
    pub fn built(&self, block: Block, holds: bool) {
        if holds {
            self.holding.set(Some(block));
        } else if self.holding.get() == Some(block) {
            self.holding.set(None);
        }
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

    /// `frame` sets [`Blocks::seen`] for a frame of `page`: where the frame before drew `page` and
    /// the column has scrolled since, the column in view; else `None`, every block's place laid
    /// afresh and nothing kept.
    pub fn frame(&mut self, page: (String, [f32; 2], usize)) {
        let at = f32::from(self.scroll.offset().y);
        let scrolled = self.page.as_ref() == Some(&page) && self.at != at;
        self.seen = scrolled.then(|| {
            let gone = (-at).clamp(0., f32::from(self.scroll.max_offset().y));
            (gone, gone + f32::from(self.scroll.bounds().size.height))
        });
        if !scrolled {
            self.laid.borrow_mut().clear();
            self.made.borrow_mut().clear();
        }
        self.page = Some(page);
        self.at = at;
    }
}

impl Held {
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
