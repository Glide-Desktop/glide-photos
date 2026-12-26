use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use iced::Task;
use iced::widget::image::Handle;

use super::{App, Message};
use crate::formats::{self, Format};
use crate::prefs::{self, Unsaved};
use crate::thumbs::{self, Thumb};

const THUMB_WORKERS: usize = 3;
const THUMB_BATCH: usize = 16;
const THUMB_TURN: Duration = Duration::from_millis(60);
const SAVE_DELAY: Duration = Duration::from_millis(400);

fn make_thumbs(batch: Vec<(PathBuf, Format)>) -> Vec<(PathBuf, Option<Thumb>)> {
    let started = Instant::now();
    let make = |(number, (path, format)): (usize, (PathBuf, Format))| {
        let thumb = (number == 0 || started.elapsed() < THUMB_TURN)
            .then(|| std::panic::catch_unwind(|| thumbs::make(&path, format)).unwrap_or(Thumb::Failed));
        (path, thumb)
    };
    batch.into_iter().enumerate().map(make).collect()
}

async fn work<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sender, receiver) = iced::futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new().name("glide-photos-work".into()).spawn(move || {
        let _ = sender.send(job());
    });
    drop(spawned);
    receiver.await.ok()
}

pub(super) fn later<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static, done: impl Fn(T) -> Message + Send + 'static,
) -> Task<Message> {
    Task::perform(work(job), move |result| result.map_or(Message::Ignore, &done))
}

pub(super) fn write_prefs(unsaved: &Unsaved) {
    if let Some(path) = prefs::path()
        && let Err(error) = unsaved.write(&path)
    {
        tracing::warn!("photos: could not save preferences: {error}");
    }
}

impl App {
    pub(super) fn save_prefs(&mut self) -> Task<Message> {
        self.revision += 1;
        if !self.unsaved.put(self.prefs.clone()) {
            return Task::none();
        }
        let unsaved = self.unsaved.clone();
        later(
            move || {
                std::thread::sleep(SAVE_DELAY);
                write_prefs(&unsaved);
            },
            |()| Message::SavedPrefs,
        )
    }

    pub(super) fn load_thumbs(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for margin in [0.0, self.window.size.height] {
            let idle = THUMB_WORKERS.saturating_sub(self.thumb_jobs);
            if idle == 0 {
                break;
            }
            let mut seen = HashSet::new();
            let missing: Vec<(PathBuf, Format)> = self
                .pictures_in_view(margin)
                .into_iter()
                .filter(|path| !self.thumbs.contains_key(path) && !self.working.contains_key(path))
                .filter(|path| seen.insert(path.clone()))
                .filter_map(|path| formats::of(&path).map(|format| (path, format)))
                .collect();
            let size = missing.len().div_ceil(idle).clamp(1, THUMB_BATCH);
            for batch in missing.chunks(size).take(idle).map(<[_]>::to_vec) {
                self.working.extend(batch.iter().map(|(path, _)| (path.clone(), true)));
                self.thumb_jobs += 1;
                tasks.push(later(move || make_thumbs(batch), Message::Thumbs));
            }
        }
        Task::batch(tasks)
    }

    pub(super) fn drop_thumb(&mut self, path: &Path) {
        self.thumbs.remove(path);
        if let Some(wanted) = self.working.get_mut(path) {
            *wanted = false;
        }
    }

    #[must_use]
    pub fn thumb(&self, path: &Path) -> Option<Handle> {
        self.thumbs.get(path).cloned().flatten()
    }

    pub(super) fn thumbs_ready(&mut self, batch: Vec<(PathBuf, Option<Thumb>)>) {
        self.thumb_jobs = self.thumb_jobs.saturating_sub(1);
        for (path, thumb) in batch {
            if self.working.remove(&path) == Some(true)
                && let Some(thumb) = thumb
            {
                let handle = match thumb {
                    Thumb::Ready(file) => Some(Handle::from_path(file)),
                    Thumb::Failed => None,
                };
                self.thumbs.insert(path, handle);
            }
        }
    }
}
