use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use glide_sdk::Shell;
use iced::Task;
use iced::widget::image::Handle;
use image::RgbaImage;

use super::tasks::later;
use super::{App, EditorEvent, Message, Render, Source, Viewer, writable};
use crate::edit::{self, Edit, Filter, Output, Ratio};
use crate::formats::{self, Request};
use crate::i18n::Key;
use crate::library;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Adjust,
    Filters,
    Crop,
}

const EDIT_SIDE: u32 = 1600;

#[derive(Debug, Clone)]
pub struct SaveForm {
    pub replace: bool,
    pub can_replace: bool,
    pub name: String,
    pub output: Output,
}

#[allow(clippy::struct_excessive_bools)] // Independent pieces of editor state, each driven by its own message
pub struct Editor {
    pub photo: usize,
    pub source: Option<Arc<RgbaImage>>,
    pub original: Option<Handle>,
    pub edit: Edit,
    pub history: Vec<Edit>,
    pub at: usize,
    pub tool: Tool,
    pub preview: Option<(Handle, (u32, u32))>,
    pub geometry: Option<(Handle, (u32, u32))>,
    pub histogram: [[u32; edit::BINS]; 3],
    pub compare: bool,
    pub generation: u64,
    pub rendering: bool,
    pub outdated: bool,
    pub swatches: Vec<(Filter, Handle)>,
    pub saving: Option<SaveForm>,
    pub busy: bool,
}

impl Editor {
    fn commit(&mut self) {
        if self.history.get(self.at) == Some(&self.edit) {
            return;
        }
        self.history.truncate(self.at + 1);
        self.history.push(self.edit);
        self.at = self.history.len() - 1;
    }

    fn set_ratio(&mut self, ratio: Ratio) {
        self.edit.ratio = ratio;
        if let Some((_, (w, h))) = self.geometry {
            let image_ratio = w.max(1) as f32 / h.max(1) as f32;
            let original = self
                .source
                .as_ref()
                .map_or(image_ratio, |source| source.width().max(1) as f32 / source.height().max(1) as f32);
            self.edit.crop = match ratio.value(original, self.edit.portrait) {
                Some(value) => edit::Crop::fitted(value, image_ratio),
                None => edit::Crop::default(),
            };
        }
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.at > 0
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.at + 1 < self.history.len()
    }
}

impl App {
    fn leave_editor(&mut self) {
        if let Some((edited, shown)) = self.edit_rects()
            && !glide_sdk::theme::motion::t3().is_zero()
        {
            self.edit_exit =
                Some((Instant::now(), edited.center() - shown.center(), edited.width / shown.width.max(1.0)));
        }
        self.editor = None;
    }

    pub(super) fn open_editor(&mut self) -> Task<Message> {
        let Some(index) = self.viewer.as_ref().and_then(Viewer::current) else {
            return Task::none();
        };
        self.generation += 1;
        let generation = self.generation;
        let edit = Edit::default();
        self.editor = Some(Editor {
            photo: index,
            source: None,
            original: None,
            edit,
            history: vec![edit],
            at: 0,
            tool: Tool::Adjust,
            preview: None,
            geometry: None,
            histogram: [[0; edit::BINS]; 3],
            compare: false,
            generation,
            rendering: false,
            outdated: false,
            swatches: Vec::new(),
            saving: None,
            busy: true,
        });
        let photo = self.photos[index].clone();
        let page = self.viewer.as_ref().map_or(0, |viewer| viewer.page);
        later(
            move || {
                let request = Request {
                    path: &photo.path,
                    format: photo.format,
                    max_side: Some(EDIT_SIDE),
                    page,
                    animate: false,
                    density: None,
                    stop: &|| false,
                };
                let decoded = formats::decode(&request).ok()?;
                let source = Arc::new(decoded.image);
                let small = image::DynamicImage::ImageRgba8((*source).clone()).thumbnail(160, 160).into_rgba8();
                let swatches = Filter::ALL
                    .iter()
                    .map(|&filter| {
                        let image = edit::tone(&small, &Edit { filter, ..Edit::default() });
                        (filter, Handle::from_rgba(image.width(), image.height(), image.into_raw()))
                    })
                    .collect();
                Some((source, swatches))
            },
            move |result| Message::EditSource(generation, result),
        )
    }

    fn render(&mut self) -> Task<Message> {
        let Some(editor) = self.editor.as_mut() else {
            return Task::none();
        };
        let Some(source) = editor.source.clone() else {
            return Task::none();
        };
        editor.outdated = editor.rendering;
        if editor.rendering {
            return Task::none();
        }
        editor.rendering = true;
        let generation = editor.generation;
        let edit = editor.edit;
        let cropping = editor.tool == Tool::Crop;
        later(
            move || {
                let rgba = |image: RgbaImage| {
                    let size = image.dimensions();
                    (Handle::from_rgba(size.0, size.1, image.into_raw()), size)
                };
                let result = edit::apply(&source, &edit);
                let bins = edit::histogram(&result);
                let framed = cropping.then(|| {
                    let uncut = Edit { crop: edit::Crop::default(), ..edit };
                    rgba(edit::apply(&source, &uncut))
                });
                Render { preview: rgba(result), framed, bins }
            },
            move |render| Message::Rendered(generation, Box::new(render)),
        )
    }

    pub(super) fn edit_source_ready(
        &mut self, generation: u64, result: Option<Source>, shell: &mut Shell<Message>,
    ) -> Task<Message> {
        if let Some(editor) = self.editor.as_mut().filter(|editor| editor.generation == generation) {
            editor.busy = false;
            if let Some((source, swatches)) = result {
                editor.original = Some(Handle::from_rgba(source.width(), source.height(), source.as_raw().clone()));
                editor.source = Some(source);
                editor.swatches = swatches;
                return self.render();
            }
            self.editor = None;
            shell.toast(self.t(Key::CannotOpen));
        }
        Task::none()
    }

    pub(super) fn rendered(&mut self, generation: u64, render: Box<Render>) -> Task<Message> {
        if let Some(editor) = self.editor.as_mut().filter(|editor| editor.generation == generation) {
            let Render { preview, framed, bins } = *render;
            editor.preview = Some(preview);
            if framed.is_some() {
                editor.geometry = framed;
            }
            editor.histogram = bins;
            editor.rendering = false;
            if editor.outdated {
                return self.render();
            }
        }
        Task::none()
    }

    pub(super) fn saved(
        &mut self, result: Result<PathBuf, String>, replaced: bool, shell: &mut Shell<Message>,
    ) -> Task<Message> {
        if let Some(editor) = self.editor.as_mut() {
            editor.busy = false;
        }
        match result {
            Ok(path) => {
                let source = self.editor.as_ref().map(|editor| self.photos[editor.photo].clone());
                self.leave_editor();
                let key = if replaced { Key::Saved } else { Key::SavedCopy };
                shell.toast_with(self.t(key), self.t(Key::Show), Message::Reveal(path.clone()));
                self.drop_thumb(&path);
                let mut save = Task::none();
                if !replaced && let Some(source) = &source {
                    self.prefs.join_albums_of(&source.path, &path);
                    save = self.save_prefs();
                }
                let offset = library::utc_offset();
                if let Some(mut photo) = library::read_photo(&path, offset) {
                    photo.from_card = source.is_some_and(|source| source.from_card);
                    if let Some(existing) = self.photos.iter_mut().find(|known| known.path == path) {
                        *existing = photo;
                        self.revision += 1;
                    } else {
                        self.replace_photos(self.photos.iter().cloned().chain([photo]).collect());
                        if let Some(position) = self.photos.iter().position(|known| known.path == path)
                            && let Some(viewer) = self.viewer.as_mut()
                        {
                            viewer.at += 1;
                            viewer.list.insert(viewer.at, position);
                        }
                    }
                }
                return Task::batch([save, self.load_current()]);
            }
            Err(error) => shell.toast(self.t(Key::SaveFailed).replace("{e}", &error)),
        }
        Task::none()
    }

    #[allow(clippy::too_many_lines)] // One arm per editor event; each is short
    pub(super) fn editor_event(&mut self, event: EditorEvent) -> Task<Message> {
        let Some(editor) = self.editor.as_mut() else {
            return Task::none();
        };
        let before = editor.edit;
        let mut commit = true;
        match event {
            EditorEvent::Tool(tool) => editor.tool = tool,
            EditorEvent::Slider(slider, value) => {
                editor.edit.set(slider, value);
                commit = false;
            }
            EditorEvent::Release => {}
            EditorEvent::Reset(slider) => editor.edit.set(slider, 0),
            EditorEvent::Auto => {
                let Edit { filter, strength, turns, flip_h, flip_v, tilt, ratio, crop, .. } = before;
                editor.edit = Edit { filter, strength, turns, flip_h, flip_v, tilt, ratio, crop, ..Edit::auto() };
            }
            EditorEvent::ResetAll => editor.edit = Edit::default(),
            EditorEvent::Filter(filter) => editor.edit.filter = filter,
            EditorEvent::Strength(strength) => {
                editor.edit.strength = strength.clamp(0, 100);
                commit = false;
            }
            EditorEvent::Ratio(ratio) => editor.set_ratio(ratio),
            EditorEvent::Portrait(portrait) => {
                editor.edit.portrait = portrait;
                let ratio = editor.edit.ratio;
                return self.editor_event(EditorEvent::Ratio(ratio));
            }
            EditorEvent::Turn(delta) => {
                editor.edit.turns = (i16::from(editor.edit.turns) + i16::from(delta)).rem_euclid(4) as u8;
                editor.edit.crop = edit::Crop::default();
            }
            EditorEvent::FlipH => editor.edit.flip_h = !editor.edit.flip_h,
            EditorEvent::FlipV => editor.edit.flip_v = !editor.edit.flip_v,
            EditorEvent::Tilt(degrees) => {
                editor.edit.tilt = degrees.clamp(-45.0, 45.0);
                editor.edit.crop = edit::Crop::default();
                commit = false;
            }
            EditorEvent::Level => {
                editor.edit.tilt = 0.0;
                editor.edit.crop = edit::Crop::default();
            }
            EditorEvent::Crop(rect) => {
                editor.edit.crop = edit::Crop { x: rect.x, y: rect.y, w: rect.w, h: rect.h };
                return Task::none();
            }
            EditorEvent::ResetCrop => {
                editor.edit.crop = edit::Crop::default();
                editor.edit.ratio = Ratio::Free;
                editor.edit.tilt = 0.0;
            }
            EditorEvent::Undo => {
                if editor.can_undo() {
                    editor.at -= 1;
                    editor.edit = editor.history[editor.at];
                }
                commit = false;
            }
            EditorEvent::Redo => {
                if editor.can_redo() {
                    editor.at += 1;
                    editor.edit = editor.history[editor.at];
                }
                commit = false;
            }
            EditorEvent::Compare(on) => {
                editor.compare = on;
                return Task::none();
            }
            EditorEvent::Cancel | EditorEvent::SaveDiscard => {
                self.leave_editor();
                return Task::none();
            }
            EditorEvent::Done => {
                self.finish_editing();
                return Task::none();
            }
            EditorEvent::SaveReplace(replace) => {
                if let Some(form) = editor.saving.as_mut() {
                    form.replace = replace && form.can_replace;
                }
                return Task::none();
            }
            EditorEvent::SaveName(name) => {
                if let Some(form) = editor.saving.as_mut() {
                    form.name = name;
                }
                return Task::none();
            }
            EditorEvent::SaveOutput(output) => {
                if let Some(form) = editor.saving.as_mut() {
                    form.output = output;
                }
                return Task::none();
            }
            EditorEvent::SaveCancel => {
                editor.saving = None;
                return Task::none();
            }
            EditorEvent::SaveConfirm => return self.save_edited(),
        }
        if editor.edit != before || commit {
            if commit {
                editor.commit();
            }
            return self.render();
        }
        Task::none()
    }

    fn finish_editing(&mut self) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        if editor.edit.is_identity() {
            self.leave_editor();
            return;
        }
        let photo = &self.photos[editor.photo];
        let stem = photo.path.file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
        let suffix = Key::EditedSuffix.text(self.lang);
        editor.saving = Some(SaveForm {
            replace: false,
            can_replace: writable(photo),
            name: format!("{stem} ({suffix})"),
            output: Output::of(&photo.path).unwrap_or_default(),
        });
    }

    fn save_edited(&mut self) -> Task<Message> {
        let Some(editor) = self.editor.as_mut() else {
            return Task::none();
        };
        let Some(form) = editor.saving.take() else {
            return Task::none();
        };
        editor.busy = true;
        let photo = self.photos[editor.photo].clone();
        let edit = editor.edit;
        let page = self.viewer.as_ref().map_or(0, |viewer| viewer.page);
        let replace = form.replace;
        later(
            move || {
                let request = Request {
                    path: &photo.path,
                    format: photo.format,
                    max_side: None,
                    page,
                    animate: false,
                    density: None,
                    stop: &|| false,
                };
                let decoded = formats::decode(&request).map_err(|failure| format!("{failure:?}"))?;
                let result = edit::apply(&decoded.image, &edit);
                let (target, output) = if replace {
                    (photo.path.clone(), Output::of(&photo.path).unwrap_or(form.output))
                } else {
                    let name = form.name.trim();
                    let name = if name.is_empty() { "photo" } else { name };
                    (edit::copy_path(&photo.path, name, form.output), form.output)
                };
                let carried = Output::of(&photo.path).map(|_| formats::Carried::of(&photo.path)).unwrap_or_default();
                edit::write(&result.into(), &target, output, carried).map(|()| target)
            },
            move |result| Message::Saved(result, replace),
        )
    }
}
