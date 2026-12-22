use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::{App, Message, Place, Scale, ViewerEvent, ZOOM_IN_FROM, ZOOM_OUT_FROM, writable};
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
    app.message(Message::Tile(1));
    let trashed = Trashed { file: dir.join("x"), info: dir.join("y"), original: gone.path.clone() };
    app.message(Message::Trashed(vec![trashed], 1));
    assert_eq!(app.app().photos.len(), 3);
    let viewer = app.app().viewer.as_ref().expect("viewer stays");
    assert_eq!(viewer.list.len(), 3);
    assert!(viewer.current().is_some_and(|index| app.app().photos[index].path != gone.path));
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
    app.message(Message::Go(Place::Card(card)));
    assert_eq!(app.app().shown().len(), 1);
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
