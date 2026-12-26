use std::io::{BufReader, Cursor};
use std::path::Path;

use image::{DynamicImage, ImageDecoder, ImageReader};

#[must_use]
pub fn orientation(path: &Path) -> u32 {
    exif(path).map_or(1, |exif| orientation_in(&exif))
}

#[must_use]
pub fn orientation_in(exif: &exif::Exif) -> u32 {
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|field| field.value.get_uint(0)).unwrap_or(1)
}

#[must_use]
pub const fn oriented_size((width, height): (u32, u32), orientation: u32) -> (u32, u32) {
    if matches!(orientation, 5..=8) { (height, width) } else { (width, height) }
}

/// What a photo carries besides pixels, so that a rewritten file can keep it.
#[derive(Debug, Clone, Default)]
pub struct Carried {
    pub exif: Option<Vec<u8>>,
    pub icc: Option<Vec<u8>>,
}

impl Carried {
    /// The EXIF comes without its orientation, because rewritten pixels are already upright.
    #[must_use]
    pub fn of(path: &Path) -> Self {
        let reader = ImageReader::open(path).ok().and_then(|reader| reader.with_guessed_format().ok());
        let Some(mut decoder) = reader.and_then(|reader| reader.into_decoder().ok()) else {
            return Self::default();
        };
        let mut exif = decoder.exif_metadata().ok().flatten();
        if let Some(exif) = exif.as_mut() {
            set_orientation(exif, 1);
        }
        Self { exif, icc: decoder.icc_profile().ok().flatten() }
    }
}

/// Changes the orientation inside a raw EXIF block; `false` when the block has none.
fn set_orientation(exif: &mut [u8], value: u16) -> bool {
    let little = exif.starts_with(b"II");
    let short = |exif: &[u8], at: usize| {
        let bytes = exif.get(at..at + 2)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) })
    };
    let Some(Ok(offset)) = exif.get(4..8).map(<[u8; 4]>::try_from) else {
        return false;
    };
    let ifd = if little { u32::from_le_bytes(offset) } else { u32::from_be_bytes(offset) } as usize;
    let Some(count) = short(exif, ifd) else {
        return false;
    };
    for entry in (0..usize::from(count)).map(|index| ifd + 2 + index * 12) {
        if short(exif, entry) == Some(0x0112)
            && let Some(slot) = exif.get_mut(entry + 8..entry + 10)
        {
            slot.copy_from_slice(&if little { value.to_le_bytes() } else { value.to_be_bytes() });
            return true;
        }
    }
    false
}

/// The same JPEG shown at another orientation, with its pixels untouched.
///
/// `None` when the file is no plain JPEG or its EXIF has no room for an orientation.
#[must_use]
pub fn reoriented_jpeg(bytes: &[u8], value: u16) -> Option<Vec<u8>> {
    const EXIF: &[u8] = b"Exif\0\0";
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    while bytes.get(at) == Some(&0xFF) && matches!(bytes.get(at + 1)?, 0xE0..=0xEF | 0xFE) {
        let length = usize::from(u16::from_be_bytes(bytes.get(at + 2..at + 4)?.try_into().ok()?));
        let body = at + 4..at + 2 + length;
        if bytes[at + 1] == 0xE1 && bytes.get(body.clone())?.starts_with(EXIF) {
            let mut out = bytes.to_vec();
            return set_orientation(&mut out[body.start + EXIF.len()..body.end], value).then_some(out);
        }
        at += 2 + length;
    }
    let mut block = b"\xFF\xE1\0\x22Exif\0\0MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
    block.extend(value.to_be_bytes());
    block.extend([0; 6]);
    // After a JFIF header, which some readers insist on finding first.
    let slot = if bytes.get(2..4) == Some(&[0xFF, 0xE0]) {
        4 + usize::from(u16::from_be_bytes(bytes.get(4..6)?.try_into().ok()?))
    } else {
        2
    };
    Some([bytes.get(..slot)?, &block, bytes.get(slot..)?].concat())
}

/// The orientation that shows a photo turned `turns` quarter turns clockwise from how it looks now.
#[must_use]
pub fn turned_orientation(orientation: u32, turns: u8) -> u16 {
    let quarter = |orientation: u16| match orientation {
        2 => 7,
        3 => 8,
        4 => 5,
        5 => 2,
        6 => 3,
        7 => 4,
        8 => 1,
        _ => 6,
    };
    let start = u16::try_from(orientation).unwrap_or(1);
    (0..turns % 4).fold(start, |orientation, _| quarter(orientation))
}

#[must_use]
pub fn oriented(image: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        2 => image.fliph(),
        3 => image.rotate180(),
        4 => image.flipv(),
        5 => image.rotate90().fliph(),
        6 => image.rotate90(),
        7 => image.rotate270().fliph(),
        8 => image.rotate270(),
        _ => image,
    }
}

#[must_use]
pub fn exif(path: &Path) -> Option<exif::Exif> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    exif::Reader::new().read_from_container(&mut reader).ok()
}

#[must_use]
pub fn exif_from_bytes(bytes: &[u8]) -> Option<exif::Exif> {
    exif::Reader::new().read_from_container(&mut Cursor::new(bytes)).ok()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Camera {
    pub model: Option<String>,
    pub aperture: Option<String>,
    pub exposure: Option<f64>,
    pub iso: Option<String>,
    pub focal: Option<u32>,
    pub taken: Option<(i32, u32, u32, u32, u32)>,
    pub gps: Option<(f64, f64)>,
}

#[must_use]
pub fn camera(exif: &exif::Exif) -> Camera {
    let field = |tag| exif.get_field(tag, exif::In::PRIMARY);
    let rational = |tag| match field(tag).map(|field| &field.value) {
        Some(exif::Value::Rational(values)) => values.first().map(|value| (value.num, value.denom)),
        _ => None,
    };
    let text = |tag| field(tag).map(|field| field.display_value().to_string().trim_matches('"').trim().to_string());
    let model = text(exif::Tag::Model).filter(|value| !value.is_empty());
    let aperture = rational(exif::Tag::FNumber).filter(|(_, d)| *d != 0).map(|(n, d)| {
        let value = f64::from(n) / f64::from(d);
        format!("ƒ/{}", trim(value))
    });
    let exposure = rational(exif::Tag::ExposureTime).filter(|(_, d)| *d != 0).map(|(n, d)| f64::from(n) / f64::from(d));
    let iso =
        field(exif::Tag::PhotographicSensitivity).and_then(|field| field.value.get_uint(0)).map(|v| format!("ISO {v}"));
    let focal = rational(exif::Tag::FocalLengthIn35mmFilm)
        .or_else(|| rational(exif::Tag::FocalLength))
        .filter(|(_, d)| *d != 0)
        .map(|(n, d)| (f64::from(n) / f64::from(d)).round() as u32)
        .or_else(|| field(exif::Tag::FocalLengthIn35mmFilm).and_then(|field| field.value.get_uint(0)));
    let taken =
        text(exif::Tag::DateTimeOriginal).or_else(|| text(exif::Tag::DateTime)).and_then(|value| parse_stamp(&value));
    let gps = gps(exif);
    Camera { model, aperture, exposure, iso, focal, taken, gps }
}

#[must_use]
pub fn trim(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded - rounded.trunc()).abs() < f64::EPSILON {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded:.1}")
    }
}

#[must_use]
pub fn parse_stamp(value: &str) -> Option<(i32, u32, u32, u32, u32)> {
    let digits: Vec<u32> = value
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .take(5)
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let [year, month, day, hour, minute] = digits[..] else {
        return None;
    };
    ((1..=12).contains(&month) && (1..=31).contains(&day) && year > 1800 && hour < 24 && minute < 60).then_some((
        year as i32,
        month,
        day,
        hour,
        minute,
    ))
}

fn gps(exif: &exif::Exif) -> Option<(f64, f64)> {
    let degrees = |tag| match &exif.get_field(tag, exif::In::PRIMARY)?.value {
        exif::Value::Rational(values) if values.len() >= 3 => {
            let part = |index: usize| values[index].to_f64();
            Some(part(0) + part(1) / 60.0 + part(2) / 3600.0)
        }
        _ => None,
    };
    let reference = |tag| exif.get_field(tag, exif::In::PRIMARY).map(|field| field.display_value().to_string());
    let mut lat = degrees(exif::Tag::GPSLatitude)?;
    let mut lon = degrees(exif::Tag::GPSLongitude)?;
    if reference(exif::Tag::GPSLatitudeRef).is_some_and(|value| value.contains('S')) {
        lat = -lat;
    }
    if reference(exif::Tag::GPSLongitudeRef).is_some_and(|value| value.contains('W')) {
        lon = -lon;
    }
    Some((lat, lon))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_orientation_matches_turning_the_picture() {
        let image =
            DynamicImage::ImageRgba8(image::RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8, y as u8, 0, 255])));
        for start in 1..=8 {
            for turns in 0..4 {
                let expected = (0..turns).fold(oriented(image.clone(), start), |image, _| image.rotate90());
                let got = oriented(image.clone(), turned_orientation(start, turns).into());
                assert_eq!(got, expected, "orientation {start}, {turns} turns");
            }
        }
    }

    #[test]
    fn a_jpeg_is_turned_without_touching_its_pixels() {
        let mut jpeg = Vec::new();
        image::RgbImage::new(16, 8).write_to(&mut Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap();
        let of = |bytes: &[u8]| {
            let exif = exif_from_bytes(bytes)?;
            exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?.value.get_uint(0)
        };
        assert_eq!(of(&jpeg), None);
        let turned = reoriented_jpeg(&jpeg, 6).unwrap();
        assert_eq!(of(&turned), Some(6));
        let again = reoriented_jpeg(&turned, 3).unwrap();
        assert_eq!((of(&again), again.len()), (Some(3), turned.len()));
        assert_eq!(image::load_from_memory(&again).unwrap(), image::load_from_memory(&jpeg).unwrap());
        assert_eq!(reoriented_jpeg(b"\x89PNG", 6), None);
        let mut little = b"II\x2A\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x08\0\0\0\0\0\0\0".to_vec();
        assert!(set_orientation(&mut little, 1));
        assert_eq!(little[18..20], [1, 0]);
    }
}
