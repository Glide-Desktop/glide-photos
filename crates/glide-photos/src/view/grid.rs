use glide_sdk::Tone;
use glide_sdk::anim::{Speed, animate};
use glide_sdk::theme::{SP2, SP3, SP4, SP5, TextStyle};
use glide_sdk::widget::{self as ui, CoverCard, Size, Tile};
use iced::widget::{Column, Row, Space, column, container, row, scrollable};
use iced::{Alignment, Element, Fill, Padding};

use super::albums::albums;
use super::wrapped;
use crate::app::{App, Message, Place, Scale};
use crate::formats::Family;
use crate::i18n::{self, Key};
use crate::icons::Icon;
use crate::library::{self, Filter as Chip, Smart};

pub const GAP: f32 = 2.0;
pub const GROUP_HEAD: f32 = 46.0;
pub const GRID_ID: &str = "glide-photos-grid";

#[must_use]
pub fn group_height(items: usize, columns: usize, side: f32) -> f32 {
    let rows = items.div_ceil(columns.max(1));
    GROUP_HEAD + rows as f32 * side + rows.saturating_sub(1) as f32 * GAP + SP2
}

pub(super) fn content<'a>(app: &'a App, shown: &[usize]) -> Element<'a, Message> {
    let paint = app.paint;
    if app.place == Place::Albums {
        return albums(app);
    }
    if app.place == Place::Trash {
        return trash(app);
    }
    let mut top: Vec<Element<'_, Message>> = card_banner(app).into_iter().collect();
    if app.searching() {
        top.push(search_head(app, shown));
    }
    let body = library_body(app, shown);
    let mut column = Column::with_children(top);
    let (change, start) = app.scale_change;
    let paint_bg = paint.view_bg();
    let body = animate(1.0, Speed::ARRIVE, move |_| body)
        .keyed(change)
        .from(if change == 0 { 1.0 } else { 0.0 })
        .veil(paint_bg)
        .scale(move |value| start + (1.0 - start) * value);
    column = column.push(container(body).height(Fill));
    column.height(Fill).into()
}

fn card_banner(app: &App) -> Option<Element<'_, Message>> {
    let paint = app.paint;
    let (card, fresh) = app
        .cards
        .iter()
        .find(|(card, fresh)| *fresh > 0 && !app.prefs.dismissed_cards.contains(&card.mount))
        .filter(|_| app.place == Place::Library && !app.selecting)?;
    let text = app.t(Key::CardNew).replace("{n}", &fresh.to_string()).replace("{card}", &card.label);
    let copy = (!app.copying).then(|| Message::CopyCard(card.clone()));
    Some(
        container(ui::noted_banner(
            &paint,
            ui::Severity::Accent,
            Icon::Card,
            "",
            &text,
            vec![
                ui::sized_button(&paint, app.t(Key::CopyToLibrary), Tone::Accent, Size::Small, copy),
                ui::icon_button(
                    &paint,
                    Icon::Close,
                    app.t(Key::Hide),
                    Some(Message::DismissCard(card.mount.clone())),
                    false,
                ),
            ],
        ))
        .padding(Padding::from([SP4, SP5]).bottom(0.0))
        .into(),
    )
}

fn library_body<'a>(app: &'a App, shown: &[usize]) -> Element<'a, Message> {
    let paint = app.paint;
    if !app.scanned && app.photos.is_empty() {
        container(ui::busy_label(&paint, app.t(Key::Indexing))).center(Fill).into()
    } else if app.photos.is_empty() && app.place == Place::Library {
        ui::empty_state(
            &paint,
            Icon::Image,
            app.t(Key::EmptyTitle),
            app.t(Key::EmptyBody),
            Some(
                row![
                    ui::primary(&paint, app.t(Key::UsePictures), Message::UsePictures),
                    ui::secondary(&paint, app.t(Key::OtherFolder), Message::AddFolder),
                ]
                .spacing(SP2)
                .into(),
            ),
        )
    } else if shown.is_empty() && app.searching() {
        let body = app.t(Key::NothingFoundBody).replace("{q}", app.query.trim());
        ui::empty_state(
            &paint,
            Icon::Search,
            app.t(Key::NothingFound),
            body,
            Some(ui::tonal(&paint, app.t(Key::SearchEverywhere), Message::Go(Place::Library))),
        )
    } else if shown.is_empty() {
        let (title, body) = if matches!(app.place, Place::Album(_)) {
            (Key::EmptyAlbum, Key::EmptyAlbumBody)
        } else {
            (Key::NothingFound, Key::EmptyAlbumBody)
        };
        ui::empty_state(&paint, Icon::Albums, app.t(title), app.t(body), None)
    } else if app.searching() {
        grid(app, shown, false)
    } else {
        match app.scale {
            Scale::All => grid(app, shown, true),
            Scale::Months => periods(app, shown, true),
            Scale::Years => periods(app, shown, false),
        }
    }
}

fn search_head<'a>(app: &'a App, shown: &[usize]) -> Element<'a, Message> {
    let paint = app.paint;
    let chips = [
        (Chip::Everything, Key::Everything),
        (Chip::Favourites, Key::Favourites),
        (Chip::Kind(Smart::Raw), Key::Raw),
        (Chip::Kind(Smart::Animated), Key::Animated),
        (Chip::Kind(Smart::Vector), Key::Vector),
        (Chip::Kind(Smart::Screenshots), Key::Screenshots),
        (Chip::ThisYear, Key::ThisYear),
    ];
    let chips = Row::with_children(
        chips
            .into_iter()
            .map(|(chip, key)| ui::chip(&paint, key.text(app.lang), app.chip == chip, Some(Message::Chip(chip)))),
    )
    .spacing(6)
    .wrap();
    let mut col = column![chips].spacing(SP2).padding(Padding::from([SP3, SP5]).bottom(0.0));
    let query = app.query.trim().to_lowercase();
    if !query.is_empty() && !shown.is_empty() {
        let mut hints: Vec<Element<'_, Message>> = Vec::new();
        for (index, album) in app.prefs.albums.iter().enumerate() {
            if album.name.to_lowercase().contains(&query) {
                hints.push(suggestion(
                    app,
                    Icon::Albums,
                    &album.name,
                    app.t(Key::Album),
                    album.photos.len(),
                    Message::Go(Place::Album(index)),
                ));
            }
        }
        for root in app.prefs.roots() {
            let name = root.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            if name.to_lowercase().contains(&query) {
                let count = app.photos.iter().filter(|photo| photo.path.starts_with(&root)).count();
                hints.push(suggestion(
                    app,
                    Icon::Folder,
                    &name,
                    app.t(Key::Place),
                    count,
                    Message::Go(Place::Folder(root)),
                ));
            }
        }
        col = col.extend(hints.into_iter().take(3));
        col = col.push(
            row![
                ui::text(app.t(Key::Photos), TextStyle::HEAD).color(paint.fg_1()),
                ui::text(app.t(Key::Matches).replace("{n}", &i18n::number(shown.len())), TextStyle::CAP)
                    .color(paint.fg_2()),
            ]
            .spacing(SP2)
            .align_y(Alignment::Center),
        );
    }
    col.into()
}

fn suggestion<'a>(
    app: &'a App, glyph: Icon, name: &str, kind: &str, count: usize, message: Message,
) -> Element<'a, Message> {
    let paint = app.paint;
    ui::ListRow::new(paint, format!("{name} · {kind}"))
        .prefix(ui::icon(glyph, 16.0, paint.fg_2()))
        .suffix(ui::text(i18n::number(count), TextStyle { size_px: 12.0, ..TextStyle::NUM }).color(paint.fg_2()))
        .on_press(message)
        .into()
}

fn tile(app: &App, index: usize, side: f32) -> Element<'_, Message> {
    let photo = &app.photos[index];
    let badge = if photo.format.family == Family::Raw {
        Some("RAW".to_string())
    } else if photo.animated() {
        Some(photo.format.name.to_string())
    } else if photo.paged() {
        Some(app.t(Key::Pages).replace("{n}", &photo.traits.pages.to_string()))
    } else if photo.format.family == Family::Vector {
        Some("SVG".into())
    } else if photo.format.family == Family::Hdr {
        Some("HDR".into())
    } else {
        None
    };
    ui::photo_tile(
        &app.paint,
        Tile {
            picture: app.thumb(&photo.path),
            side,
            badge,
            favourite: app.prefs.is_favourite(&photo.path),
            picked: app.selecting.then(|| app.selected.contains(&photo.path)),
            on_press: Some(Message::Tile(index)),
            on_right: Some(Message::TileMenu(index)),
            label: &photo.name,
        },
    )
}

fn grid<'a>(app: &'a App, shown: &[usize], grouped: bool) -> Element<'a, Message> {
    let paint = app.paint;
    let (columns, side) = app.grid();
    let groups: Vec<library::Group> = if grouped {
        library::by_day(&app.photos, shown)
    } else {
        vec![library::Group { date: library::Date::default(), items: shown.to_vec() }]
    };
    let low = app.scroll - app.viewport;
    let high = app.scroll + app.viewport * 2.0;
    let mut y = 0.0;
    let mut column = Column::new();
    let mut skipped = 0.0;
    for (number, group) in groups.iter().enumerate() {
        let height = if grouped {
            group_height(group.items.len(), columns, side)
        } else {
            group_height(group.items.len(), columns, side) - GROUP_HEAD
        };
        if y + height < low || y > high {
            skipped += height;
            y += height;
            continue;
        }
        if skipped > 0.0 {
            column = column.push(Space::new().height(skipped));
            skipped = 0.0;
        }
        let mut section = Column::new().spacing(0);
        if grouped {
            let all = group.items.iter().all(|&i| app.selected.contains(&app.photos[i].path));
            let mut head = row![
                ui::text(i18n::date(app.lang, group.date, app.today), TextStyle::T3).color(paint.fg_1()),
                ui::text(folder_line(app, &group.items), TextStyle::CALL).color(paint.fg_2()),
                Space::new().width(Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if app.selecting {
                head = head.push(ui::link(
                    &paint,
                    app.t(if all { Key::DeselectDay } else { Key::SelectDay }),
                    Some(Message::SelectDay(number)),
                ));
            }
            section = section.push(container(head).height(GROUP_HEAD).align_y(Alignment::Center).padding([0.0, 2.0]));
        }
        let mut rows = Column::new().spacing(GAP);
        for chunk in group.items.chunks(columns) {
            rows = rows.push(Row::with_children(chunk.iter().map(|&index| tile(app, index, side))).spacing(GAP));
        }
        section = section.push(rows).push(Space::new().height(SP2));
        column = column.push(section);
        y += height;
    }
    if skipped > 0.0 {
        column = column.push(Space::new().height(skipped));
    }
    let list = scrollable(container(column.width(Fill)).padding(Padding::from([0.0, SP5])))
        .id(GRID_ID)
        .on_scroll(|viewport| Message::Scrolled(viewport.bounds(), viewport.absolute_offset().y))
        .height(Fill);
    list.into()
}

fn folder_line(app: &App, items: &[usize]) -> String {
    let mut names: Vec<String> = Vec::new();
    for &index in items {
        if let Some(name) = app.photos[index].folder.file_name().map(|name| name.to_string_lossy().into_owned())
            && !names.contains(&name)
        {
            names.push(name);
        }
        if names.len() == 2 {
            break;
        }
    }
    names.join(" · ")
}

pub(super) fn periods<'a>(app: &'a App, shown: &[usize], monthly: bool) -> Element<'a, Message> {
    let width = app.content_width();
    let (columns, ratio) = if monthly { (3usize, 10.0 / 16.0) } else { (2, 8.4 / 16.0) };
    let gap = 20.0;
    let card_w = ((width - gap * (columns as f32 - 1.0)) / columns as f32).floor();
    let card_h = (card_w * ratio).floor();
    let cards: Vec<Element<'_, Message>> = library::periods(&app.photos, shown, monthly)
        .into_iter()
        .map(|period| {
            let title = match period.month {
                Some(month) => format!("{} {}", i18n::month(app.lang, month), period.year),
                None => period.year.to_string(),
            };
            let count = i18n::photos(app.lang, period.count);
            let subtitle = if monthly && !period.folders.is_empty() {
                format!("{} · {count}", period.folders.join(", "))
            } else {
                count
            };
            ui::cover_card(
                &app.paint,
                CoverCard {
                    pictures: vec![app.thumb(&app.photos[period.cover].path)],
                    width: card_w,
                    height: card_h,
                    title,
                    subtitle,
                    overlay: !monthly,
                    on_press: Some(Message::PeriodPressed(period.year, period.month)),
                    on_right: None,
                },
            )
        })
        .collect();
    let rows = wrapped(cards, columns, gap, if monthly { 24.0 } else { 20.0 });
    scrollable(container(rows).padding(Padding::from([SP4, SP5]))).height(Fill).into()
}

pub(super) fn trash(app: &App) -> Element<'_, Message> {
    let paint = app.paint;
    if app.trash.is_empty() {
        return ui::empty_state(&paint, Icon::Trash, app.t(Key::EmptyTrash), app.t(Key::EmptyTrashBody), None);
    }
    let (columns, side) = app.grid();
    let mut rows = Column::new().spacing(GAP);
    for chunk in app.trash.chunks(columns) {
        rows = rows.push(
            Row::with_children(chunk.iter().map(|item| {
                ui::photo_tile(
                    &paint,
                    Tile {
                        picture: app.thumb(&item.file),
                        side,
                        badge: None,
                        favourite: false,
                        picked: None,
                        on_press: Some(Message::TrashMenu(item.clone())),
                        on_right: Some(Message::TrashMenu(item.clone())),
                        label: "",
                    },
                )
            }))
            .spacing(GAP),
        );
    }
    let note = ui::text(app.t(Key::EmptyTrashBody), TextStyle::CALL).color(paint.fg_2());
    scrollable(column![note, rows].spacing(SP3).padding(Padding::from([SP4, SP5]))).height(Fill).into()
}
