mod albums;
mod browse;
mod cards;
mod editor;
mod files;
mod keys;
mod menus;
mod messages;
mod morph;
mod removal;
mod tasks;
#[cfg(test)]
mod tests;
mod viewer;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glide_sdk::window::Window;
use glide_sdk::{Dialog, Item, Lang, Menu, Paint, Shell, Tone};
use iced::widget::image::Handle;
use iced::{Subscription, Task, keyboard};

use crate::i18n::Key;
use crate::library::{self, Card, Filter as Chip, Photo};
use crate::prefs::{self, Prefs, Unsaved};
use crate::trash::Trashed;
use cards::{mount_changes, mount_device};
use tasks::write_prefs;

pub use albums::Modal;
pub use browse::{Listing, Place, Scale, Section, ZOOM_IN_FROM, ZOOM_OUT_FROM, ZOOM_SIDES, cells, rows_between};
pub use cards::card_fresh;
pub use editor::{Editor, SaveForm, Tool};
pub use files::{unique, writable};
pub use messages::{EditorEvent, Message, Render, Source, ViewerEvent};
pub use morph::Morph;
pub use viewer::{Backdrop, Decodes, IDLE_CHROME, Loaded, SLIDE, Viewer, loaded_from};

const TICK: Duration = Duration::from_millis(200);

#[allow(clippy::struct_excessive_bools)] // Independent pieces of window state, each driven by its own message
pub struct App {
    pub lang: Lang,
    pub paint: Paint,
    pub window: Window,
    pub prefs: Prefs,
    pub unsaved: Unsaved,
    pub pictures: Vec<PathBuf>,
    pub photos: Vec<Photo>,
    pub revision: u64,
    pub listing: RefCell<Option<Listing>>,
    pub scanned: bool,
    pub thumbs: HashMap<PathBuf, Option<Handle>>,
    pub working: HashMap<PathBuf, bool>,
    pub thumb_jobs: usize,
    pub place: Place,
    pub scale: Scale,
    pub query: String,
    pub chip: Chip,
    pub scroll: f32,
    pub viewport: f32,
    pub selecting: bool,
    pub selected: BTreeSet<PathBuf>,
    pub anchor: Option<PathBuf>,
    pub modifiers: keyboard::Modifiers,
    pub trash: Vec<Trashed>,
    pub cards: Vec<(Card, usize)>,
    pub card_poll: u64,
    pub copying: bool,
    pub viewer: Option<Viewer>,
    pub editor: Option<Editor>,
    pub modal: Option<Modal>,
    pub generation: u64,
    pub decodes: Arc<Decodes>,
    pub today: library::Date,
    pub now: u64,
    pub grid_bounds: Option<iced::Rectangle>,
    pub morph: Option<Morph>,
    pub scale_change: (u64, f32),
    pub edit_exit: Option<(Instant, iced::Vector, f32)>,
}

#[must_use]
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

impl App {
    #[must_use]
    pub fn new(shell: &Shell<Message>) -> Self {
        Self {
            lang: shell.lang(),
            paint: *shell.paint(),
            window: *shell.window(),
            prefs: prefs::load(),
            unsaved: Unsaved::default(),
            pictures: library::user_dir("XDG_PICTURES_DIR").into_iter().collect(),
            photos: Vec::new(),
            revision: 0,
            listing: RefCell::new(None),
            scanned: false,
            thumbs: HashMap::new(),
            working: HashMap::new(),
            thumb_jobs: 0,
            place: Place::Library,
            scale: Scale::All,
            query: String::new(),
            chip: Chip::Everything,
            scroll: 0.0,
            viewport: 600.0,
            selecting: false,
            selected: BTreeSet::new(),
            anchor: None,
            modifiers: keyboard::Modifiers::default(),
            trash: Vec::new(),
            cards: Vec::new(),
            card_poll: 0,
            copying: false,
            viewer: None,
            editor: None,
            modal: None,
            generation: 0,
            decodes: Arc::default(),
            today: library::today(),
            now: unix_now(),
            grid_bounds: None,
            morph: None,
            scale_change: (0, 1.0),
            edit_exit: None,
        }
    }

    #[must_use]
    pub fn t(&self, key: Key) -> &'static str {
        key.text(self.lang)
    }

    fn toast_template(shell: &mut Shell<Message>, template: &str, n: usize) {
        shell.toast(template.replace("{n}", &n.to_string()));
    }

    pub fn update(&mut self, message: Message, shell: &mut Shell<Message>) -> Task<Message> {
        self.follow_date();
        let task = self.handle(message, shell);
        Task::batch([task, self.load_thumbs()])
    }

    #[allow(clippy::too_many_lines)] // One arm per message; each is short
    fn handle(&mut self, message: Message, shell: &mut Shell<Message>) -> Task<Message> {
        match message {
            Message::Window(action) => shell.window_action(action),
            Message::Close => self.close(shell),
            Message::Scanned(photos) => self.scanned(photos),
            Message::CardScanned(found) => self.card_scanned(found),
            Message::Thumbs(batch) => self.thumbs_ready(batch),
            Message::Go(place) => return self.go(place),
            Message::Scale(scale) => self.change_scale(scale),
            Message::Query(query) => {
                self.query = query;
                self.scroll = 0.0;
            }
            Message::ClearQuery => {
                self.query.clear();
                self.chip = Chip::Everything;
            }
            Message::Chip(chip) => self.chip = chip,
            Message::Zoom(level) => {
                self.prefs.zoom = level.min(ZOOM_SIDES.len() - 1);
                return self.save_prefs();
            }
            Message::Scrolled(bounds, offset) => {
                self.scroll = offset;
                self.viewport = bounds.height;
                self.grid_bounds = Some(bounds);
            }
            Message::Frame(now) => self.advance_morph(now),
            Message::StartSelect => self.selecting = true,
            Message::EndSelect => {
                self.selecting = false;
                self.selected.clear();
            }
            Message::SelectAll => {
                self.selecting = true;
                self.selected = self.shown().iter().map(|&i| self.photos[i].path.clone()).collect();
            }
            Message::SelectDay(group) => self.select_day(group),
            Message::Tile(index) => return self.press_tile(index, shell),
            Message::TileMenu(index) => shell.context_menu(self.tile_menu(index)),
            Message::Open(index) => {
                shell.close_menu();
                return self.open(index);
            }
            Message::PeriodPressed(year, month) => return self.open_period(year, month),
            Message::Favourite(paths, on) => {
                for path in &paths {
                    self.prefs.set_favourite(path, on);
                }
                shell.close_menu();
                return self.save_prefs();
            }
            Message::AlbumMenu(paths) => shell.context_menu(self.album_menu(&paths)),
            Message::AddTo(album, paths) => return self.add_to_album(album, &paths, shell),
            Message::AskNewAlbum(adding) => {
                shell.close_menu();
                self.modal = Some(Modal::NewAlbum { name: String::new(), adding });
                return iced::widget::operation::focus(crate::view::ALBUM_FIELD);
            }
            Message::AlbumName(text) => {
                if let Some(Modal::NewAlbum { name, .. }) = self.modal.as_mut() {
                    *name = text;
                }
            }
            Message::CreateAlbum => return self.create_album(shell),
            Message::CancelModal => self.modal = None,
            Message::DeleteAlbumAsk(index) => {
                shell.context_menu(vec![Item::action(self.t(Key::DeleteAlbum), Message::DeleteAlbum(index)).danger()]);
            }
            Message::DeleteAlbum(index) => return self.delete_album(index, shell),
            Message::RemoveFromAlbum(index, paths) => return self.remove_from_album(index, &paths, shell),
            Message::Trash(paths) => return Self::move_to_trash(paths, shell),
            Message::Trashed(done, asked) => return self.trashed(done, asked, shell),
            Message::UndoTrash(items) => return Self::undo_trash(items),
            Message::Rescan => return self.rescan(),
            Message::TrashList(items) => self.trash = items,
            Message::TrashMenu(item) => self.trash_menu(item, shell),
            Message::Purge(item) => {
                shell.close_menu();
                return Self::purge(vec![item]);
            }
            Message::Purged(gone) => return self.purged(&gone),
            Message::Restore(item) => return Self::restore(item),
            Message::AskEmptyTrash => shell.dialog(
                Dialog::new(self.t(Key::EmptyTrashAsk), self.t(Key::EmptyTrashNote))
                    .choice(self.t(Key::DeleteForever), Tone::Danger, Message::EmptyTrash)
                    .cancel(self.t(Key::Cancel)),
            ),
            Message::EmptyTrash => return Self::purge(std::mem::take(&mut self.trash)),
            Message::Reveal(path) => {
                shell.close_menu();
                let _ = glide_sdk::system::reveal(&path, crate::APP_ID);
            }
            Message::Rotate(paths, turns) => return self.rotate(&paths, turns, shell),
            Message::Rotated(done, asked) => {
                shell.toast(self.t(if done.len() < asked { Key::RotateFailed } else { Key::Rotated }));
                for path in &done {
                    self.drop_thumb(path);
                }
                return Task::batch([self.rescan(), self.load_current()]);
            }
            Message::Export(paths) => return self.export(paths, shell),
            Message::ExportTo(paths, glide_sdk::chooser::Chosen::Paths(folders)) => {
                return Self::export_to(paths, folders);
            }
            Message::Exported(n) => Self::toast_template(shell, self.t(Key::Exported), n),
            Message::AddFolder => return self.add_folder(),
            Message::FolderChosen(glide_sdk::chooser::Chosen::Paths(folders)) => return self.folders_chosen(folders),
            Message::UsePictures => return self.use_pictures(),
            Message::RemoveFolder(folder) => return self.remove_folder(folder, shell),
            Message::FolderMenu(folder) => self.folder_menu(folder, shell),
            Message::MountsChanged => return self.poll_cards(),
            Message::Cards(poll, cards) => return self.cards_found(poll, cards),
            Message::CopyCard(card) => return self.copy_card(card, shell),
            Message::CardCopied(done, asked) => {
                self.copying = false;
                if done < asked {
                    Self::toast_template(shell, self.t(Key::CopyFailed), asked - done);
                } else {
                    Self::toast_template(shell, self.t(Key::Copied), done);
                }
                return self.rescan();
            }
            Message::DismissCard(mount) => {
                self.prefs.dismissed_cards.push(mount);
                return self.save_prefs();
            }
            Message::Eject(mount) => {
                let mut command = std::process::Command::new("udisksctl");
                command.arg("unmount").arg("-b").arg(mount_device(&mount).unwrap_or_default());
                let _ = glide_sdk::system::spawn_detached(command, crate::APP_ID);
                return self.poll_cards();
            }
            Message::SavedPrefs | Message::Ignore | Message::ExportTo(..) | Message::FolderChosen(_) => {}
            Message::Tick => self.tick(shell),
            Message::Viewer(event) => return self.viewer_event(event, shell),
            Message::Decoded(generation, result) => return self.decoded(generation, result),
            Message::Exposed(hdr, exposure, handle) => return self.exposed(&hdr, exposure, handle),
            Message::Editor(event) => return self.editor_event(event),
            Message::EditSource(generation, result) => return self.edit_source_ready(generation, result, shell),
            Message::Rendered(generation, render) => return self.rendered(generation, render),
            Message::Saved(result, replaced) => return self.saved(result, replaced, shell),
            Message::Caption(text) => return self.set_caption(text),
        }
        Task::none()
    }

    fn follow_date(&mut self) {
        let today = library::today();
        if today != self.today {
            self.today = today;
            self.now = unix_now();
        }
    }

    fn close(&self, shell: &mut Shell<Message>) {
        write_prefs(&self.unsaved);
        shell.exit();
    }

    fn tick(&mut self, shell: &Shell<Message>) {
        let now = Instant::now();
        if self.edit_exit.is_some_and(|(at, ..)| now.duration_since(at) > glide_sdk::theme::motion::t3() * 2) {
            self.edit_exit = None;
        }
        if let Some(viewer) = self.viewer.as_mut() {
            let pointer = shell.pointer();
            if pointer != viewer.pointer {
                viewer.pointer = pointer;
                viewer.moved = now;
                viewer.chrome = !viewer.slideshow;
            } else if now.duration_since(viewer.moved) >= IDLE_CHROME && self.editor.is_none() && !viewer.info {
                viewer.chrome = false;
            }
        }
    }

    #[must_use]
    pub fn ticking(&self) -> bool {
        let hides = |viewer: &Viewer| viewer.chrome && !viewer.info;
        self.edit_exit.is_some() || (self.editor.is_none() && self.viewer.as_ref().is_some_and(hides))
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![Subscription::run(mount_changes).map(|()| Message::MountsChanged)];
        if self.ticking() {
            subs.push(iced::time::every(TICK).map(|_| Message::Tick));
        }
        if self.morph.is_some() {
            subs.push(iced::window::frames().map(Message::Frame));
        }
        if let Some(viewer) = &self.viewer {
            if viewer.slideshow {
                subs.push(iced::time::every(SLIDE).map(|_| Message::Viewer(ViewerEvent::Step(1))));
            }
            if viewer.playing
                && self.editor.is_none()
                && let Some(loaded) = &viewer.loaded
                && let Some((_, delay)) = loaded.frames.get(viewer.frame)
            {
                subs.push(
                    iced::time::every(Duration::from_millis(u64::from(*delay)))
                        .map(|_| Message::Viewer(ViewerEvent::NextFrame)),
                );
            }
        }
        Subscription::batch(subs)
    }
}

impl glide_sdk::App for App {
    type Message = Message;

    const KEY_RELEASES: bool = true;

    fn new(shell: &mut Shell<Message>) -> (Self, Task<Message>) {
        let mut app = Self::new(shell);
        let task = app.rescan();
        let args: Vec<String> = std::env::args().skip(1).collect();
        let open = app.reopened(&args);
        (app, Task::batch([task, open]))
    }

    fn title(&self, _: &Shell<Message>) -> String {
        self.t(Key::AppName).to_string()
    }

    fn update(&mut self, message: Message, shell: &mut Shell<Message>) -> Task<Message> {
        Self::update(self, message, shell)
    }

    fn view<'a>(&'a self, _: &'a Shell<Message>) -> iced::Element<'a, Message> {
        crate::view::view(self)
    }

    fn subscription(&self) -> Subscription<Message> {
        Self::subscription(self)
    }

    fn menus(&self, _: &Shell<Message>) -> Vec<Menu<Message>> {
        Self::menus(self)
    }

    fn window_changed(&mut self, shell: &mut Shell<Message>) -> Task<Message> {
        self.window = *shell.window();
        self.follow_date();
        self.load_thumbs()
    }

    fn close_requested(&mut self, shell: &mut Shell<Message>) -> Task<Message> {
        self.close(shell);
        Task::none()
    }

    fn key(&mut self, event: &keyboard::Event, captured: bool, shell: &mut Shell<Message>) -> Task<Message> {
        Self::key(self, event, captured, shell)
    }

    fn paint(&self, _: &Shell<Message>) -> Paint {
        self.paint
    }

    fn look_changed(&mut self, shell: &mut Shell<Message>) -> Task<Message> {
        self.lang = shell.lang();
        self.paint = *shell.paint();
        Task::none()
    }

    fn reopened(&mut self, args: Vec<String>, _: &mut Shell<Message>) -> Task<Message> {
        let task = Self::reopened(self, &args);
        Task::batch([task, self.load_thumbs()])
    }
}
