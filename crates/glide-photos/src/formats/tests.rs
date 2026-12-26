use std::io::Cursor;
use std::path::Path;

use image::{DynamicImage, ImageFormat, Rgba32FImage};

use super::{Family, Request, decode, embedded_preview, of, parse_stamp, reoriented_jpeg, tone_map};

#[test]
fn extensions_map_to_families_case_insensitively() {
    assert_eq!(of(Path::new("a.JPG")).map(|f| f.family), Some(Family::Raster));
    assert_eq!(of(Path::new("a.nef")).map(|f| f.family), Some(Family::Raw));
    assert_eq!(of(Path::new("a.svg")).map(|f| f.family), Some(Family::Vector));
    assert_eq!(of(Path::new("a.exr")).map(|f| f.family), Some(Family::Hdr));
    assert_eq!(of(Path::new("a.heic")).map(|f| f.family), Some(Family::Unsupported));
    assert_eq!(of(Path::new("a.txt")), None);
}

#[test]
fn exif_stamps_parse_with_any_separators_and_reject_nonsense() {
    assert_eq!(parse_stamp("2026:11:02 14:32:07"), Some((2026, 11, 2, 14, 32)));
    assert_eq!(parse_stamp("2026-11-02T14:32"), Some((2026, 11, 2, 14, 32)));
    assert_eq!(parse_stamp("0000:00:00 00:00:00"), None);
}

#[test]
fn the_largest_embedded_jpeg_is_the_raw_preview() {
    let small = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(32, 24, image::Rgb([200, 10, 10])));
    let large = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(320, 240, image::Rgb([10, 200, 10])));
    let jpeg = |image: &DynamicImage| {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, ImageFormat::Jpeg).unwrap();
        out.into_inner()
    };
    let mut file = b"II*\0fake raw header".to_vec();
    file.extend(jpeg(&small));
    file.extend([0u8; 64]);
    file.extend(jpeg(&large));
    file.extend([0u8; 16]);
    let preview = embedded_preview(&file).unwrap();
    assert_eq!((preview.width(), preview.height()), (320, 240));
    assert!(embedded_preview(b"no jpeg here").is_none());
}

#[test]
fn tone_mapping_is_monotonic_and_exposure_brightens() {
    let mut image = Rgba32FImage::new(2, 1);
    image.put_pixel(0, 0, image::Rgba([0.2, 0.2, 0.2, 1.0]));
    image.put_pixel(1, 0, image::Rgba([4.0, 4.0, 4.0, 1.0]));
    let normal = tone_map(&image, 0.0);
    let bright = tone_map(&image, 1.0);
    assert!(normal.get_pixel(0, 0).0[0] < normal.get_pixel(1, 0).0[0]);
    assert!(bright.get_pixel(0, 0).0[0] > normal.get_pixel(0, 0).0[0]);
}

#[test]
fn a_turned_photo_has_the_size_it_is_shown_at() {
    let path = std::env::temp_dir().join(format!("glide-photos-turned-{}.jpg", std::process::id()));
    let mut jpeg = Cursor::new(Vec::new());
    image::RgbImage::new(64, 32).write_to(&mut jpeg, ImageFormat::Jpeg).unwrap();
    std::fs::write(&path, reoriented_jpeg(&jpeg.into_inner(), 6).unwrap()).unwrap();
    let format = of(&path).unwrap();
    let request =
        Request { path: &path, format, max_side: Some(16), page: 0, animate: false, density: None, stop: &|| false };
    let decoded = decode(&request).unwrap();
    assert_eq!((decoded.size, decoded.image.dimensions()), ((32, 64), (8, 16)));
    assert_eq!(crate::library::read_photo(&path, 0).unwrap().dims, Some((32, 64)));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_vector_picture_is_drawn_as_sharp_as_asked_and_with_its_text() {
    let path = std::env::temp_dir().join(format!("glide-photos-vector-{}.svg", std::process::id()));
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'>\
               <text x='2' y='16' font-size='16' font-family='sans-serif'>Aa</text></svg>";
    std::fs::write(&path, svg).unwrap();
    let format = of(&path).unwrap();
    let draw = |density| {
        let request =
            Request { path: &path, format, max_side: Some(400), page: 0, animate: false, density, stop: &|| false };
        decode(&request).unwrap()
    };
    assert_eq!(draw(None).image.dimensions(), (400, 200));
    let sharp = draw(Some(2.0));
    assert_eq!((sharp.size, sharp.image.dimensions()), ((40, 20), (80, 40)));
    assert_eq!(draw(Some(64.0)).image.dimensions(), (400, 200));
    if !super::decode::fonts().is_empty() {
        assert!(sharp.image.pixels().any(|pixel| pixel.0[3] > 0), "the text is drawn");
    }
    let _ = std::fs::remove_file(&path);
}
