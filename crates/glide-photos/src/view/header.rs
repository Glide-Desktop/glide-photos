use glide_sdk::Tone;
use glide_sdk::theme::{SP2, TextStyle};
use glide_sdk::widget::{self as ui, Size};
use glide_sdk::window::{self, Header, Side, side_corners};
use iced::widget::{container, row, text_input};
use iced::{Alignment, Color, Element, Fill};

use super::{SEARCH_ID, smart_name};
use crate::app::{App, Message, Place, Scale, ViewerEvent};
use crate::i18n::{self, Key};

fn ink(app: &App) -> Color {
    if app.window.focused { app.paint.fg_1() } else { app.paint.fg_3() }
}

fn search(app: &App, placeholder: Key) -> Element<'_, Message> {
    let input = text_input(app.t(placeholder), &app.query).id(SEARCH_ID).on_input(Message::Query);
    let clear = (!app.query.is_empty()).then_some(Message::ClearQuery);
    container(ui::search_input(&app.paint, input, clear, app.t(Key::ClearSearch))).width(220).into()
}

pub(super) fn header(app: &App) -> Element<'_, Message> {
    let paint = app.paint;
    let mut bar = Header::new("")
        .labels("", app.t(Key::CloseWindow))
        .without_maximize()
        .corners(side_corners(Side::TopRight, app.window.corner()));
    if app.selecting {
        return selection_header(app, bar);
    }
    bar = bar.leading(ui::text(place_title(app), TextStyle::WIN_TITLE).color(ink(app)));
    let dated = !matches!(app.place, Place::Albums | Place::Trash);
    if dated && !app.searching() {
        let segmented = ui::segmented(
            &paint,
            &[
                (Scale::Years, app.t(Key::Years)),
                (Scale::Months, app.t(Key::Months)),
                (Scale::All, app.t(Key::AllPhotos)),
            ],
            app.scale,
            Message::Scale,
        );
        bar = bar.center(container(segmented).center_x(Fill));
    }
    if app.place == Place::Albums {
        bar = bar.trailing(search(app, Key::SearchAlbums)).trailing(ui::sized_button(
            &paint,
            app.t(Key::NewAlbum),
            Tone::Accent,
            Size::Small,
            Some(Message::AskNewAlbum(Vec::new())),
        ));
    } else if app.place == Place::Trash {
        if !app.trash.is_empty() {
            bar = bar.trailing(ui::sized_button(
                &paint,
                app.t(Key::EmptyTrashAction),
                Tone::Danger,
                Size::Small,
                Some(Message::AskEmptyTrash),
            ));
        }
    } else {
        bar = bar.trailing(search(app, Key::SearchPhotos)).trailing(ui::sized_button(
            &paint,
            app.t(Key::Select),
            Tone::Neutral,
            Size::Small,
            Some(Message::StartSelect),
        ));
    }
    window::header(&paint, &app.window, bar, Message::Window, Message::Close, 0.0)
}

fn selection_header<'a>(app: &'a App, bar: Header<'a, Message>) -> Element<'a, Message> {
    let paint = app.paint;
    let n = app.selected.len();
    let title = app.t(Key::SelectedPhotos).replace("{n}", &n.to_string());
    let bytes: u64 =
        app.photos.iter().filter(|photo| app.selected.contains(&photo.path)).map(|photo| photo.bytes).sum();
    let bar = bar
        .leading(
            row![
                ui::swapped(n, None, ui::text(title, TextStyle::WIN_TITLE).color(ink(app))),
                ui::text(i18n::bytes(app.lang, bytes), TextStyle::CAP).color(paint.fg_2()),
            ]
            .spacing(SP2)
            .align_y(Alignment::Center),
        )
        .trailing(ui::sized_button(&paint, app.t(Key::SelectAll), Tone::Ghost, Size::Small, Some(Message::SelectAll)))
        .trailing(ui::sized_button(&paint, app.t(Key::Done), Tone::Neutral, Size::Small, Some(Message::EndSelect)));
    window::header(&paint, &app.window, bar, Message::Window, Message::Close, 0.0)
}

fn place_title(app: &App) -> String {
    match &app.place {
        Place::Library => app.t(Key::Library).to_string(),
        Place::Favourites => app.t(Key::Favourites).to_string(),
        Place::Albums => app.t(Key::Albums).to_string(),
        Place::Album(index) => app.album_name(*index).to_string(),
        Place::Smart(smart) => smart_name(*smart).text(app.lang).to_string(),
        Place::Folder(path) | Place::Card(path) => {
            path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        }
        Place::Trash => app.t(Key::Trash).to_string(),
    }
}

pub fn more(app: &App) -> Element<'_, Message> {
    ui::sized_icon_button(
        &app.paint,
        glide_sdk::Icon::More,
        app.t(Key::MoreActions),
        Some(Message::Viewer(ViewerEvent::More)),
        false,
        Size::Medium,
    )
}
