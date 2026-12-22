use std::collections::HashSet;
use std::path::{Path, PathBuf};

use glide_sdk::Shell;
use iced::Task;

use super::tasks::later;
use super::{App, Message};
use crate::formats;
use crate::i18n::Key;
use crate::library::{self, Card, Photo};

impl App {
    pub(super) fn poll_cards() -> Task<Message> {
        later(
            || {
                let pictures = library::user_dir("XDG_PICTURES_DIR").unwrap_or_default();
                library::camera_cards()
                    .into_iter()
                    .map(|card| {
                        let fresh = card_fresh(&card, &pictures).len();
                        (card, fresh)
                    })
                    .collect()
            },
            Message::Cards,
        )
    }

    pub(super) fn card_scanned(&mut self, found: Vec<Photo>) -> Task<Message> {
        let known: HashSet<&PathBuf> = self.photos.iter().map(|photo| &photo.path).collect();
        let fresh: Vec<Photo> = found.into_iter().filter(|photo| !known.contains(&photo.path)).collect();
        let paths: Vec<PathBuf> = fresh.iter().map(|photo| photo.path.clone()).collect();
        let mut all = std::mem::take(&mut self.photos);
        all.extend(fresh);
        self.replace_photos(all);
        self.want_thumbs(paths)
    }

    pub(super) fn copy_card(&mut self, card: Card, shell: &mut Shell<Message>) -> Task<Message> {
        self.copying = true;
        shell.toast(self.t(Key::Copying));
        later(
            move || {
                let pictures = library::user_dir("XDG_PICTURES_DIR").unwrap_or_default();
                let target = pictures.join(&card.label);
                let _ = std::fs::create_dir_all(&target);
                card_fresh(&card, &pictures)
                    .iter()
                    .filter(|path| path.file_name().is_some_and(|name| std::fs::copy(path, target.join(name)).is_ok()))
                    .count()
            },
            Message::CardCopied,
        )
    }
}

pub(super) fn card_walk(dir: &Path, offset: i64, out: &mut Vec<Photo>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            card_walk(&path, offset, out);
        } else if let Some(photo) = library::read_photo(&path, offset) {
            out.push(photo);
        }
    }
}

#[must_use]
pub fn card_fresh(card: &Card, pictures: &Path) -> Vec<PathBuf> {
    let target = pictures.join(&card.label);
    let mut found = Vec::new();
    let mut stack = vec![card.dcim.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if formats::of(&path).is_some() && path.file_name().is_some_and(|name| !target.join(name).exists()) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

pub(super) fn mount_device(mount: &Path) -> Option<String> {
    let mounts = std::fs::read_to_string("/proc/self/mounts").ok()?;
    mounts.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let device = parts.next()?;
        let point = parts.next()?.replace("\\040", " ");
        (Path::new(&point) == mount).then(|| device.to_string())
    })
}
