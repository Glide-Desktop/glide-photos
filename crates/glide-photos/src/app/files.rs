use std::collections::HashSet;
use std::path::{Path, PathBuf};

use glide_sdk::{Item, Shell};
use iced::Task;

use super::tasks::later;
use super::{App, Message, Place, unix_now};
use crate::edit::{self, Edit, Output};
use crate::formats::{self, Family};
use crate::i18n::Key;
use crate::library::{self, Photo};

#[must_use]
pub fn writable(photo: &Photo) -> bool {
    photo.format.family == Family::Raster
        && !photo.animated()
        && !photo.paged()
        && matches!(photo.format.name, "JPEG" | "PNG" | "WebP")
}

impl App {
    pub fn rescan(&self) -> Task<Message> {
        let roots = self.prefs.roots();
        Task::batch([later(move || library::scan(&roots), Message::Scanned), Self::refresh_trash(), Self::poll_cards()])
    }

    pub(super) fn replace_photos(&mut self, mut photos: Vec<Photo>) {
        let viewing: Option<(Vec<PathBuf>, usize)> = self
            .viewer
            .as_ref()
            .map(|viewer| (viewer.list.iter().map(|&i| self.photos[i].path.clone()).collect(), viewer.at));
        let editing = self.editor.as_ref().map(|editor| self.photos[editor.photo].path.clone());
        if let Some((paths, _)) = &viewing {
            let found: HashSet<&PathBuf> = photos.iter().map(|photo| &photo.path).collect();
            let kept: Vec<Photo> = paths
                .iter()
                .filter(|path| !found.contains(path))
                .filter_map(|path| self.photos.iter().find(|photo| &photo.path == path && path.is_file()).cloned())
                .collect();
            photos.extend(kept);
        }
        library::sort(&mut photos);
        self.photos = photos;
        let index = library::index_by_path(&self.photos);
        if let Some((paths, at)) = viewing {
            let current = paths.get(at).cloned();
            let list: Vec<usize> = paths.iter().filter_map(|path| index.get(path.as_path()).copied()).collect();
            if list.is_empty() {
                self.viewer = None;
            } else if let Some(viewer) = self.viewer.as_mut() {
                let here = current.and_then(|path| index.get(path.as_path()).copied());
                viewer.at = here.and_then(|index| list.iter().position(|&i| i == index)).unwrap_or(0);
                viewer.list = list;
            }
        }
        if let Some(path) = editing {
            match index.get(path.as_path()).copied() {
                Some(index) => {
                    if let Some(editor) = self.editor.as_mut() {
                        editor.photo = index;
                    }
                }
                None => self.editor = None,
            }
        }
    }

    pub(super) fn scanned(&mut self, photos: Vec<Photo>) -> Task<Message> {
        self.replace_photos(photos);
        self.scanned = true;
        self.now = unix_now();
        self.today = library::today();
        let paths: Vec<PathBuf> = self.photos.iter().map(|photo| photo.path.clone()).collect();
        self.want_thumbs(paths)
    }

    pub(super) fn rotate(&self, paths: &[PathBuf], turns: u8, shell: &mut Shell<Message>) -> Task<Message> {
        shell.close_menu();
        let writable: Vec<PathBuf> = paths
            .iter()
            .filter(|path| self.photos.iter().any(|photo| &photo.path == *path && writable(photo)))
            .cloned()
            .collect();
        let asked = paths.len();
        later(
            move || {
                let mut done = 0;
                for path in &writable {
                    let Some(output) = Output::of(path) else { continue };
                    let Ok(image) = image::open(path) else { continue };
                    let image = formats::oriented(image, formats::orientation(path)).into_rgba8();
                    let turned = edit::geometry(&image, &Edit { turns: turns % 4, ..Edit::default() });
                    if edit::write(&turned, path, output).is_ok() {
                        done += 1;
                    }
                }
                done
            },
            move |done| Message::Rotated(done, asked),
        )
    }

    fn choose_folder(
        &self, title: &str, folder: Option<PathBuf>,
        done: impl Fn(Option<glide_sdk::chooser::Chosen>) -> Message + Send + 'static,
    ) -> Task<Message> {
        let ask = glide_sdk::chooser::Ask {
            purpose: glide_sdk::chooser::Purpose::Folder,
            title: title.into(),
            accept: self.t(Key::ChooseFolder).into(),
            name: None,
            folder,
        };
        let receiver = glide_sdk::chooser::spawn(ask);
        Task::perform(async move { receiver.await.ok() }, done)
    }

    pub(super) fn export(&self, paths: Vec<PathBuf>, shell: &mut Shell<Message>) -> Task<Message> {
        shell.close_menu();
        self.choose_folder(self.t(Key::ExportTitle), None, move |chosen| {
            chosen.map_or(Message::Ignore, |chosen| Message::ExportTo(paths.clone(), chosen))
        })
    }

    pub(super) fn export_to(paths: Vec<PathBuf>, folders: Vec<PathBuf>) -> Task<Message> {
        if let Some(folder) = folders.into_iter().next() {
            return later(
                move || {
                    paths
                        .iter()
                        .filter(|path| {
                            path.file_name().is_some_and(|name| std::fs::copy(path, unique(&folder.join(name))).is_ok())
                        })
                        .count()
                },
                Message::Exported,
            );
        }
        Task::none()
    }

    pub(super) fn add_folder(&self) -> Task<Message> {
        self.choose_folder(self.t(Key::AddFolder).trim_end_matches('…'), glide_config::home(), |chosen| {
            chosen.map_or(Message::Ignore, Message::FolderChosen)
        })
    }

    pub(super) fn folders_chosen(&mut self, folders: Vec<PathBuf>) -> Task<Message> {
        if self.prefs.folders.is_empty() {
            self.prefs.folders = self.prefs.roots();
        }
        for folder in folders {
            if !self.prefs.folders.contains(&folder) {
                self.prefs.folders.push(folder);
            }
        }
        Task::batch([self.save_prefs(), self.rescan()])
    }

    pub(super) fn use_pictures(&mut self) -> Task<Message> {
        if let Some(pictures) = library::user_dir("XDG_PICTURES_DIR") {
            let _ = std::fs::create_dir_all(&pictures);
            if !self.prefs.folders.contains(&pictures) {
                self.prefs.folders.push(pictures);
            }
        }
        Task::batch([self.save_prefs(), self.rescan()])
    }

    pub(super) fn remove_folder(&mut self, folder: PathBuf, shell: &mut Shell<Message>) -> Task<Message> {
        shell.close_menu();
        if self.prefs.folders.is_empty() {
            self.prefs.folders = self.prefs.roots();
        }
        self.prefs.folders.retain(|known| known != &folder);
        if self.place == Place::Folder(folder) {
            self.place = Place::Library;
        }
        Task::batch([self.save_prefs(), self.rescan()])
    }

    pub(super) fn folder_menu(&self, folder: PathBuf, shell: &mut Shell<Message>) {
        shell.context_menu(vec![
            Item::action(self.t(Key::ShowInFiles), Message::Reveal(folder.clone())),
            Item::action(self.t(Key::RemoveFolder), Message::RemoveFolder(folder)).danger(),
        ]);
    }

    pub fn reopened(&mut self, args: &[String]) -> Task<Message> {
        let Some(path) = args.iter().map(PathBuf::from).find(|path| path.is_file()) else {
            return Task::none();
        };
        let path = std::path::absolute(&path).unwrap_or(path);
        if let Some(index) = self.photos.iter().position(|photo| photo.path == path) {
            return self.open(index);
        }
        let Some(photo) = library::read_photo(&path, library::utc_offset()) else {
            return Task::none();
        };
        self.photos.push(photo);
        let index = self.photos.len() - 1;
        let task = self.open(index);
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.list = vec![index];
            viewer.at = 0;
        }
        task
    }
}

#[must_use]
pub fn unique(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path.file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    let ext = path.extension().map(|ext| format!(".{}", ext.to_string_lossy())).unwrap_or_default();
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    (2..100_000)
        .map(|n| dir.join(format!("{stem} {n}{ext}")))
        .find(|candidate| !candidate.exists())
        .unwrap_or_else(|| path.to_path_buf())
}
