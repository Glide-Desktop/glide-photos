use std::collections::HashSet;
use std::path::PathBuf;

use glide_sdk::{Item, Shell};
use iced::Task;

use super::tasks::later;
use super::{App, Message};
use crate::i18n::Key;
use crate::library;
use crate::trash::{self, Trashed};

impl App {
    pub(super) fn refresh_trash() -> Task<Message> {
        later(trash::list, Message::TrashList)
    }

    fn forget_paths(&mut self, gone: &[PathBuf]) {
        let listed: Option<(Vec<PathBuf>, usize)> = self
            .viewer
            .as_ref()
            .map(|viewer| (viewer.list.iter().map(|&i| self.photos[i].path.clone()).collect(), viewer.at));
        let removed: HashSet<&PathBuf> = gone.iter().collect();
        self.photos.retain(|photo| !removed.contains(&photo.path));
        self.revision += 1;
        for path in gone {
            self.selected.remove(path);
            self.drop_thumb(path);
        }
        let Some((paths, at)) = listed else {
            return;
        };
        let kept_before = paths[..at.min(paths.len())].iter().filter(|path| !removed.contains(path)).count();
        let index = library::index_by_path(&self.photos);
        let list: Vec<usize> = paths
            .iter()
            .filter(|path| !removed.contains(path))
            .filter_map(|path| index.get(path.as_path()).copied())
            .collect();
        if list.is_empty() {
            self.viewer = None;
        } else if let Some(viewer) = self.viewer.as_mut() {
            viewer.at = kept_before.min(list.len() - 1);
            viewer.list = list;
        }
    }

    pub(super) fn move_to_trash(paths: Vec<PathBuf>, shell: &mut Shell<Message>) -> Task<Message> {
        shell.close_menu();
        let count = paths.len();
        later(
            move || paths.iter().filter_map(|path| trash::put(path).ok()).collect::<Vec<_>>(),
            move |done| Message::Trashed(done, count),
        )
    }

    pub(super) fn trashed(&mut self, done: Vec<Trashed>, asked: usize, shell: &mut Shell<Message>) -> Task<Message> {
        if done.len() < asked {
            shell.toast(self.t(Key::TrashFailed));
        }
        if !done.is_empty() {
            let gone: Vec<PathBuf> = done.iter().map(|item| item.original.clone()).collect();
            self.forget_paths(&gone);
            let text = self.t(Key::Trashed).replace("{n}", &done.len().to_string());
            shell.toast_with(text, self.t(Key::Undo), Message::UndoTrash(done));
            self.selecting = false;
            let load = if self.viewer.is_some() { self.load_current() } else { Task::none() };
            return Task::batch([load, Self::refresh_trash()]);
        }
        Task::none()
    }

    pub(super) fn undo_trash(items: Vec<Trashed>) -> Task<Message> {
        later(
            move || {
                for item in &items {
                    let _ = trash::restore(item);
                }
            },
            |()| Message::Rescan,
        )
    }

    pub(super) fn trash_menu(&self, item: Trashed, shell: &mut Shell<Message>) {
        shell.context_menu(vec![
            Item::action(self.t(Key::Restore), Message::Restore(item.clone())),
            Item::separator(),
            Item::action(self.t(Key::DeleteForever), Message::Purge(item)).danger(),
        ]);
    }

    pub(super) fn restore(item: Trashed) -> Task<Message> {
        later(
            move || trash::restore(&item).is_ok(),
            |restored| {
                if restored { Message::Rescan } else { Message::Ignore }
            },
        )
    }

    pub(super) fn purge(items: Vec<Trashed>) -> Task<Message> {
        later(
            move || {
                let done = items.into_iter().filter(|item| trash::purge(item).is_ok());
                let mut gone: Vec<PathBuf> = done.map(|item| item.original).collect();
                let left = trash::list();
                gone.retain(|path| !path.exists() && left.iter().all(|item| &item.original != path));
                gone
            },
            Message::Purged,
        )
    }

    pub(super) fn purged(&mut self, gone: &[PathBuf]) -> Task<Message> {
        for path in gone {
            self.prefs.forget(path);
        }
        let save = if gone.is_empty() { Task::none() } else { self.save_prefs() };
        Task::batch([save, Self::refresh_trash()])
    }
}
