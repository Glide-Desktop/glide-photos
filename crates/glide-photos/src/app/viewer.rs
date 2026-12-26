use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use glide_sdk::window::{Action, Frame};
use glide_sdk::{Item, Shell};
use iced::Task;
use iced::widget::image::Handle;
use image::{Rgba32FImage, RgbaImage};

use super::tasks::later;
use super::{App, Message, ViewerEvent, writable};
use crate::formats::{self, Camera, Failure, Family, Note, Request};
use crate::i18n::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    Checks,
    White,
    Dark,
}

pub const SLIDE: Duration = Duration::from_secs(4);
pub const IDLE_CHROME: Duration = Duration::from_secs(2);
const VIEW_SIDE: u32 = 4096;
const VECTOR_DENSITY: f32 = 2.0;

#[derive(Debug, Default)]
pub struct Decodes {
    newest: AtomicU64,
    turns: [Mutex<()>; 2],
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub path: PathBuf,
    pub handle: Handle,
    pub frames: Vec<(Handle, u32)>,
    pub size: (u32, u32),
    pub pages: u32,
    pub note: Option<Note>,
    pub hdr: Option<Arc<Rgba32FImage>>,
    pub camera: Camera,
    pub transparent: bool,
}

#[allow(clippy::struct_excessive_bools)] // Independent viewer toggles, each driven by its own message
pub struct Viewer {
    pub list: Vec<usize>,
    pub at: usize,
    pub loaded: Option<Loaded>,
    pub failure: Option<Failure>,
    pub frame: usize,
    pub playing: bool,
    pub page: u32,
    pub exposure: f32,
    pub toning: bool,
    pub density: f32,
    pub zoom: Option<f32>,
    pub info: bool,
    pub chrome: bool,
    pub moved: Instant,
    pub pointer: iced::Point,
    pub slideshow: bool,
    pub backdrop: Backdrop,
    pub generation: u64,
    pub step: i8,
}

impl Viewer {
    #[must_use]
    pub fn current(&self) -> Option<usize> {
        self.list.get(self.at).copied()
    }

    pub fn film(&self) -> impl Iterator<Item = (usize, usize)> {
        self.list.iter().copied().enumerate().skip(self.at.saturating_sub(12)).take(25)
    }
}

#[must_use]
pub fn loaded_from(path: PathBuf, decoded: formats::Decoded) -> Loaded {
    let camera = formats::exif(&path).map(|exif| formats::camera(&exif)).unwrap_or_default();
    let transparent = decoded.image.pixels().step_by(97).any(|pixel| pixel.0[3] < 250);
    let rgba = |image: RgbaImage| Handle::from_rgba(image.width(), image.height(), image.into_raw());
    let frames = decoded.frames.into_iter().map(|frame| (rgba(frame.image), frame.delay_ms)).collect();
    Loaded {
        handle: rgba(decoded.image),
        frames,
        size: decoded.size,
        pages: decoded.pages,
        note: decoded.note,
        hdr: decoded.hdr.map(Arc::new),
        camera,
        transparent,
        path,
    }
}

impl App {
    pub(super) fn open(&mut self, index: usize) -> Task<Message> {
        let shown = self.shown();
        match shown.iter().position(|&i| i == index) {
            Some(at) => self.open_list(shown.to_vec(), at),
            None => self.open_list(vec![index], 0),
        }
    }

    pub(super) fn open_list(&mut self, list: Vec<usize>, at: usize) -> Task<Message> {
        self.viewer = Some(Viewer {
            list,
            at,
            loaded: None,
            failure: None,
            frame: 0,
            playing: true,
            page: 0,
            exposure: 0.0,
            toning: false,
            density: VECTOR_DENSITY,
            zoom: None,
            info: false,
            chrome: true,
            moved: Instant::now(),
            pointer: iced::Point::ORIGIN,
            slideshow: false,
            backdrop: Backdrop::Checks,
            generation: 0,
            step: 0,
        });
        self.load_current()
    }

    pub(super) fn load_current(&mut self) -> Task<Message> {
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.failure = None;
            viewer.frame = 0;
            viewer.zoom = None;
            viewer.density = VECTOR_DENSITY;
        }
        self.decode_current()
    }

    fn decode_current(&mut self) -> Task<Message> {
        self.generation += 1;
        let generation = self.generation;
        let Some(viewer) = self.viewer.as_mut() else {
            return Task::none();
        };
        viewer.generation = generation;
        let Some(index) = viewer.current() else {
            return Task::none();
        };
        let photo = self.photos[index].clone();
        let (page, density) = (viewer.page, viewer.density);
        let decodes = self.decodes.clone();
        decodes.newest.store(generation, Ordering::Relaxed);
        later(
            move || {
                let stale = || decodes.newest.load(Ordering::Relaxed) != generation;
                let turn = &decodes.turns[(generation % 2) as usize];
                let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
                if stale() {
                    return None;
                }
                let request = Request {
                    path: &photo.path,
                    format: photo.format,
                    max_side: Some(VIEW_SIDE),
                    page,
                    animate: true,
                    density: Some(density),
                    stop: &stale,
                };
                Some(formats::decode(&request).map(|decoded| Box::new(loaded_from(photo.path.clone(), decoded))))
            },
            move |result| result.map_or(Message::Ignore, |result| Message::Decoded(generation, result)),
        )
    }

    fn sharpen(&mut self) -> Task<Message> {
        let Some(viewer) = self.viewer.as_mut() else {
            return Task::none();
        };
        let vector = viewer.current().is_some_and(|index| self.photos[index].format.family == Family::Vector);
        let (Some(loaded), Some(zoom), true) = (&viewer.loaded, viewer.zoom, vector) else {
            return Task::none();
        };
        let most = VIEW_SIDE as f32 / loaded.size.0.max(loaded.size.1).max(1) as f32;
        let needed = (zoom * VECTOR_DENSITY).min(most);
        if viewer.density >= needed {
            return Task::none();
        }
        while viewer.density < needed {
            viewer.density *= 2.0;
        }
        self.decode_current()
    }

    fn viewer_menu(&self) -> Vec<Item<Message>> {
        let Some(viewer) = &self.viewer else {
            return Vec::new();
        };
        let Some(index) = viewer.current() else {
            return Vec::new();
        };
        let path = self.photos[index].path.clone();
        let rotate = writable(&self.photos[index]);
        vec![
            Item::action(self.t(Key::RotateLeft), Message::Rotate(vec![path.clone()], 3))
                .shortcut("Ctrl+[")
                .enabled(rotate),
            Item::action(self.t(Key::RotateRight), Message::Rotate(vec![path.clone()], 1))
                .shortcut("Ctrl+]")
                .enabled(rotate),
            Item::action(
                self.t(if viewer.slideshow { Key::StopSlideshow } else { Key::Slideshow }),
                Message::Viewer(ViewerEvent::Slideshow),
            )
            .shortcut("F5"),
            Item::separator(),
            Item::action(self.t(Key::AddToAlbum), Message::AlbumMenu(vec![path.clone()])),
            Item::action(self.t(Key::ShowInFiles), Message::Reveal(path.clone())),
            Item::action(self.t(Key::Copy), Message::Viewer(ViewerEvent::Copy)).shortcut("Ctrl+C"),
            Item::separator(),
            Item::action(self.t(Key::MoveToTrash), Message::Trash(vec![path])).danger().shortcut("Delete"),
        ]
    }

    pub(super) fn decoded(&mut self, generation: u64, result: Result<Box<Loaded>, Failure>) -> Task<Message> {
        if let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.generation == generation) {
            viewer.toning = false;
            match result {
                Ok(loaded) => {
                    if loaded.pages > 1 {
                        viewer.page = viewer.page.min(loaded.pages - 1);
                    }
                    viewer.exposure = 0.0;
                    viewer.loaded = Some(*loaded);
                    return self.sharpen();
                }
                Err(failure) => {
                    viewer.loaded = None;
                    viewer.failure = Some(failure);
                }
            }
        }
        Task::none()
    }

    fn tone(&mut self) -> Task<Message> {
        let Some(viewer) = self.viewer.as_mut().filter(|viewer| !viewer.toning) else {
            return Task::none();
        };
        let Some(hdr) = viewer.loaded.as_ref().and_then(|loaded| loaded.hdr.clone()) else {
            return Task::none();
        };
        viewer.toning = true;
        let exposure = viewer.exposure;
        later(
            move || {
                let mapped = formats::tone_map(&hdr, exposure);
                (Handle::from_rgba(mapped.width(), mapped.height(), mapped.into_raw()), hdr)
            },
            move |(handle, hdr)| Message::Exposed(hdr, exposure, handle),
        )
    }

    pub(super) fn exposed(&mut self, hdr: &Arc<Rgba32FImage>, exposure: f32, handle: Handle) -> Task<Message> {
        let Some(viewer) = self.viewer.as_mut() else {
            return Task::none();
        };
        let shows = |loaded: &&mut Loaded| loaded.hdr.as_ref().is_some_and(|shown| Arc::ptr_eq(shown, hdr));
        let Some(loaded) = viewer.loaded.as_mut().filter(shows) else {
            return Task::none();
        };
        loaded.handle = handle;
        viewer.toning = false;
        if viewer.exposure == exposure { Task::none() } else { self.tone() }
    }

    pub(super) fn set_caption(&mut self, text: String) -> Task<Message> {
        if let Some(index) = self.viewer.as_ref().and_then(Viewer::current) {
            let path = self.photos[index].path.clone();
            if text.trim().is_empty() {
                self.prefs.captions.remove(&path);
            } else {
                self.prefs.captions.insert(path, text);
            }
            return self.save_prefs();
        }
        Task::none()
    }

    #[allow(clippy::too_many_lines)] // One arm per viewer event; each is short
    pub(super) fn viewer_event(&mut self, event: ViewerEvent, shell: &mut Shell<Message>) -> Task<Message> {
        let Some(viewer) = self.viewer.as_mut() else {
            return Task::none();
        };
        let by_itself = match event {
            ViewerEvent::NextFrame => viewer.playing,
            ViewerEvent::Moved => viewer.pointer == shell.pointer(),
            _ => false,
        };
        if !by_itself {
            viewer.pointer = shell.pointer();
            viewer.moved = Instant::now();
            if !viewer.slideshow {
                viewer.chrome = true;
            }
        }
        match event {
            ViewerEvent::Moved => {}
            ViewerEvent::Back => {
                if viewer.slideshow && self.window.frame == Frame::Fullscreen {
                    shell.window_action(Action::ToggleFullscreen);
                }
                if self.morph.as_ref().is_some_and(|morph| !morph.opening) {
                    return Task::none();
                }
                return self.close_viewer();
            }
            ViewerEvent::Step(delta) => {
                let len = viewer.list.len() as isize;
                let next = viewer.at as isize + delta;
                let next = if viewer.slideshow { next.rem_euclid(len.max(1)) } else { next.clamp(0, len - 1) };
                if next as usize != viewer.at {
                    viewer.step = delta.signum() as i8;
                    viewer.at = next as usize;
                    viewer.page = 0;
                    return self.load_current();
                }
            }
            ViewerEvent::Jump(at) => {
                if at != viewer.at && at < viewer.list.len() {
                    viewer.step = if at > viewer.at { 1 } else { -1 };
                    viewer.at = at;
                    viewer.page = 0;
                    return self.load_current();
                }
            }
            ViewerEvent::ToggleInfo => viewer.info = !viewer.info,
            ViewerEvent::ZoomIn | ViewerEvent::ZoomOut => {
                let fit = self.fit_scale();
                if let Some(viewer) = self.viewer.as_mut() {
                    let now = viewer.zoom.unwrap_or(fit);
                    let next = if matches!(event, ViewerEvent::ZoomIn) { now * 1.25 } else { now / 1.25 };
                    viewer.zoom = Some(next.clamp(0.05, 8.0));
                }
                return self.sharpen();
            }
            ViewerEvent::Fit => viewer.zoom = None,
            ViewerEvent::Fullscreen => shell.window_action(Action::ToggleFullscreen),
            ViewerEvent::Slideshow => {
                shell.close_menu();
                viewer.slideshow = !viewer.slideshow;
                viewer.chrome = !viewer.slideshow;
                let fullscreen = self.window.frame == Frame::Fullscreen;
                if viewer.slideshow != fullscreen {
                    shell.window_action(Action::ToggleFullscreen);
                }
            }
            ViewerEvent::TogglePlay => viewer.playing = !viewer.playing,
            ViewerEvent::NextFrame => {
                if let Some(loaded) = &viewer.loaded
                    && !loaded.frames.is_empty()
                {
                    viewer.frame = (viewer.frame + 1) % loaded.frames.len();
                }
            }
            ViewerEvent::Page(page) => {
                if viewer.loaded.as_ref().is_some_and(|loaded| page < loaded.pages) && page != viewer.page {
                    viewer.page = page;
                    return self.load_current();
                }
            }
            ViewerEvent::Exposure(exposure) => {
                if viewer.exposure != exposure {
                    viewer.exposure = exposure;
                    return self.tone();
                }
            }
            ViewerEvent::Backdrop(backdrop) => viewer.backdrop = backdrop,
            ViewerEvent::More => shell.context_menu(self.viewer_menu()),
            ViewerEvent::Copy => {
                shell.close_menu();
                if let Some(index) = viewer.current() {
                    return iced::clipboard::write(self.photos[index].path.to_string_lossy().into_owned());
                }
            }
            ViewerEvent::Edit => {
                if viewer.loaded.is_some() {
                    return self.open_editor();
                }
            }
        }
        Task::none()
    }

    #[must_use]
    pub fn stage(&self) -> (f32, f32) {
        let viewer = self.viewer.as_ref();
        let chrome = viewer.is_none_or(|viewer| !viewer.slideshow);
        let info = viewer.is_some_and(|viewer| viewer.info);
        let width = self.window.size.width - if info { glide_sdk::widget::INSPECTOR_WIDTH + 1.0 } else { 0.0 };
        let height = self.window.size.height - if chrome { crate::view::HEADER + crate::view::FILMSTRIP } else { 0.0 };
        (width.max(100.0), height.max(100.0))
    }

    #[must_use]
    pub fn fit_scale(&self) -> f32 {
        let Some(loaded) = self.viewer.as_ref().and_then(|viewer| viewer.loaded.as_ref()) else {
            return 1.0;
        };
        let (width, height) = self.stage();
        let (w, h) = (loaded.size.0.max(1) as f32, loaded.size.1.max(1) as f32);
        ((width - 2.0 * crate::view::STAGE_MARGIN) / w).min((height - 2.0 * crate::view::STAGE_MARGIN) / h).min(1.0)
    }
}
