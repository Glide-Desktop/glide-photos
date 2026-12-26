use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::{
    App, EditorEvent, Loaded, Message, Place, Render, Scale, Tool, ViewerEvent, ZOOM_IN_FROM, ZOOM_OUT_FROM,
    rows_between, writable,
};
use crate::library::{self, Filter as Chip, Photo, Smart};
use crate::trash::Trashed;

fn library(name: &str) -> (PathBuf, Vec<Photo>) {
    let dir = std::env::temp_dir().join(format!("glide-photos-app-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Камера")).unwrap();
    for (index, file) in ["a.png", "b.png", "Камера/c.png", "Screenshot 1.png"].iter().enumerate() {
        image::RgbImage::from_pixel(64, 48, image::Rgb([index as u8 * 60, 90, 30])).save(dir.join(file)).unwrap();
    }
    std::fs::write(dir.join("notes.txt"), b"not a photo").unwrap();
    let photos = library::scan(std::slice::from_ref(&dir));
    (dir, photos)
}

fn harness(photos: Vec<Photo>) -> glide_sdk::Harness<App> {
    let mut app =
        glide_sdk::Harness::<App>::new(crate::APP_ID, glide_sdk::Look::default(), iced::Size::new(1280.0, 800.0));
    app.message(Message::Scanned(photos));
    app
}

fn finish_motion(app: &mut glide_sdk::Harness<App>) {
    app.message(Message::Frame(Instant::now() + Duration::from_secs(5)));
}

#[test]
fn a_tile_morphs_into_the_viewer_and_back_into_the_same_tile() {
    let (dir, photos) = library("morph");
    let mut app = harness(photos);
    let tile = app.app().tile_rect(1, None).expect("tile in the grid");
    app.point_at(tile.center());
    app.message(Message::Tile(1));
    let morph = app.app().morph.clone().expect("opening morph");
    assert!(morph.opening);
    assert_eq!(morph.from, tile);
    assert_eq!(morph.rect(0.0), tile);
    assert_eq!(morph.rect(1.0), morph.to);
    let travel = (morph.to.center().x - tile.center().x).hypot(morph.to.center().y - tile.center().y);
    let scale = (morph.to.width / tile.width - 1.0).abs();
    assert!(travel >= 24.0 || scale >= 0.08, "scene content moves at least 24 px or scales 8 %");
    assert!(morph.backdrop(0.0) < 0.01 && (morph.backdrop(1.0) - 1.0).abs() < 1e-4);
    let _ = app.view();
    app.message(Message::Frame(morph.started));
    assert!(app.app().morph.is_some(), "a frame at the start keeps the morph");
    finish_motion(&mut app);
    assert!(app.app().morph.is_none() && app.app().viewer.is_some());
    app.message(Message::Viewer(ViewerEvent::Step(1)));
    app.message(Message::Viewer(ViewerEvent::Back));
    let back = app.app().morph.clone().expect("closing morph");
    assert!(!back.opening);
    assert_eq!(back.to, app.app().tile_rect(2, None).unwrap(), "it lands on the photo now shown");
    assert!((back.backdrop(0.0) - 1.0).abs() < 1e-4 && back.backdrop(1.0) < 0.01);
    assert!(app.app().viewer.is_some(), "the viewer stays until the morph ends");
    let _ = app.view();
    finish_motion(&mut app);
    assert!(app.app().viewer.is_none() && app.app().morph.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn going_deeper_zooms_in_going_up_zooms_out_and_steps_keep_their_direction() {
    let (dir, photos) = library("directions");
    let mut app = harness(photos);
    assert_eq!(app.app().scale_change.0, 0);
    app.message(Message::Scale(Scale::Years));
    assert_eq!(app.app().scale_change, (1, ZOOM_OUT_FROM));
    app.message(Message::Scale(Scale::Years));
    assert_eq!(app.app().scale_change.0, 1, "picking the same scale does not replay the zoom");
    app.message(Message::Scale(Scale::Months));
    assert_eq!(app.app().scale_change, (2, ZOOM_IN_FROM));
    let _ = app.view();
    app.message(Message::Scale(Scale::All));
    app.message(Message::Tile(1));
    app.message(Message::Viewer(ViewerEvent::Step(1)));
    assert_eq!(app.app().viewer.as_ref().unwrap().step, 1);
    app.message(Message::Viewer(ViewerEvent::Jump(0)));
    assert_eq!(app.app().viewer.as_ref().unwrap().step, -1);
    let _ = app.view();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_scanned_folder_fills_the_library_and_every_screen_builds() {
    let (dir, photos) = library("screens");
    assert_eq!(photos.len(), 4);
    let mut app = harness(photos);
    assert_eq!(app.app().shown().len(), 4);
    let (columns, side) = app.app().grid();
    assert!(columns >= 4 && side > 80.0);
    for scale in [Scale::Years, Scale::Months, Scale::All] {
        app.message(Message::Scale(scale));
        let _ = app.view();
    }
    for place in [Place::Favourites, Place::Albums, Place::Smart(Smart::Screenshots), Place::Trash, Place::Library] {
        app.message(Message::Go(place));
        let _ = app.view();
    }
    app.message(Message::Go(Place::Smart(Smart::Screenshots)));
    assert_eq!(app.app().shown().len(), 1);
    app.message(Message::Go(Place::Folder(dir.join("Камера"))));
    assert_eq!(app.app().shown().len(), 1);
    app.message(Message::Go(Place::Library));
    app.message(Message::Query("zzz".into()));
    assert!(app.app().shown().is_empty());
    let _ = app.view();
    app.message(Message::ClearQuery);
    app.message(Message::Chip(Chip::Kind(Smart::Screenshots)));
    assert_eq!(app.app().shown().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tiles_open_the_viewer_and_selection_mode_picks_instead() {
    let (dir, photos) = library("viewer");
    let mut app = harness(photos);
    app.message(Message::Tile(1));
    let viewer = app.app().viewer.as_ref().expect("viewer");
    assert_eq!((viewer.at, viewer.list.len()), (1, 4));
    app.message(Message::Viewer(ViewerEvent::Step(1)));
    assert_eq!(app.app().viewer.as_ref().unwrap().at, 2);
    app.message(Message::Viewer(ViewerEvent::Step(10)));
    assert_eq!(app.app().viewer.as_ref().unwrap().at, 3);
    app.message(Message::Viewer(ViewerEvent::ToggleInfo));
    let _ = app.view();
    app.message(Message::Viewer(ViewerEvent::Back));
    finish_motion(&mut app);
    assert!(app.app().viewer.is_none());
    app.message(Message::StartSelect);
    app.message(Message::Tile(0));
    app.message(Message::Tile(2));
    assert_eq!(app.app().selected.len(), 2);
    assert!(app.app().viewer.is_none());
    let _ = app.view();
    app.message(Message::Tile(2));
    assert_eq!(app.app().selected.len(), 1);
    app.message(Message::EndSelect);
    assert!(app.app().selected.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_album_takes_the_photos_it_was_made_for() {
    let (dir, photos) = library("album");
    let first = photos[0].path.clone();
    let mut app = harness(photos);
    app.message(Message::AskNewAlbum(vec![first.clone()]));
    let _ = app.view();
    app.message(Message::CreateAlbum);
    assert!(app.app().modal.is_some());
    app.message(Message::AlbumName("Карпати".into()));
    app.message(Message::CreateAlbum);
    assert!(app.app().modal.is_none());
    let album = app.app().prefs.albums.last().expect("album");
    assert_eq!((album.name.as_str(), album.photos.as_slice()), ("Карпати", std::slice::from_ref(&first)));
    let index = app.app().prefs.albums.len() - 1;
    app.message(Message::Go(Place::Album(index)));
    assert_eq!(app.app().shown().len(), 1);
    app.message(Message::Favourite(vec![first], true));
    app.message(Message::Go(Place::Favourites));
    assert_eq!(app.app().shown().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trashed_photos_leave_the_library_and_the_viewer_moves_on() {
    let (dir, photos) = library("trash");
    let gone = photos[1].clone();
    let mut app = harness(photos);
    app.message(Message::Favourite(vec![gone.path.clone()], true));
    app.message(Message::Tile(1));
    app.message(Message::Caption("Озеро".into()));
    let trashed = Trashed { file: dir.join("x"), info: dir.join("y"), original: gone.path.clone() };
    app.message(Message::Trashed(vec![trashed], 1));
    assert_eq!(app.app().photos.len(), 3);
    let viewer = app.app().viewer.as_ref().expect("viewer stays");
    assert_eq!(viewer.list.len(), 3);
    assert!(viewer.current().is_some_and(|index| app.app().photos[index].path != gone.path));
    let prefs = &app.app().prefs;
    assert!(prefs.is_favourite(&gone.path) && prefs.captions.contains_key(&gone.path), "undo brings them back");
    app.message(Message::Purged(vec![gone.path.clone()]));
    let prefs = &app.app().prefs;
    assert!(!prefs.is_favourite(&gone.path) && !prefs.captions.contains_key(&gone.path));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_rescan_keeps_the_viewer_on_the_same_photo_and_cards_add_to_the_library() {
    let (dir, photos) = library("rescan");
    let first = photos[0].path.clone();
    let mut app = harness(photos.clone());
    app.message(Message::Tile(2));
    let current = |app: &glide_sdk::Harness<App>| {
        let viewer = app.app().viewer.as_ref().unwrap();
        app.app().photos[viewer.current().unwrap()].path.clone()
    };
    let watched = current(&app);
    let shorter: Vec<Photo> = photos.iter().filter(|photo| photo.path != first).cloned().collect();
    std::fs::remove_file(&first).unwrap();
    app.message(Message::Scanned(shorter));
    let _ = app.view();
    assert_eq!(current(&app), watched);
    assert_eq!(app.app().viewer.as_ref().unwrap().list.len(), 3);
    app.message(Message::Viewer(ViewerEvent::Back));
    finish_motion(&mut app);
    let card = dir.join("card/DCIM");
    std::fs::create_dir_all(&card).unwrap();
    image::RgbImage::new(8, 8).save(card.join("IMG_0001.png")).unwrap();
    let found = library::scan(std::slice::from_ref(&card));
    app.message(Message::CardScanned(found));
    assert_eq!(app.app().photos.len(), 4);
    assert_eq!(app.app().shown().len(), 3, "a card is no part of the library");
    app.message(Message::Go(Place::Card(card.clone())));
    assert_eq!(app.app().shown().len(), 1);
    let library = photos.into_iter().filter(|photo| photo.path != first).collect();
    app.message(Message::Scanned(library));
    assert_eq!(app.app().shown().len(), 1, "a rescan keeps the card");
    let poll = app.app().card_poll;
    let mounted = library::Card { mount: dir.join("card"), label: "card".into(), dcim: card.clone() };
    app.message(Message::Cards(poll, vec![(mounted, 1)]));
    assert_eq!((app.app().place.clone(), app.app().shown().len()), (Place::Card(card), 1));
    app.message(Message::Cards(poll - 1, Vec::new()));
    assert_eq!(app.app().cards.len(), 1, "an older answer is ignored");
    app.message(Message::Cards(poll, Vec::new()));
    assert_eq!((app.app().place.clone(), app.app().photos.len()), (Place::Library, 3));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rows_outside_the_window_are_left_out_and_a_short_result_is_never_blank() {
    assert_eq!(rows_between(10, 98.0, -50.0, 250.0), 0..3);
    assert_eq!(rows_between(10, 98.0, 100.0, 300.0), 1..3);
    assert_eq!(rows_between(10, 98.0, 5000.0, 6000.0), 10..10);
    assert_eq!(rows_between(0, 98.0, -50.0, 250.0), 0..0);
    let (dir, photos) = library("window");
    let day = photos[0].clone();
    let many = (0..2000).map(|n| Photo { path: dir.join(format!("{n}.png")), ..day.clone() }).collect();
    let mut app = harness(many);
    let (columns, side) = app.app().grid();
    let tiles = |app: &App| app.sections(0.0).0.iter().map(|section| section.rows.len()).sum::<usize>();
    assert!(tiles(app.app()) <= (800.0 / side) as usize + 2, "one big day builds only the rows in view");
    assert!(app.app().working.len() <= 3 * 16);
    let _ = app.view();
    app.message(Message::Scrolled(iced::Rectangle::with_size(iced::Size::new(1000.0, 700.0)), 90_000.0));
    let last = app.app().sections(0.0).0.pop().unwrap();
    assert_eq!(last.rows.end, 2000_usize.div_ceil(columns), "the end of the day is shown at the end of the page");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_few_hits_stay_in_view_when_the_page_was_scrolled_far() {
    let (dir, photos) = library("short");
    let mut app = harness(photos);
    app.message(Message::Query("png".into()));
    app.app_mut().scroll = 5000.0;
    let (sections, below) = app.app().sections(0.0);
    assert_eq!((sections.len(), sections[0].rows.clone()), (1, 0..1));
    assert!(below < f32::EPSILON);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unfinished_thumbnails_are_asked_for_again() {
    let (dir, photos) = library("thumbs");
    let path = photos[0].path.clone();
    let mut app = harness(photos);
    assert_eq!((app.app().thumb_jobs, app.app().working.len()), (2, 4));
    app.message(Message::Thumbs(vec![(path.clone(), Some(crate::thumbs::Thumb::Failed))]));
    assert!(app.app().thumbs.contains_key(&path) && !app.app().working.contains_key(&path));
    let next = app.app().photos[1].path.clone();
    app.message(Message::Thumbs(vec![(next.clone(), None)]));
    assert!(!app.app().thumbs.contains_key(&next) && app.app().working.contains_key(&next));
    app.message(Message::Rotated(vec![path.clone()], 1));
    assert!(!app.app().thumbs.contains_key(&path) && app.app().working.contains_key(&path));
    let old = |path: &PathBuf| Message::Thumbs(vec![(path.clone(), Some(crate::thumbs::Thumb::Failed))]);
    app.message(Message::Rotated(vec![next.clone()], 1));
    app.message(old(&next));
    assert!(!app.app().thumbs.contains_key(&next), "a thumbnail from before the turn is not kept");
    app.message(old(&next));
    assert!(app.app().thumbs.contains_key(&next));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_clock_runs_only_while_the_viewer_has_controls_to_hide() {
    let (dir, photos) = library("clock");
    let mut app = harness(photos);
    assert!(!app.app().ticking());
    app.message(Message::Tile(1));
    assert!(app.app().ticking());
    app.message(Message::Tick);
    app.app_mut().viewer.as_mut().unwrap().moved = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
    app.message(Message::Tick);
    assert!(!app.app().viewer.as_ref().unwrap().chrome && !app.app().ticking());
    app.message(Message::Viewer(ViewerEvent::NextFrame));
    app.message(Message::Viewer(ViewerEvent::Moved));
    assert!(!app.app().ticking(), "neither a new frame nor a pointer at rest shows the controls");
    app.point_at(iced::Point::new(40.0, 50.0));
    app.message(Message::Viewer(ViewerEvent::Moved));
    assert!(app.app().viewer.as_ref().unwrap().chrome && app.app().ticking());
    app.message(Message::Viewer(ViewerEvent::ToggleInfo));
    assert!(!app.app().ticking());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_photo_outside_the_shown_ones_opens_on_its_own() {
    let (dir, photos) = library("hidden");
    let hidden = photos.iter().position(|photo| photo.name != "a.png").unwrap();
    let mut app = harness(photos);
    app.message(Message::Query("a.png".into()));
    app.message(Message::Open(hidden));
    let viewer = app.app().viewer.as_ref().unwrap();
    assert_eq!((viewer.at, viewer.list.as_slice()), (0, [hidden].as_slice()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_shift_click_selects_from_the_same_photo_after_the_library_changed() {
    let (dir, photos) = library("anchor");
    let mut app = harness(photos.clone());
    app.message(Message::StartSelect);
    app.message(Message::Tile(1));
    let newer = Photo { path: dir.join("new.png"), modified: u64::MAX, minute: 1440, ..photos[0].clone() };
    app.message(Message::Scanned(photos.iter().cloned().chain([newer]).collect()));
    app.app_mut().modifiers = iced::keyboard::Modifiers::SHIFT;
    app.message(Message::Tile(3));
    let picked: Vec<_> = app.app().selected.iter().cloned().collect();
    let mut expected = vec![photos[1].path.clone(), photos[2].path.clone()];
    expected.sort();
    assert_eq!(picked, expected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_editor_renders_one_edit_at_a_time_and_ends_on_the_last_one() {
    let (dir, photos) = library("render");
    let mut app = harness(photos);
    app.message(Message::Tile(1));
    let _ = app.app_mut().open_editor();
    let generation = app.app().editor.as_ref().unwrap().generation;
    let source = std::sync::Arc::new(image::RgbaImage::new(4, 4));
    app.message(Message::EditSource(generation, Some((source, Vec::new()))));
    let state = |app: &glide_sdk::Harness<App>| {
        let editor = app.app().editor.as_ref().unwrap();
        (editor.rendering, editor.outdated, editor.preview.is_some())
    };
    assert_eq!(state(&app), (true, false, false));
    app.message(Message::Editor(EditorEvent::Tilt(3.0)));
    app.message(Message::Editor(EditorEvent::Tilt(4.0)));
    assert_eq!(state(&app), (true, true, false));
    let handle = iced::widget::image::Handle::from_rgba(1, 1, vec![0; 4]);
    let render = Render { preview: (handle, (1, 1)), framed: None, bins: [[0; crate::edit::BINS]; 3] };
    app.message(Message::Rendered(generation, Box::new(render.clone())));
    assert_eq!(state(&app), (true, false, true), "the result shows while the last edit renders");
    app.message(Message::Rendered(generation, Box::new(render)));
    assert_eq!(state(&app), (false, false, true));
    app.message(Message::Editor(EditorEvent::Tool(Tool::Crop)));
    assert_eq!(state(&app), (true, false, true));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_edited_copy_follows_its_source_in_the_viewer_and_joins_its_albums() {
    let (dir, photos) = library("copy");
    let source = photos[1].path.clone();
    let mut app = harness(photos);
    app.message(Message::AskNewAlbum(vec![source.clone()]));
    app.message(Message::AlbumName("Карпати".into()));
    app.message(Message::CreateAlbum);
    let album = app.app().prefs.albums.len() - 1;
    app.message(Message::Go(Place::Album(album)));
    app.message(Message::Open(1));
    let _ = app.app_mut().open_editor();
    let copy = dir.join("copy.png");
    std::fs::copy(&source, &copy).unwrap();
    app.message(Message::Saved(Ok(copy.clone()), false));
    assert_eq!(app.app().prefs.albums[album].photos, [source.clone(), copy.clone()]);
    let viewer = app.app().viewer.as_ref().unwrap();
    let listed: Vec<_> = viewer.list.iter().map(|&i| app.app().photos[i].path.clone()).collect();
    assert_eq!((viewer.at, listed), (1, vec![source, copy]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_exposure_ends_on_the_last_value_and_old_pictures_are_dropped() {
    let (dir, photos) = library("exposure");
    let path = photos[1].path.clone();
    let mut app = harness(photos);
    app.message(Message::Tile(1));
    let handle = || iced::widget::image::Handle::from_rgba(1, 1, vec![0; 4]);
    let hdr = std::sync::Arc::new(image::Rgba32FImage::new(1, 1));
    let loaded = Loaded {
        path,
        handle: handle(),
        frames: Vec::new(),
        size: (1, 1),
        pages: 1,
        note: None,
        hdr: Some(hdr.clone()),
        camera: crate::formats::Camera::default(),
        transparent: false,
    };
    let generation = app.app().viewer.as_ref().unwrap().generation;
    app.message(Message::Decoded(generation, Ok(Box::new(loaded))));
    app.message(Message::Viewer(ViewerEvent::Exposure(1.0)));
    app.message(Message::Viewer(ViewerEvent::Exposure(2.0)));
    let toning = |app: &glide_sdk::Harness<App>| app.app().viewer.as_ref().unwrap().toning;
    assert!(toning(&app));
    let other = std::sync::Arc::new(image::Rgba32FImage::new(1, 1));
    app.message(Message::Exposed(other, 2.0, handle()));
    app.message(Message::Exposed(hdr.clone(), 1.0, handle()));
    assert!(toning(&app), "the last value is still to come");
    let last = handle();
    app.message(Message::Exposed(hdr, 2.0, last.clone()));
    assert!(!toning(&app));
    let shown = app.app().viewer.as_ref().and_then(|viewer| viewer.loaded.as_ref()).unwrap();
    assert_eq!(shown.handle.id(), last.id());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn writable_formats_are_the_ones_copies_and_rotation_can_replace() {
    let (dir, photos) = library("writable");
    assert!(photos.iter().all(writable));
    let svg = dir.join("v.svg");
    std::fs::write(&svg, "<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>").unwrap();
    let vector = library::read_photo(&svg, 0).unwrap();
    assert!(!writable(&vector));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zooming_into_a_vector_picture_draws_it_again_only_when_it_gets_too_coarse() {
    let (dir, mut photos) = library("sharpen");
    let svg = dir.join("v.svg");
    std::fs::write(&svg, "<svg xmlns='http://www.w3.org/2000/svg' width='100' height='50'/>").unwrap();
    photos.push(library::read_photo(&svg, 0).unwrap());
    let mut app = harness(photos);
    let index = app.app().photos.iter().position(|photo| photo.path == svg).unwrap();
    app.message(Message::Open(index));
    let state = |app: &glide_sdk::Harness<App>| {
        let viewer = app.app().viewer.as_ref().unwrap();
        (viewer.generation, viewer.density)
    };
    let (generation, density) = state(&app);
    let picture = Loaded {
        path: svg,
        handle: iced::widget::image::Handle::from_rgba(1, 1, vec![0; 4]),
        frames: Vec::new(),
        size: (100, 50),
        pages: 1,
        note: None,
        hdr: None,
        camera: crate::formats::Camera::default(),
        transparent: true,
    };
    app.message(Message::Decoded(generation, Ok(Box::new(picture))));
    app.message(Message::Viewer(ViewerEvent::ZoomOut));
    assert_eq!(state(&app), (generation, density));
    app.message(Message::Viewer(ViewerEvent::ZoomIn));
    app.message(Message::Viewer(ViewerEvent::ZoomIn));
    assert_eq!(state(&app), (generation + 1, density * 2.0));
    app.message(Message::Viewer(ViewerEvent::ZoomIn));
    assert_eq!(state(&app), (generation + 1, density * 2.0), "still sharp enough");
    let _ = std::fs::remove_dir_all(&dir);
}
