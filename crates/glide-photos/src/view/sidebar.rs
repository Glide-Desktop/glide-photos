use glide_sdk::theme::{SP2, SP3};
use glide_sdk::widget as ui;
use glide_sdk::window::{self, Side, side_corners};
use iced::widget::{Space, column, container, mouse_area};
use iced::{Alignment, Element, Fill, Length, Padding};

use super::{HEADER, SIDEBAR};
use crate::app::{App, Message, Place};
use crate::i18n::Key;
use crate::icons::Icon;

fn side_item(
    app: &App, glyph: Icon, label: impl Into<String>, place: Place, count: Option<usize>,
) -> ui::SidebarItem<'_, Message> {
    let paint = app.paint;
    let on = app.place == place;
    let mut item =
        ui::SidebarItem::new(&paint, label).glyph(glyph).selected(on).current(on).on_press(Some(Message::Go(place)));
    if let Some(count) = count.filter(|&count| count > 0) {
        item = item.count(count);
    }
    item
}

pub(super) fn sidebar(app: &App) -> Element<'_, Message> {
    let paint = app.paint;
    let top = mouse_area(
        container(window::maximize_button(
            &paint,
            &app.window,
            app.t(Key::Maximize),
            Message::Window(window::Action::ToggleMaximize),
        ))
        .padding([0.0, SP3])
        .height(HEADER)
        .width(Fill)
        .align_y(Alignment::Center),
    )
    .on_press(Message::Window(window::Action::Drag))
    .on_double_click(Message::Window(window::Action::ToggleMaximize));
    let mut nav = column![
        ui::section_title(&paint, app.t(Key::Photos), false),
        side_item(app, Icon::Grid, app.t(Key::Library), Place::Library, None),
        side_item(app, Icon::Heart, app.t(Key::Favourites), Place::Favourites, None),
        side_item(app, Icon::Albums, app.t(Key::Albums), Place::Albums, None),
        Space::new().height(SP3),
        ui::section_title(&paint, app.t(Key::Folders), false),
    ]
    .spacing(2);
    for root in app.roots() {
        let name =
            root.file_name().map_or_else(|| root.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
        let item: Element<'_, Message> = side_item(app, Icon::Folder, name, Place::Folder(root.clone()), None).into();
        nav = nav.push(mouse_area(item).on_right_press(Message::FolderMenu(root.clone())));
    }
    nav = nav
        .push(ui::SidebarItem::new(&paint, app.t(Key::AddFolder)).glyph(Icon::Plus).on_press(Some(Message::AddFolder)));
    if !app.cards.is_empty() {
        nav = nav.push(Space::new().height(SP3)).push(ui::section_title(&paint, app.t(Key::Devices), false));
        for (card, _) in &app.cards {
            nav = nav.push(
                side_item(app, Icon::Card, card.label.clone(), Place::Card(card.dcim.clone()), None).accessory(
                    ui::icon_button(
                        &paint,
                        Icon::Eject,
                        app.t(Key::Eject),
                        Some(Message::Eject(card.mount.clone())),
                        false,
                    ),
                ),
            );
        }
    }
    let nav = container(ui::overlay_scrollable(&paint, nav.padding(Padding::from([0.0, SP2])))).height(Fill);
    let trash = container(side_item(app, Icon::Trash, app.t(Key::Trash), Place::Trash, Some(app.trash.len())))
        .padding(Padding::from([SP2, SP2]));
    ui::pane(paint.sidebar_bg(), side_corners(Side::Left, app.window.corner()), column![top, nav, trash])
        .width(Length::Fixed(SIDEBAR))
        .into()
}
