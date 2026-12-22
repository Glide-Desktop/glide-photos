use std::path::PathBuf;

use glide_sdk::Shell;
use iced::{Task, keyboard};

use super::{App, EditorEvent, Message, Viewer, ViewerEvent};

impl App {
    pub fn key(&mut self, event: &keyboard::Event, captured: bool, shell: &mut Shell<Message>) -> Task<Message> {
        use keyboard::key::Named;
        if let keyboard::Event::ModifiersChanged(modifiers) = event {
            self.modifiers = *modifiers;
            return Task::none();
        }
        if let keyboard::Event::KeyReleased { key: keyboard::Key::Named(Named::Space), .. } = event
            && self.editor.as_ref().is_some_and(|editor| editor.compare)
        {
            return self.update(Message::Editor(EditorEvent::Compare(false)), shell);
        }
        let keyboard::Event::KeyPressed { key, modifiers, physical_key, .. } = event else {
            return Task::none();
        };
        if !captured
            && self.modal.is_none()
            && !shell.has_dialog()
            && let Some(message) = glide_sdk::menu::shortcut(&self.menus(), key, *physical_key, *modifiers)
        {
            return self.update(message, shell);
        }
        if captured || self.modal.is_some() || shell.has_dialog() {
            if matches!(key, keyboard::Key::Named(Named::Escape)) && self.modal.is_some() {
                self.modal = None;
            }
            return Task::none();
        }
        let message = match key.as_ref() {
            keyboard::Key::Named(Named::Escape) => {
                if self.editor.as_ref().is_some_and(|editor| editor.saving.is_some()) {
                    Some(Message::Editor(EditorEvent::SaveCancel))
                } else if self.editor.is_some() {
                    Some(Message::Editor(EditorEvent::Cancel))
                } else if self.viewer.is_some() {
                    Some(Message::Viewer(ViewerEvent::Back))
                } else if self.selecting {
                    Some(Message::EndSelect)
                } else if self.searching() {
                    Some(Message::ClearQuery)
                } else {
                    None
                }
            }
            keyboard::Key::Named(Named::Space) if self.editor.is_some() => {
                Some(Message::Editor(EditorEvent::Compare(true)))
            }
            keyboard::Key::Named(Named::Space) if self.viewer.is_some() => {
                Some(Message::Viewer(ViewerEvent::TogglePlay))
            }
            keyboard::Key::Named(Named::ArrowLeft) if self.viewer.is_some() && self.editor.is_none() => {
                Some(Message::Viewer(ViewerEvent::Step(-1)))
            }
            keyboard::Key::Named(Named::ArrowRight) if self.viewer.is_some() && self.editor.is_none() => {
                Some(Message::Viewer(ViewerEvent::Step(1)))
            }
            keyboard::Key::Named(Named::PageUp) if self.viewer.is_some() => {
                self.viewer.as_ref().map(|viewer| Message::Viewer(ViewerEvent::Page(viewer.page.saturating_sub(1))))
            }
            keyboard::Key::Named(Named::PageDown) if self.viewer.is_some() => {
                self.viewer.as_ref().map(|viewer| Message::Viewer(ViewerEvent::Page(viewer.page + 1)))
            }
            keyboard::Key::Named(Named::Delete) if self.editor.is_none() => self.delete_targets().map(Message::Trash),
            keyboard::Key::Named(Named::F5) if self.viewer.is_some() => Some(Message::Viewer(ViewerEvent::Slideshow)),
            keyboard::Key::Character("i") if modifiers.control() && self.viewer.is_some() => {
                Some(Message::Viewer(ViewerEvent::ToggleInfo))
            }
            keyboard::Key::Character("e") if self.viewer.is_some() && self.editor.is_none() && !modifiers.control() => {
                Some(Message::Viewer(ViewerEvent::Edit))
            }
            keyboard::Key::Character("z") if modifiers.control() && self.editor.is_some() => {
                Some(Message::Editor(if modifiers.shift() { EditorEvent::Redo } else { EditorEvent::Undo }))
            }
            keyboard::Key::Character("a") if modifiers.control() && self.viewer.is_none() => Some(Message::SelectAll),
            keyboard::Key::Character("+" | "=") if self.viewer.is_some() => Some(Message::Viewer(ViewerEvent::ZoomIn)),
            keyboard::Key::Character("-") if self.viewer.is_some() => Some(Message::Viewer(ViewerEvent::ZoomOut)),
            keyboard::Key::Character("0") if self.viewer.is_some() => Some(Message::Viewer(ViewerEvent::Fit)),
            keyboard::Key::Character(".") if self.editor.is_none() => self.delete_targets().map(|paths| {
                let on = !paths.iter().all(|path| self.prefs.is_favourite(path));
                Message::Favourite(paths, on)
            }),
            _ => None,
        };
        message.map_or_else(Task::none, |message| self.update(message, shell))
    }

    pub(super) fn delete_targets(&self) -> Option<Vec<PathBuf>> {
        if let Some(index) = self.viewer.as_ref().and_then(Viewer::current) {
            return Some(vec![self.photos[index].path.clone()]);
        }
        (self.selecting && !self.selected.is_empty()).then(|| self.selected.iter().cloned().collect())
    }
}
