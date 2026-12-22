use std::collections::HashSet;
use std::path::PathBuf;

use glide_sdk::theme::{SP1, SP3, SP5, TextStyle};
use glide_sdk::widget::{self as ui, CoverCard};
use iced::widget::{Column, Space, column, container, mouse_area, row, scrollable};
use iced::{Alignment, Color, Element, Fill, Padding};

use super::wrapped;
use crate::app::{App, Message, Place};
use crate::i18n::{self, Key};
use crate::icons::Icon;
use crate::library::Smart;

#[must_use]
pub const fn smart_name(smart: Smart) -> Key {
    match smart {
        Smart::Recent => Key::Recent,
        Smart::Raw => Key::Raw,
        Smart::Animated => Key::Animated,
        Smart::Vector => Key::Vector,
        Smart::Screenshots => Key::Screenshots,
        Smart::Hdr => Key::Hdr,
        Smart::Panoramas => Key::Panoramas,
        Smart::Paged => Key::Paged,
    }
}

const fn smart_hint(smart: Smart) -> Key {
    match smart {
        Smart::Recent => Key::RecentHint,
        Smart::Raw => Key::RawHint,
        Smart::Animated => Key::AnimatedHint,
        Smart::Vector => Key::VectorHint,
        Smart::Screenshots => Key::ScreenshotsHint,
        Smart::Hdr => Key::HdrHint,
        Smart::Panoramas => Key::PanoramasHint,
        Smart::Paged => Key::PagedHint,
    }
}

const fn smart_icon(smart: Smart) -> Icon {
    match smart {
        Smart::Recent => Icon::Clock,
        Smart::Raw => Icon::Aperture,
        Smart::Animated => Icon::Play,
        Smart::Vector => Icon::Pen,
        Smart::Screenshots => Icon::Screen,
        Smart::Hdr => Icon::Sun,
        Smart::Panoramas => Icon::Wide,
        Smart::Paged => Icon::Pages,
    }
}

fn smart_tint(smart: Smart) -> Color {
    let ramp = match smart {
        Smart::Recent => glide_sdk::theme::Accent::Blue,
        Smart::Raw => glide_sdk::theme::Accent::Graphite,
        Smart::Animated => glide_sdk::theme::Accent::Orange,
        Smart::Vector => glide_sdk::theme::Accent::Purple,
        Smart::Screenshots => glide_sdk::theme::Accent::Teal,
        Smart::Hdr => glide_sdk::theme::Accent::Amber,
        Smart::Panoramas => glide_sdk::theme::Accent::Green,
        Smart::Paged => glide_sdk::theme::Accent::Red,
    };
    glide_sdk::theme::to_iced(ramp.ramp()[3])
}

pub(super) fn albums(app: &App) -> Element<'_, Message> {
    let paint = app.paint;
    let page = column![
        ui::text(app.t(Key::MyAlbums), TextStyle::T2).color(paint.fg_1()),
        my_albums(app),
        Space::new().height(SP3),
        row![
            ui::text(app.t(Key::SmartAlbums), TextStyle::T2).color(paint.fg_1()),
            ui::text(app.t(Key::UpdateThemselves), TextStyle::CALL).color(paint.fg_2()),
        ]
        .spacing(10)
        .align_y(Alignment::End),
        smart_albums(app),
    ]
    .spacing(SP3);
    scrollable(container(page).padding(Padding::from([20.0, SP5 + SP1]))).height(Fill).into()
}

fn my_albums(app: &App) -> Column<'_, Message> {
    let paint = app.paint;
    let width = app.content_width() - 2.0 * SP1;
    let columns = 5usize;
    let side = ((width - 20.0 * (columns as f32 - 1.0)) / columns as f32).floor();
    let query = app.query.trim().to_lowercase();
    let library: HashSet<&PathBuf> = app.photos.iter().map(|photo| &photo.path).collect();
    let mine: Vec<Element<'_, Message>> = app
        .prefs
        .albums
        .iter()
        .enumerate()
        .filter(|(_, album)| query.is_empty() || album.name.to_lowercase().contains(&query))
        .map(|(index, album)| {
            let present: Vec<&PathBuf> = album.photos.iter().filter(|path| library.contains(path)).collect();
            let pictures: Vec<_> = if present.len() >= 4 {
                present.iter().take(4).map(|path| app.thumb(path)).collect()
            } else {
                vec![present.first().and_then(|path| app.thumb(path))]
            };
            let element: Element<'_, Message> = ui::cover_card(
                &paint,
                CoverCard {
                    pictures,
                    width: side,
                    height: side,
                    title: album.name.clone(),
                    subtitle: i18n::photos(app.lang, present.len()),
                    overlay: false,
                    on_press: Some(Message::Go(Place::Album(index))),
                    on_right: None,
                },
            );
            mouse_area(element).on_right_press(Message::DeleteAlbumAsk(index)).into()
        })
        .collect();
    if mine.is_empty() {
        return column![ui::empty_note(&paint, Icon::Albums, app.t(Key::NoAlbums), app.t(Key::NoAlbumsBody))];
    }
    wrapped(mine, columns, 20.0, 20.0)
}

fn smart_albums(app: &App) -> Column<'_, Message> {
    let paint = app.paint;
    let now = app.now;
    let smart: Vec<Element<'_, Message>> = Smart::ALL
        .into_iter()
        .map(|smart| {
            let n = app.photos.iter().filter(|photo| smart.holds(photo, now)).count();
            let line = row![
                ui::icon_tile(smart_icon(smart), smart_tint(smart), 30.0),
                column![
                    ui::text(smart_name(smart).text(app.lang), TextStyle::HEAD).color(paint.fg_1()),
                    ui::text(smart_hint(smart).text(app.lang), TextStyle::CAP).color(paint.fg_2()),
                ]
                .width(Fill),
                ui::text(i18n::number(n), TextStyle { size_px: 12.0, ..TextStyle::NUM }).color(paint.fg_2()),
            ]
            .spacing(SP3)
            .align_y(Alignment::Center);
            container(ui::action_card(&paint, container(line).padding([8.0, 12.0]), Message::Go(Place::Smart(smart))))
                .width(Fill)
                .into()
        })
        .collect();
    wrapped(smart, 4, 10.0, 10.0)
}
