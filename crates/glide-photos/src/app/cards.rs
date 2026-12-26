use std::collections::HashSet;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

use glide_sdk::Shell;
use iced::Task;
use iced::futures::channel::mpsc::{UnboundedReceiver, unbounded};

use super::tasks::later;
use super::{App, Message, Place};
use crate::formats;
use crate::i18n::Key;
use crate::library::{self, Card, Photo};

const MOUNT_SETTLE: Duration = Duration::from_millis(300);

pub(super) fn mount_changes() -> UnboundedReceiver<()> {
    let (sender, receiver) = unbounded();
    let spawned = std::thread::Builder::new().name("glide-photos-mounts".into()).spawn(move || {
        let Ok(table) = std::fs::File::open("/proc/self/mountinfo") else {
            return;
        };
        loop {
            let mut watch = libc::pollfd { fd: table.as_raw_fd(), events: libc::POLLPRI, revents: 0 };
            // SAFETY: `watch` is one valid pollfd for the whole call, and `table` keeps its descriptor open.
            if unsafe { libc::poll(&raw mut watch, 1, -1) } < 0 {
                if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return;
            }
            std::thread::sleep(MOUNT_SETTLE);
            if sender.unbounded_send(()).is_err() {
                return;
            }
        }
    });
    if let Err(error) = spawned {
        tracing::warn!("photos: could not watch for camera cards: {error}");
    }
    receiver
}

impl App {
    pub(super) fn poll_cards(&mut self) -> Task<Message> {
        self.card_poll += 1;
        let poll = self.card_poll;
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
            move |cards| Message::Cards(poll, cards),
        )
    }

    pub(super) fn cards_found(&mut self, poll: u64, cards: Vec<(Card, usize)>) -> Task<Message> {
        if poll != self.card_poll {
            return Task::none();
        }
        self.cards = cards;
        let mounted = |path: &Path| self.cards.iter().any(|(card, _)| path.starts_with(&card.dcim));
        let left = matches!(&self.place, Place::Card(dcim) if !mounted(dcim));
        if self.photos.iter().any(|photo| photo.from_card && !mounted(&photo.path)) {
            let kept = |photo: &&Photo| !photo.from_card || mounted(&photo.path);
            let photos = self.photos.iter().filter(kept).cloned().collect();
            self.replace_photos(photos);
        }
        if left { self.go(Place::Library) } else { Task::none() }
    }

    pub(super) fn card_scanned(&mut self, found: Vec<Photo>) {
        let known: HashSet<&PathBuf> = self.photos.iter().map(|photo| &photo.path).collect();
        let fresh = found.into_iter().filter(|photo| !known.contains(&photo.path));
        let fresh = fresh.map(|photo| Photo { from_card: true, ..photo });
        let photos = self.photos.iter().cloned().chain(fresh).collect();
        self.replace_photos(photos);
    }

    pub(super) fn copy_card(&mut self, card: Card, shell: &mut Shell<Message>) -> Task<Message> {
        self.copying = true;
        shell.toast(self.t(Key::Copying));
        later(
            move || {
                let pictures = library::user_dir("XDG_PICTURES_DIR").unwrap_or_default();
                let target = pictures.join(&card.label);
                let _ = std::fs::create_dir_all(&target);
                let fresh = card_fresh(&card, &pictures);
                let done = fresh.iter().filter(|path| import(path, &target).is_ok()).count();
                (done, fresh.len())
            },
            |(done, asked)| Message::CardCopied(done, asked),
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

/// `IMG_1.JPG`, `IMG_1 2.JPG`, `IMG_1 3.JPG`… in `target`: cards reuse names across their folders.
fn slots(path: &Path, target: &Path) -> impl Iterator<Item = PathBuf> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let extension = path.extension().map(|ext| format!(".{}", ext.to_string_lossy())).unwrap_or_default();
    let first = target.join(path.file_name().unwrap_or_default());
    let target = target.to_path_buf();
    std::iter::once(first).chain((2..).map(move |n| target.join(format!("{stem} {n}{extension}"))))
}

fn imported(path: &Path, target: &Path) -> bool {
    slots(path, target).take_while(|slot| slot.exists()).any(|slot| same_photo(path, &slot))
}

fn same_photo(card: &Path, copy: &Path) -> bool {
    let (Ok(a), Ok(b)) = (card.metadata(), copy.metadata()) else {
        return false;
    };
    if a.len() == b.len() && (a.modified().ok() == b.modified().ok() || same_start(card, copy)) {
        return true;
    }
    // A copy edited since the import still has the moment it was taken.
    let taken = |path| {
        let exif = formats::exif(path)?;
        Some(exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)?.display_value().to_string())
    };
    taken(card).is_some_and(|moment| taken(copy) == Some(moment))
}

/// shortcut: compares the first 64 KiB, because cards are checked often; compare whole files if two photos of one
/// size and one start ever differ later on.
fn same_start(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let start = |path| {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?.take(64 << 10).read_to_end(&mut bytes)?;
        std::io::Result::Ok(bytes)
    };
    matches!((start(a), start(b)), (Ok(a), Ok(b)) if a == b)
}

fn import(path: &Path, target: &Path) -> Result<(), String> {
    let slot = slots(path, target).find(|slot| !slot.exists()).ok_or("no free name")?;
    crate::edit::replace_file(&slot, |writer| {
        let mut source = std::fs::File::open(path).map_err(|e| e.to_string())?;
        std::io::copy(&mut source, writer).map_err(|e| e.to_string())?;
        if let Ok(modified) = source.metadata().and_then(|meta| meta.modified()) {
            std::io::Write::flush(writer).map_err(|e| e.to_string())?;
            let _ = writer.get_ref().set_modified(modified);
        }
        Ok(())
    })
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
            } else if formats::of(&path).is_some() && !imported(&path, &target) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_with_one_name_are_all_imported_and_only_once() {
        let root = std::env::temp_dir().join(format!("glide-card-{}", std::process::id()));
        let (first, second, target) = (root.join("100CANON"), root.join("101CANON"), root.join("out"));
        for dir in [&first, &second, &target] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let (a, b) = (first.join("IMG_1.JPG"), second.join("IMG_1.JPG"));
        std::fs::write(&a, b"one").unwrap();
        std::fs::write(&b, b"two!").unwrap();
        import(&a, &target).unwrap();
        assert!(imported(&a, &target) && !imported(&b, &target));
        import(&b, &target).unwrap();
        assert!(imported(&a, &target) && imported(&b, &target));
        assert_eq!(std::fs::read(target.join("IMG_1.JPG")).unwrap(), b"one");
        assert_eq!(std::fs::read(target.join("IMG_1 2.JPG")).unwrap(), b"two!");
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 2, "nothing partial is left");
        std::fs::write(target.join("IMG_1.JPG"), b"on").unwrap();
        assert!(!imported(&a, &target), "a cut-off copy does not count");
        let _ = std::fs::remove_dir_all(&root);
    }
}
