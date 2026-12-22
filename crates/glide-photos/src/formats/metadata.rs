use std::io::{BufReader, Cursor};
use std::path::Path;

use image::DynamicImage;

#[must_use]
pub fn orientation(path: &Path) -> u32 {
    exif(path)
        .and_then(|exif| exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?.value.get_uint(0))
        .unwrap_or(1)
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
    pub exposure: Option<String>,
    pub iso: Option<String>,
    pub focal: Option<String>,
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
    let exposure = rational(exif::Tag::ExposureTime).filter(|(_, d)| *d != 0).map(|(n, d)| {
        if n == 0 {
            "0".into()
        } else if n >= d {
            format!("{} с", trim(f64::from(n) / f64::from(d)))
        } else {
            format!("1/{}", (f64::from(d) / f64::from(n)).round())
        }
    });
    let iso =
        field(exif::Tag::PhotographicSensitivity).and_then(|field| field.value.get_uint(0)).map(|v| format!("ISO {v}"));
    let focal = rational(exif::Tag::FocalLengthIn35mmFilm)
        .or_else(|| rational(exif::Tag::FocalLength))
        .filter(|(_, d)| *d != 0)
        .map(|(n, d)| format!("{} мм", (f64::from(n) / f64::from(d)).round()))
        .or_else(|| {
            field(exif::Tag::FocalLengthIn35mmFilm).and_then(|field| field.value.get_uint(0)).map(|v| format!("{v} мм"))
        });
    let taken =
        text(exif::Tag::DateTimeOriginal).or_else(|| text(exif::Tag::DateTime)).and_then(|value| parse_stamp(&value));
    let gps = gps(exif);
    Camera { model, aperture, exposure, iso, focal, taken, gps }
}

fn trim(value: f64) -> String {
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
