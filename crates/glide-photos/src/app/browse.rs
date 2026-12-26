use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use glide_sdk::{Item, Shell};
use iced::Task;

use super::cards::card_walk;
use super::tasks::later;
use super::{App, Message};
use crate::i18n::{self, Key};
use crate::library::{self, Filter as Chip, Smart};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Library,
    Favourites,
    Albums,
    Album(usize),
    Smart(Smart),
    Folder(PathBuf),
    Card(PathBuf),
    Trash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scale {
    Years,
    Months,
    All,
}

pub const ZOOM_SIDES: [f32; 6] = [88.0, 112.0, 140.0, 176.0, 220.0, 280.0];
pub const ZOOM_IN_FROM: f32 = 0.9;
pub const ZOOM_OUT_FROM: f32 = 1.1;

pub type Listing = ((u64, Place, Chip, String, library::Date, u64), Rc<[usize]>);

pub struct Section {
    pub number: usize,
    pub group: library::Group,
    pub above: f32,
    pub rows: Range<usize>,
}

#[must_use]
pub fn rows_between(rows: usize, side: f32, low: f32, high: f32) -> Range<usize> {
    let step = side + crate::view::GAP;
    let first = ((low / step).floor().max(0.0) as usize).min(rows);
    let last = ((high / step).ceil().max(0.0) as usize).clamp(first, rows);
    first..last
}

#[must_use]
pub fn cells(rows: &Range<usize>, columns: usize, count: usize) -> Range<usize> {
    (rows.start * columns).min(count)..(rows.end * columns).min(count)
}

impl App {
    #[must_use]
    pub fn base(&self) -> Vec<usize> {
        let now = self.now;
        let all = 0..self.photos.len();
        let library = |i: &usize| !self.photos[*i].from_card;
        match &self.place {
            Place::Library | Place::Albums | Place::Trash => all.filter(library).collect(),
            Place::Favourites => all.filter(|&i| self.prefs.is_favourite(&self.photos[i].path)).collect(),
            Place::Album(index) => self.prefs.albums.get(*index).map_or_else(Vec::new, |album| {
                let members: HashSet<&PathBuf> = album.photos.iter().collect();
                all.filter(|&i| members.contains(&self.photos[i].path)).collect()
            }),
            Place::Smart(smart) => all.filter(library).filter(|&i| smart.holds(&self.photos[i], now)).collect(),
            Place::Folder(root) => all.filter(|&i| self.photos[i].path.starts_with(root)).collect(),
            Place::Card(dcim) => all.filter(|&i| self.photos[i].path.starts_with(dcim)).collect(),
        }
    }

    #[must_use]
    pub fn shown(&self) -> Rc<[usize]> {
        let key = (self.revision, self.place.clone(), self.chip, self.query.clone(), self.today, self.now);
        if let Some((known, shown)) = &*self.listing.borrow()
            && *known == key
        {
            return shown.clone();
        }
        let base = self.base();
        let filtered: Vec<usize> = base
            .into_iter()
            .filter(|&i| {
                let photo = &self.photos[i];
                match self.chip {
                    Chip::Everything => true,
                    Chip::Favourites => self.prefs.is_favourite(&photo.path),
                    Chip::Kind(smart) => smart.holds(photo, self.now),
                    Chip::ThisYear => photo.date.year == self.today.year,
                }
            })
            .collect();
        let captions = |path: &Path| self.prefs.captions.get(path).cloned();
        let shown: Rc<[usize]> = library::search(&self.photos, &filtered, &self.query, &captions).into();
        *self.listing.borrow_mut() = Some((key, shown.clone()));
        shown
    }

    #[must_use]
    pub fn groups(&self) -> Vec<library::Group> {
        let shown = self.shown();
        if self.searching() {
            vec![library::Group { date: library::Date::default(), items: shown.to_vec() }]
        } else {
            library::by_day(&self.photos, &shown)
        }
    }

    fn span(&self, total: f32, margin: f32) -> (f32, f32) {
        let page = self.window.size.height;
        let top = self.scroll.min(total - page).max(0.0);
        (top - margin, top + page + margin)
    }

    #[must_use]
    pub fn sections(&self, margin: f32) -> (Vec<Section>, f32) {
        let (columns, side) = self.grid();
        let head = if self.searching() { 0.0 } else { crate::view::GROUP_HEAD };
        let groups = self.groups();
        let height = |group: &library::Group| {
            crate::view::group_height(group.items.len(), columns, side) - crate::view::GROUP_HEAD + head
        };
        let (low, high) = self.span(groups.iter().map(height).sum(), margin);
        let (mut y, mut above) = (0.0, 0.0);
        let mut sections = Vec::new();
        for (number, group) in groups.into_iter().enumerate() {
            let top = y;
            y += height(&group);
            if y < low || top > high {
                above += y - top;
                continue;
            }
            let rows = group.items.len().div_ceil(columns);
            let rows = rows_between(rows, side, low - top - head, high - top - head);
            sections.push(Section { number, group, above: std::mem::take(&mut above), rows });
        }
        (sections, above)
    }

    #[must_use]
    pub fn trash_rows(&self, margin: f32) -> Range<usize> {
        let (columns, side) = self.grid();
        let rows = self.trash.len().div_ceil(columns);
        let (low, high) = self.span(rows as f32 * (side + crate::view::GAP), margin);
        rows_between(rows, side, low, high)
    }

    #[must_use]
    pub fn album_photos(&self) -> Vec<Vec<&PathBuf>> {
        let library: HashSet<&PathBuf> = self.photos.iter().map(|photo| &photo.path).collect();
        self.prefs
            .albums
            .iter()
            .map(|album| album.photos.iter().filter(|path| library.contains(path)).collect())
            .collect()
    }

    pub(super) fn pictures_in_view(&self, margin: f32) -> Vec<PathBuf> {
        let path = |index: usize| self.photos[index].path.clone();
        let film: Vec<PathBuf> = self.viewer.iter().flat_map(|viewer| viewer.film().map(|(_, i)| path(i))).collect();
        if self.viewer.is_some() && self.morph.is_none() {
            return film;
        }
        let (columns, _) = self.grid();
        let mut paths = film;
        if self.place == Place::Trash {
            let cells = cells(&self.trash_rows(margin), columns, self.trash.len());
            paths.extend(self.trash[cells].iter().map(|item| item.file.clone()));
        } else if self.place == Place::Albums {
            paths.extend(self.album_photos().into_iter().flat_map(|photos| photos.into_iter().take(4).cloned()));
        } else if self.searching() || self.scale == Scale::All {
            for Section { group, rows, .. } in self.sections(margin).0 {
                let cells = cells(&rows, columns, group.items.len());
                paths.extend(group.items[cells].iter().map(|&i| path(i)));
            }
        } else {
            let month = |i: usize| self.photos[i].date.month * u32::from(self.scale == Scale::Months);
            let period = |i: usize| (self.photos[i].date.year, month(i));
            let shown = self.shown();
            let first = |at: &usize| *at == 0 || period(shown[*at - 1]) != period(shown[*at]);
            paths.extend((0..shown.len()).filter(first).map(|at| path(shown[at])));
        }
        paths
    }

    #[must_use]
    pub fn searching(&self) -> bool {
        !self.query.trim().is_empty() || self.chip != Chip::Everything
    }

    #[must_use]
    pub fn content_width(&self) -> f32 {
        (self.window.size.width - crate::view::SIDEBAR - 1.0 - 2.0 * glide_sdk::theme::SP5).max(200.0)
    }

    #[must_use]
    pub fn grid(&self) -> (usize, f32) {
        let width = self.content_width();
        let target = ZOOM_SIDES[self.prefs.zoom.min(ZOOM_SIDES.len() - 1)];
        let columns = ((width + crate::view::GAP) / (target + crate::view::GAP)).floor().max(1.0) as usize;
        let side = ((width - crate::view::GAP * (columns as f32 - 1.0)) / columns as f32).floor();
        (columns, side)
    }

    fn targets(&self, index: usize) -> Vec<PathBuf> {
        let path = self.photos[index].path.clone();
        if self.selecting && self.selected.contains(&path) {
            self.selected.iter().cloned().collect()
        } else {
            vec![path]
        }
    }

    pub(super) fn change_scale(&mut self, scale: Scale) {
        let depth = |scale: Scale| match scale {
            Scale::Years => 0,
            Scale::Months => 1,
            Scale::All => 2,
        };
        if scale != self.scale {
            let start = if depth(scale) > depth(self.scale) { ZOOM_IN_FROM } else { ZOOM_OUT_FROM };
            self.scale_change = (self.scale_change.0 + 1, start);
        }
        self.scale = scale;
        self.scroll = 0.0;
    }

    pub(super) fn tile_menu(&self, index: usize) -> Vec<Item<Message>> {
        let targets = self.targets(index);
        let photo = &self.photos[index];
        let favourite = targets.iter().all(|path| self.prefs.is_favourite(path));
        let mut items = Vec::new();
        if targets.len() > 1 {
            items.push(Item::heading(i18n::photos(self.lang, targets.len())));
        }
        items.push(Item::action(self.t(Key::Open), Message::Open(index)));
        items.push(Item::action(self.t(Key::AddToAlbum), Message::AlbumMenu(targets.clone())));
        items.push(Item::action(
            self.t(if favourite { Key::UnmarkFavourite } else { Key::MarkFavourite }),
            Message::Favourite(targets.clone(), !favourite),
        ));
        if let Place::Album(album) = self.place {
            items.push(Item::action(self.t(Key::RemoveFromAlbum), Message::RemoveFromAlbum(album, targets.clone())));
        }
        items.push(Item::separator());
        items.push(Item::action(self.t(Key::RotateLeft), Message::Rotate(targets.clone(), 3)).shortcut("Ctrl+["));
        items.push(Item::action(self.t(Key::Export), Message::Export(targets.clone())).shortcut("Ctrl+E"));
        items.push(Item::action(self.t(Key::ShowInFiles), Message::Reveal(photo.path.clone())));
        items.push(Item::separator());
        items.push(Item::action(self.t(Key::MoveToTrash), Message::Trash(targets)).danger().shortcut("Delete"));
        items
    }

    pub(super) fn go(&mut self, place: Place) -> Task<Message> {
        self.place = place;
        self.scroll = 0.0;
        self.selecting = false;
        self.selected.clear();
        if self.place == Place::Trash {
            return Self::refresh_trash();
        }
        if let Place::Card(dcim) = &self.place {
            let dcim = dcim.clone();
            let offset = library::utc_offset();
            return later(
                move || {
                    let mut found = Vec::new();
                    card_walk(&dcim, offset, &mut found);
                    found
                },
                Message::CardScanned,
            );
        }
        Task::none()
    }

    pub(super) fn select_day(&mut self, group: usize) {
        let shown = self.shown();
        if let Some(day) = library::by_day(&self.photos, &shown).get(group) {
            let paths: Vec<PathBuf> = day.items.iter().map(|&i| self.photos[i].path.clone()).collect();
            let all = paths.iter().all(|path| self.selected.contains(path));
            for path in paths {
                if all {
                    self.selected.remove(&path);
                } else {
                    self.selected.insert(path);
                }
            }
            self.selecting = true;
        }
    }

    pub(super) fn press_tile(&mut self, index: usize, shell: &Shell<Message>) -> Task<Message> {
        if self.selecting || self.modifiers.control() || self.modifiers.shift() {
            self.selecting = true;
            let shown = self.shown();
            let here = shown.iter().position(|&i| i == index);
            if self.modifiers.shift()
                && let (Some(anchor), Some(here)) =
                    (self.anchor.as_ref().and_then(|a| shown.iter().position(|&i| &self.photos[i].path == a)), here)
            {
                let (low, high) = (anchor.min(here), anchor.max(here));
                for &i in &shown[low..=high] {
                    self.selected.insert(self.photos[i].path.clone());
                }
            } else {
                let path = self.photos[index].path.clone();
                self.anchor = Some(path.clone());
                if !self.selected.remove(&path) {
                    self.selected.insert(path);
                }
            }
        } else {
            let from = self.tile_rect(index, Some(shell.pointer()));
            let task = self.open(index);
            self.start_opening(index, from);
            return task;
        }
        Task::none()
    }

    pub(super) fn open_period(&mut self, year: i32, month: Option<u32>) -> Task<Message> {
        let shown = self.shown();
        let target = shown.iter().position(|&i| {
            let date = self.photos[i].date;
            date.year == year && month.is_none_or(|m| date.month == m)
        });
        self.change_scale(if month.is_some() || self.scale == Scale::Months { Scale::All } else { Scale::Months });
        if let (Some(position), Scale::All) = (target, self.scale) {
            let (columns, side) = self.grid();
            let mut top = 0.0;
            for group in library::by_day(&self.photos, &shown) {
                if group.items.iter().any(|&i| i == shown[position]) {
                    break;
                }
                top += crate::view::group_height(group.items.len(), columns, side);
            }
            self.scroll = top;
            return iced::widget::operation::scroll_to(
                crate::view::GRID_ID,
                iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: top },
            );
        }
        Task::none()
    }
}
