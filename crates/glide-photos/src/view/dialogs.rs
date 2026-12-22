use glide_sdk::Tone;
use glide_sdk::anim::{Speed, Transform, animate};
use glide_sdk::theme::{R3, SP2, SP4, TextStyle};
use glide_sdk::widget as ui;
use iced::widget::{Space, column, container, mouse_area, opaque, row, stack, text_input};
use iced::{Color, Element, Fill, Padding, Vector};

use crate::app::{App, Message, Modal};
use crate::i18n::Key;

pub const ALBUM_FIELD: &str = "glide-photos-album-name";
const DIALOG_RISE: f32 = 24.0;

pub fn dialog_motion<'a>(card: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let card = card.into();
    let closed = glide_sdk::theme::component::DIALOG_CLOSED_SCALE;
    animate(1.0, Speed::EXPAND, move |_| card)
        .from(0.0)
        .transform(move |value| Transform {
            scale: closed + (1.0 - closed) * value,
            offset: Vector::new(0.0, DIALOG_RISE * (1.0 - value)),
        })
        .into()
}

pub(super) fn modal_view<'a>(app: &'a App, modal: &'a Modal) -> Element<'a, Message> {
    let paint = app.paint;
    let Modal::NewAlbum { name, .. } = modal;
    let input = text_input(app.t(Key::AlbumName), name)
        .id(ALBUM_FIELD)
        .on_input(Message::AlbumName)
        .on_submit(Message::CreateAlbum);
    let create = (!name.trim().is_empty()).then_some(Message::CreateAlbum);
    let card = column![
        ui::text(app.t(Key::NewAlbum), TextStyle::T3).color(paint.fg_1()),
        ui::field(&paint, input),
        row![
            Space::new().width(Fill),
            ui::secondary(&paint, app.t(Key::Cancel), Message::CancelModal),
            ui::button(&paint, app.t(Key::Create), Tone::Accent, create),
        ]
        .spacing(SP2),
    ]
    .spacing(SP4)
    .width(380);
    modal_frame(&paint, card, Message::CancelModal)
}

pub fn modal_frame<'a>(
    paint: &glide_sdk::Paint, card: impl Into<Element<'a, Message>>, dismiss: Message,
) -> Element<'a, Message> {
    let paint = *paint;
    let card = container(card).padding(22).style(move |_| glide_sdk::glide_iced::style::popover(&paint));
    let card = dialog_motion(glide_sdk::glide_iced::widgets::surface(card, &paint, glide_sdk::theme::Level::El3, R3));
    let scrim = mouse_area(
        container(Space::new())
            .width(Fill)
            .height(Fill)
            .style(|_| glide_sdk::glide_iced::style::rounded(Color { a: 0.42, ..ui::STAGE }, 0.0)),
    )
    .on_press(dismiss);
    stack![scrim, container(opaque(card)).center_x(Fill).padding(Padding::default().top(92.0))].into()
}
