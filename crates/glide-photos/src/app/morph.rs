use std::time::{Duration, Instant};

use iced::Task;
use iced::widget::image::Handle;

use super::{App, Message, Place, Scale};
use crate::library;

#[derive(Debug, Clone)]
pub struct Morph {
    pub from: iced::Rectangle,
    pub to: iced::Rectangle,
    pub started: Instant,
    pub length: Duration,
    pub opening: bool,
    pub handle: Option<Handle>,
}

impl Morph {
    #[must_use]
    pub fn progress(&self, now: Instant) -> f32 {
        if self.length.is_zero() {
            return 1.0;
        }
        (now.saturating_duration_since(self.started).as_secs_f32() / self.length.as_secs_f32()).clamp(0.0, 1.0)
    }

    #[must_use]
    pub fn rect(&self, progress: f32) -> iced::Rectangle {
        let eased = glide_sdk::theme::motion::ease_out(f64::from(progress)) as f32;
        let mix = |a: f32, b: f32| a + (b - a) * eased;
        iced::Rectangle {
            x: mix(self.from.x, self.to.x),
            y: mix(self.from.y, self.to.y),
            width: mix(self.from.width, self.to.width),
            height: mix(self.from.height, self.to.height),
        }
    }

    #[must_use]
    pub fn backdrop(&self, progress: f32) -> f32 {
        let eased = glide_sdk::theme::motion::ease_io(f64::from(progress)) as f32;
        if self.opening { eased } else { 1.0 - eased }
    }
}

impl App {
    #[must_use]
    pub fn edit_rects(&self) -> Option<(iced::Rectangle, iced::Rectangle)> {
        let editor = self.editor.as_ref()?;
        let size = editor.preview.as_ref().map(|(_, size)| *size)?;
        let viewer = self.viewer.as_ref()?;
        let original = viewer.loaded.as_ref().map_or(size, |loaded| loaded.size);
        let shown = self.image_rect(original, None, viewer.info, true);
        let window = self.window.size;
        let panel = crate::editor_view::PANEL + 1.0;
        let margin = glide_sdk::theme::SP4;
        let room_w = window.width - panel - 4.0 * margin;
        let room_h = window.height - crate::view::HEADER - crate::editor_view::HINT - 2.0 * margin;
        let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
        let fit = (room_w / w).min(room_h / h);
        let (fit_w, fit_h) = ((w * fit).floor(), (h * fit).floor());
        let centre_x = (window.width - panel) / 2.0;
        let centre_y = crate::view::HEADER + margin + room_h / 2.0;
        let edited =
            iced::Rectangle { x: centre_x - fit_w / 2.0, y: centre_y - fit_h / 2.0, width: fit_w, height: fit_h };
        Some((edited, shown))
    }

    #[must_use]
    pub fn edit_enter(&self) -> Option<(iced::Vector, f32)> {
        let (edited, shown) = self.edit_rects()?;
        let offset = shown.center() - edited.center();
        Some((offset, shown.width / edited.width.max(1.0)))
    }

    fn grid_origin(&self) -> iced::Point {
        self.grid_bounds
            .map_or(iced::Point::new(crate::view::SIDEBAR + 1.0, crate::view::HEADER), |bounds| bounds.position())
    }

    #[must_use]
    pub fn tile_rect(&self, index: usize, pointer: Option<iced::Point>) -> Option<iced::Rectangle> {
        let grid = self.searching() || self.scale == Scale::All;
        if !grid || matches!(self.place, Place::Albums | Place::Trash) {
            return None;
        }
        let shown = self.shown();
        let (columns, side) = self.grid();
        let grouped = !self.searching();
        let groups = if grouped {
            library::by_day(&self.photos, &shown)
        } else {
            vec![library::Group { date: library::Date::default(), items: shown }]
        };
        let head = if grouped { crate::view::GROUP_HEAD } else { 0.0 };
        let step = side + crate::view::GAP;
        let origin = self.grid_origin();
        let mut top = 0.0;
        for group in &groups {
            let Some(position) = group.items.iter().position(|&i| i == index) else {
                top += crate::view::group_height(group.items.len(), columns, side) - (crate::view::GROUP_HEAD - head);
                continue;
            };
            let (row, column) = (position / columns, position % columns);
            let mut rect = iced::Rectangle {
                x: origin.x + glide_sdk::theme::SP5 + column as f32 * step,
                y: origin.y + top + head + row as f32 * step - self.scroll,
                width: side,
                height: side,
            };
            if let Some(point) = pointer.filter(|point| point.y < rect.y || point.y > rect.y + side) {
                rect.y = point.y - side / 2.0;
            }
            return Some(rect);
        }
        None
    }

    #[must_use]
    pub fn image_rect(&self, size: (u32, u32), zoom: Option<f32>, info: bool, chrome: bool) -> iced::Rectangle {
        let width = self.window.size.width - if info { glide_sdk::widget::INSPECTOR_WIDTH + 1.0 } else { 0.0 };
        let (top, height) = if chrome {
            (crate::view::HEADER, self.window.size.height - crate::view::HEADER - crate::view::FILMSTRIP)
        } else {
            (0.0, self.window.size.height)
        };
        let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
        let margin = 2.0 * crate::view::STAGE_MARGIN;
        let fit_height = if self.viewer.as_ref().is_some_and(|viewer| viewer.slideshow) {
            self.window.size.height
        } else {
            self.window.size.height - crate::view::HEADER - crate::view::FILMSTRIP
        };
        let fit = ((width - margin) / w).min((fit_height - margin) / h).min(1.0);
        let scale = zoom.unwrap_or(fit);
        let (shown_w, shown_h) = (w * scale, h * scale);
        iced::Rectangle {
            x: ((width - shown_w) / 2.0).max(0.0),
            y: top + ((height - shown_h) / 2.0).max(0.0),
            width: shown_w.min(width),
            height: shown_h.min(height),
        }
    }

    pub(super) fn start_opening(&mut self, index: usize, from: Option<iced::Rectangle>) {
        let length = glide_sdk::theme::motion::t4();
        let Some(from) = from.filter(|_| !length.is_zero()) else {
            return;
        };
        let photo = &self.photos[index];
        let size = photo.dims.unwrap_or((3, 2));
        let to = self.image_rect(size, None, false, true);
        self.morph =
            Some(Morph { from, to, started: Instant::now(), length, opening: true, handle: self.thumb(&photo.path) });
    }

    pub(super) fn close_viewer(&mut self) -> Task<Message> {
        let length = glide_sdk::theme::motion::t4();
        let Some(viewer) = self.viewer.as_ref() else {
            return Task::none();
        };
        let Some(index) = viewer.current() else {
            self.viewer = None;
            return Task::none();
        };
        if length.is_zero() {
            self.viewer = None;
            return Task::none();
        }
        let chrome = viewer.chrome || viewer.info;
        let (size, handle) = viewer.loaded.as_ref().map_or_else(
            || (self.photos[index].dims.unwrap_or((3, 2)), self.thumb(&self.photos[index].path)),
            |loaded| {
                let frame = loaded.frames.get(viewer.frame).map_or_else(|| loaded.handle.clone(), |(f, _)| f.clone());
                (loaded.size, Some(frame))
            },
        );
        let from = self.image_rect(size, viewer.zoom, viewer.info, chrome);
        let mut scroll = Task::none();
        let origin = self.grid_origin();
        if let Some(rect) = self.tile_rect(index, None) {
            let bottom = origin.y + self.viewport;
            if rect.y < origin.y || rect.y + rect.height > bottom {
                let target = (self.scroll + rect.y - origin.y - (self.viewport - rect.height) / 2.0).max(0.0);
                self.scroll = target;
                scroll = iced::widget::operation::scroll_to(
                    crate::view::GRID_ID,
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: target },
                );
            }
        }
        let to = self.tile_rect(index, None).unwrap_or_else(|| {
            let shrink = 0.9;
            iced::Rectangle {
                x: from.x + from.width * (1.0 - shrink) / 2.0,
                y: from.y + from.height * (1.0 - shrink) / 2.0,
                width: from.width * shrink,
                height: from.height * shrink,
            }
        });
        self.morph = Some(Morph { from, to, started: Instant::now(), length, opening: false, handle });
        scroll
    }

    pub(super) fn advance_morph(&mut self, now: Instant) {
        if let Some(morph) = &self.morph
            && morph.progress(now) >= 1.0
        {
            let closing = !morph.opening;
            self.morph = None;
            if closing {
                self.viewer = None;
            }
        }
    }
}
