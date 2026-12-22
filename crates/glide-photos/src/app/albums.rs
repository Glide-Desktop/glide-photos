use std::path::PathBuf;

use glide_sdk::{Item, Shell};
use iced::Task;

use super::{App, Message, Place};
use crate::i18n::Key;
use crate::prefs::Album;

#[derive(Debug, Clone)]
pub enum Modal {
    NewAlbum { name: String, adding: Vec<PathBuf> },
}

impl App {
    #[must_use]
    pub fn album_name(&self, index: usize) -> &str {
        self.prefs.albums.get(index).map_or("", |album| album.name.as_str())
    }

    pub(super) fn album_menu(&self, paths: &[PathBuf]) -> Vec<Item<Message>> {
        let mut items: Vec<Item<Message>> = self
            .prefs
            .albums
            .iter()
            .enumerate()
            .map(|(index, album)| Item::action(album.name.clone(), Message::AddTo(index, paths.to_vec())))
            .collect();
        if !items.is_empty() {
            items.push(Item::separator());
        }
        items.push(Item::action(self.t(Key::NewAlbumDots), Message::AskNewAlbum(paths.to_vec())));
        items
    }

    pub(super) fn add_to_album(
        &mut self, album: usize, paths: &[PathBuf], shell: &mut Shell<Message>,
    ) -> Task<Message> {
        self.prefs.add_to_album(album, paths);
        shell.close_menu();
        shell.toast(self.t(Key::AddedToAlbum).replace("{a}", self.album_name(album)));
        self.selecting = false;
        self.selected.clear();
        self.save_prefs()
    }

    pub(super) fn create_album(&mut self, shell: &mut Shell<Message>) -> Task<Message> {
        if let Some(Modal::NewAlbum { name, adding }) = self.modal.take() {
            let name = name.trim().to_string();
            if name.is_empty() {
                self.modal = Some(Modal::NewAlbum { name, adding });
                return Task::none();
            }
            self.prefs.albums.push(Album { name, photos: Vec::new() });
            let index = self.prefs.albums.len() - 1;
            if !adding.is_empty() {
                self.prefs.add_to_album(index, &adding);
                shell.toast(self.t(Key::AddedToAlbum).replace("{a}", self.album_name(index)));
                self.selecting = false;
                self.selected.clear();
            }
            return self.save_prefs();
        }
        Task::none()
    }

    pub(super) fn delete_album(&mut self, index: usize, shell: &mut Shell<Message>) -> Task<Message> {
        shell.close_menu();
        if index < self.prefs.albums.len() {
            self.prefs.albums.remove(index);
            if matches!(self.place, Place::Album(_)) {
                self.place = Place::Albums;
            }
            return self.save_prefs();
        }
        Task::none()
    }

    pub(super) fn remove_from_album(
        &mut self, index: usize, paths: &[PathBuf], shell: &mut Shell<Message>,
    ) -> Task<Message> {
        shell.close_menu();
        if let Some(album) = self.prefs.albums.get_mut(index) {
            album.photos.retain(|path| !paths.contains(path));
            return self.save_prefs();
        }
        Task::none()
    }
}
