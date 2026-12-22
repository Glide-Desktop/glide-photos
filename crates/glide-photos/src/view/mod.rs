mod albums;
mod dialogs;
mod grid;
mod header;
mod sidebar;

use glide_sdk::theme::TextStyle;
use glide_sdk::widget as ui;
use glide_sdk::window::{self, Side, side_corners};
use iced::widget::{Column, Row, Space, column, container, row, stack};
use iced::{Color, Element, Fill, Padding};

use crate::app::{App, Backdrop, Message, Place, Scale, ZOOM_SIDES};
use crate::formats::{Failure, Note};
use crate::i18n::{self, Key};
use crate::library::{self, Smart};
use dialogs::modal_view;
use grid::content;
use header::header;
use sidebar::sidebar;

pub use albums::smart_name;
pub use dialogs::{ALBUM_FIELD, dialog_motion, modal_frame};
pub use grid::{GAP, GRID_ID, GROUP_HEAD, group_height};
pub use header::more;

pub const SIDEBAR: f32 = 208.0;
pub const HEADER: f32 = window::HEADER;
pub const STATUS: f32 = 28.0;
pub const FILMSTRIP: f32 = 72.0;
pub const STAGE_MARGIN: f32 = 24.0;
pub const SEARCH_ID: &str = "glide-photos-search";

pub(crate) fn wrapped(
    cells: Vec<Element<'_, Message>>, columns: usize, gap: f32, line_gap: f32,
) -> Column<'_, Message> {
    let mut lines = Column::new().spacing(line_gap);
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        lines = lines.push(Row::with_children(cells.by_ref().take(columns)).spacing(gap));
    }
    lines
}

#[must_use]
pub fn view(app: &App) -> Element<'_, Message> {
    let base: Element<'_, Message> = if let Some(morph) = &app.morph {
        morph_view(app, morph)
    } else if app.editor.is_some() {
        crate::editor_view::view(app)
    } else if app.viewer.is_some() {
        crate::viewer_view::view(app)
    } else {
        browser(app)
    };
    let mut layers = vec![base];
    if !app.window.edge_to_edge() {
        layers.push(window::resize_handles(Message::Window));
    }
    if let Some(modal) = &app.modal {
        layers.push(modal_view(app, modal));
    }
    stack(layers).into()
}

fn morph_view<'a>(app: &'a App, morph: &'a crate::app::Morph) -> Element<'a, Message> {
    let progress = morph.progress(std::time::Instant::now());
    let rect = morph.rect(progress);
    let shade = morph.backdrop(progress);
    let corner = app.window.corner();
    let scrim = container(Space::new())
        .width(Fill)
        .height(Fill)
        .style(move |_| glide_sdk::glide_iced::style::rounded(Color { a: shade, ..ui::STAGE }, corner));
    let mut layers: Vec<Element<'_, Message>> = vec![browser(app), scrim.into()];
    if let Some(handle) = &morph.handle {
        let picture = iced::widget::image(handle.clone())
            .width(rect.width.max(1.0))
            .height(rect.height.max(1.0))
            .content_fit(iced::ContentFit::Cover);
        layers.push(
            container(picture)
                .padding(Padding { top: rect.y.max(0.0), left: rect.x.max(0.0), right: 0.0, bottom: 0.0 })
                .width(Fill)
                .height(Fill)
                .into(),
        );
    }
    iced::widget::opaque(stack(layers))
}

fn browser(app: &App) -> Element<'_, Message> {
    let paint = app.paint;
    let corner = app.window.corner();
    let shown = app.shown();
    let body = column![header(app), content(app, &shown), status(app, &shown)];
    ui::pane(
        paint.win_bg(),
        corner,
        row![
            sidebar(app),
            ui::vertical_separator(&paint),
            ui::pane(paint.view_bg(), side_corners(Side::Right, corner), body)
        ],
    )
    .into()
}

fn status<'a>(app: &'a App, shown: &[usize]) -> Element<'a, Message> {
    let paint = app.paint;
    let lang = app.lang;
    let left = if !app.scanned {
        app.t(Key::Indexing).to_string()
    } else if app.selecting {
        app.t(Key::SelectedOf)
            .replace("{n}", &i18n::number(app.selected.len()))
            .replace("{total}", &i18n::number(shown.len()))
    } else if app.place == Place::Albums {
        format!(
            "{} · {} {}",
            i18n::count(lang, app.prefs.albums.len(), [Key::AlbumsOne, Key::AlbumsFew, Key::AlbumsMany]),
            Smart::ALL.len(),
            app.t(Key::Smart)
        )
    } else if app.place == Place::Trash {
        i18n::photos(lang, app.trash.len())
    } else {
        let photos = format!(
            "{} {}",
            i18n::number(shown.len()),
            i18n::photos(lang, shown.len()).split_once(' ').map_or("", |(_, w)| w)
        );
        match app.scale {
            Scale::All => photos,
            Scale::Months => format!(
                "{} · {photos}",
                i18n::count(
                    lang,
                    library::periods(&app.photos, shown, true).len(),
                    [Key::MonthsOne, Key::MonthsFew, Key::MonthsMany]
                )
            ),
            Scale::Years => format!(
                "{} · {photos}",
                i18n::count(
                    lang,
                    library::periods(&app.photos, shown, false).len(),
                    [Key::YearsOne, Key::YearsFew, Key::YearsMany]
                )
            ),
        }
    };
    let mut right: Vec<Element<'_, Message>> = Vec::new();
    if app.selecting {
        right.push(ui::text(app.t(Key::SelectionHint), TextStyle::CAP).color(paint.fg_2()).into());
    } else if app.scale == Scale::All && !matches!(app.place, Place::Albums | Place::Trash) {
        right.push(ui::zoom_control(
            &paint,
            app.prefs.zoom,
            ZOOM_SIDES.len(),
            Message::Zoom,
            (app.t(Key::ZoomOut), app.t(Key::ZoomIn)),
        ));
    }
    ui::status_bar(
        &paint,
        vec![ui::text(left, TextStyle::CAP).color(paint.fg_2()).into()],
        right,
        side_corners(Side::BottomRight, app.window.corner()),
    )
}

pub fn failure_text(app: &App, failure: &Failure) -> String {
    match failure {
        Failure::Unsupported(name) => app.t(Key::Unsupported).replace("{f}", name),
        Failure::Unreadable(error) => error.clone(),
    }
}

pub fn note_text(app: &App, note: Option<Note>) -> Option<&'static str> {
    match note? {
        Note::EmbeddedPreview => Some(app.t(Key::Embedded)),
        Note::ToneMapped => Some(app.t(Key::ToneMapped)),
        Note::Converted => Some(app.t(Key::Converted)),
        Note::Partial => None,
    }
}

#[must_use]
pub const fn backdrop_colour(backdrop: Backdrop) -> Option<Color> {
    match backdrop {
        Backdrop::Checks => None,
        Backdrop::White => Some(Color::WHITE),
        Backdrop::Dark => Some(Color::BLACK),
    }
}
