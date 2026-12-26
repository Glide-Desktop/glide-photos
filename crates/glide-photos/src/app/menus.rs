use std::path::PathBuf;

use glide_sdk::{Item, Menu};

use super::{App, Editor, EditorEvent, Message, Scale, ViewerEvent};
use crate::i18n::Key;

impl App {
    #[must_use]
    pub fn menus(&self) -> Vec<Menu<Message>> {
        let viewing = self.viewer.is_some();
        let editing = self.editor.is_some();
        let has = |paths: &Option<Vec<PathBuf>>| paths.as_ref().is_some_and(|paths| !paths.is_empty());
        let targets = self.delete_targets();
        vec![
            Menu::new(
                self.t(Key::FileMenu),
                vec![
                    Item::action(self.t(Key::AddFolder), Message::AddFolder),
                    Item::action(self.t(Key::Export), Message::Export(targets.clone().unwrap_or_default()))
                        .shortcut("Ctrl+E")
                        .enabled(has(&targets)),
                    Item::separator(),
                    Item::action(self.t(Key::Quit), Message::Close).shortcut("Ctrl+Q"),
                ],
            ),
            Menu::new(
                self.t(Key::EditMenu),
                vec![
                    Item::action(self.t(Key::Undo), Message::Editor(EditorEvent::Undo))
                        .shortcut("Ctrl+Z")
                        .enabled(self.editor.as_ref().is_some_and(Editor::can_undo)),
                    Item::action(self.t(Key::Redo), Message::Editor(EditorEvent::Redo))
                        .shortcut("Ctrl+Shift+Z")
                        .enabled(self.editor.as_ref().is_some_and(Editor::can_redo)),
                    Item::separator(),
                    Item::action(self.t(Key::Select), Message::StartSelect).enabled(!viewing),
                    Item::action(self.t(Key::SelectAll), Message::SelectAll).shortcut("Ctrl+A").enabled(!viewing),
                    Item::separator(),
                    Item::action(self.t(Key::MoveToTrash), Message::Trash(targets.clone().unwrap_or_default()))
                        .danger()
                        .enabled(has(&targets) && !editing),
                ],
            ),
            Menu::new(
                self.t(Key::ViewMenu),
                vec![
                    Item::action(self.t(Key::Years), Message::Scale(Scale::Years)).checked(self.scale == Scale::Years),
                    Item::action(self.t(Key::Months), Message::Scale(Scale::Months))
                        .checked(self.scale == Scale::Months),
                    Item::action(self.t(Key::AllPhotos), Message::Scale(Scale::All)).checked(self.scale == Scale::All),
                    Item::separator(),
                    Item::action(self.t(Key::InfoPanel), Message::Viewer(ViewerEvent::ToggleInfo))
                        .shortcut("Ctrl+I")
                        .enabled(viewing && !editing)
                        .checked(self.viewer.as_ref().is_some_and(|viewer| viewer.info)),
                    Item::action(self.t(Key::Fullscreen), Message::Viewer(ViewerEvent::Fullscreen))
                        .shortcut("F11")
                        .enabled(viewing),
                ],
            ),
            Menu::new(
                self.t(Key::ImageMenu),
                vec![
                    Item::action(self.t(Key::Edit), Message::Viewer(ViewerEvent::Edit))
                        .shortcut("E")
                        .enabled(viewing && !editing),
                    Item::action(self.t(Key::Slideshow), Message::Viewer(ViewerEvent::Slideshow))
                        .shortcut("F5")
                        .enabled(viewing && !editing),
                    Item::separator(),
                    Item::action(self.t(Key::RotateLeft), Message::Rotate(targets.clone().unwrap_or_default(), 3))
                        .shortcut("Ctrl+[")
                        .enabled(has(&targets) && !editing),
                    Item::action(self.t(Key::RotateRight), Message::Rotate(targets.clone().unwrap_or_default(), 1))
                        .shortcut("Ctrl+]")
                        .enabled(has(&targets) && !editing),
                ],
            ),
        ]
    }
}
