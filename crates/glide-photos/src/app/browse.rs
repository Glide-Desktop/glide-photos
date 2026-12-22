use std::collections::HashSet;
use std::path::{Path, PathBuf};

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

impl App {
    #[must_use]
    pub fn base(&self) -> Vec<usize> {
        let now = self.now;
        let all = 0..self.photos.len();
        match &self.place {
            Place::Library | Place::Albums | Place::Trash => all.collect(),
            Place::Favourites => all.filter(|&i| self.prefs.is_favourite(&self.photos[i].path)).collect(),
            Place::Album(index) => self.prefs.albums.get(*index).map_or_else(Vec::new, |album| {
                let members: HashSet<&PathBuf> = album.photos.iter().collect();
                all.filter(|&i| members.contains(&self.photos[i].path)).collect()
            }),
            Place::Smart(smart) => all.filter(|&i| smart.holds(&self.photos[i], now)).collect(),
            Place::Folder(root) => all.filter(|&i| self.photos[i].path.starts_with(root)).collect(),
            Place::Card(dcim) => all.filter(|&i| self.photos[i].path.starts_with(dcim)).collect(),
        }
    }

    #[must_use]
    pub fn shown(&self) -> Vec<usize> {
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
        library::search(&self.photos, &filtered, &self.query, &captions)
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
                && let (Some(anchor), Some(here)) = (self.anchor.and_then(|a| shown.iter().position(|&i| i == a)), here)
            {
                let (low, high) = (anchor.min(here), anchor.max(here));
                for &i in &shown[low..=high] {
                    self.selected.insert(self.photos[i].path.clone());
                }
            } else {
                let path = self.photos[index].path.clone();
                if !self.selected.remove(&path) {
                    self.selected.insert(path);
                }
                self.anchor = Some(index);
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
