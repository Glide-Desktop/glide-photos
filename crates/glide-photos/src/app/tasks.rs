use std::collections::HashSet;
use std::path::{Path, PathBuf};

use iced::Task;
use iced::widget::image::Handle;

use super::{App, Message};
use crate::formats;
use crate::prefs;
use crate::thumbs::{self, Thumb};

const THUMB_WORKERS: usize = 3;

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

impl App {
    pub(super) fn save_prefs(&self) -> Task<Message> {
        let prefs = self.prefs.clone();
        later(
            move || {
                if let Some(path) = prefs::path()
                    && let Err(error) = prefs::save_to(&path, &prefs)
                {
                    tracing::warn!("photos: could not save preferences: {error}");
                }
            },
            |()| Message::SavedPrefs,
        )
    }

    fn pump(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        while self.working < THUMB_WORKERS
            && let Some(path) = self.queue.pop_front()
        {
            if self.thumbs.contains_key(&path) {
                continue;
            }
            let Some(format) = formats::of(&path) else {
                continue;
            };
            self.working += 1;
            let done = path.clone();
            tasks.push(later(move || thumbs::make(&path, format), move |thumb| Message::Thumb(done.clone(), thumb)));
        }
        Task::batch(tasks)
    }

    pub(super) fn want_thumbs(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> Task<Message> {
        let mut queued: HashSet<PathBuf> = self.queue.iter().cloned().collect();
        for path in paths {
            if !self.thumbs.contains_key(&path) && queued.insert(path.clone()) {
                self.queue.push_back(path);
            }
        }
        self.pump()
    }

    #[must_use]
    pub fn thumb(&self, path: &Path) -> Option<Handle> {
        self.thumbs.get(path).cloned().flatten()
    }

    pub(super) fn thumb_ready(&mut self, path: PathBuf, thumb: Thumb) -> Task<Message> {
        self.working = self.working.saturating_sub(1);
        let handle = match thumb {
            Thumb::Ready(file) => Some(Handle::from_path(file)),
            Thumb::Failed => None,
        };
        self.thumbs.insert(path, handle);
        self.pump()
    }
}
