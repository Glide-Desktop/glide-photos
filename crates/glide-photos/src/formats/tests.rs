use std::io::Cursor;
use std::path::Path;

use image::{DynamicImage, ImageFormat, Rgba32FImage};

use super::{Family, embedded_preview, of, parse_stamp, tone_map};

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
