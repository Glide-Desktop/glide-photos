mod decode;
mod metadata;
#[cfg(test)]
mod tests;

use std::io::{BufReader, Read};
use std::path::Path;

use image::{AnimationDecoder, ImageFormat};

pub use decode::{
    Decoded, Failure, Frame, Note, Request, converters, decode, embedded_preview, external_available, tone_map,
};
pub use metadata::{
    Camera, Carried, camera, exif, exif_from_bytes, orientation, orientation_in, oriented, oriented_size, parse_stamp,
    reoriented_jpeg, trim, turned_orientation,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    Raster,
    Raw,
    Vector,
    Hdr,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub family: Family,
    pub name: &'static str,
}

const RASTER: &[(&str, &str)] = &[
    ("jpg", "JPEG"),
    ("jpeg", "JPEG"),
    ("jpe", "JPEG"),
    ("jfif", "JPEG"),
    ("png", "PNG"),
    ("apng", "PNG"),
    ("gif", "GIF"),
    ("webp", "WebP"),
    ("bmp", "BMP"),
    ("ico", "ICO"),
    ("tif", "TIFF"),
    ("tiff", "TIFF"),
    ("tga", "TGA"),
    ("pbm", "PNM"),
    ("pgm", "PNM"),
    ("ppm", "PNM"),
    ("pnm", "PNM"),
    ("pam", "PNM"),
    ("qoi", "QOI"),
    ("dds", "DDS"),
];

const RAW: &[&str] = &[
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef", "dng", "3fr", "iiq", "x3f",
    "srw", "erf", "kdc", "mrw", "mos", "rwl", "dcr",
];

const HDR: &[(&str, &str)] = &[("hdr", "HDR"), ("exr", "OpenEXR")];
const VECTOR: &[(&str, &str)] = &[("svg", "SVG"), ("svgz", "SVGZ")];

const UNSUPPORTED: &[(&str, &str)] = &[
    ("heic", "HEIC"),
    ("heif", "HEIF"),
    ("hif", "HEIF"),
    ("avif", "AVIF"),
    ("jxl", "JPEG XL"),
    ("jp2", "JPEG 2000"),
    ("j2k", "JPEG 2000"),
    ("jxr", "JPEG XR"),
    ("psd", "PSD"),
    ("psb", "PSB"),
    ("xcf", "XCF"),
    ("kra", "KRA"),
    ("ora", "ORA"),
    ("pdf", "PDF"),
    ("eps", "EPS"),
    ("ai", "AI"),
    ("wmf", "WMF"),
    ("emf", "EMF"),
    ("icns", "ICNS"),
    ("mng", "MNG"),
    ("cbz", "CBZ"),
    ("mpo", "MPO"),
];

#[must_use]
pub fn of(path: &Path) -> Option<Format> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let find = |list: &[(&str, &'static str)]| list.iter().find(|(e, _)| *e == ext).map(|(_, name)| *name);
    if let Some(name) = find(RASTER) {
        return Some(Format { family: Family::Raster, name });
    }
    if RAW.contains(&ext.as_str()) {
        return Some(Format { family: Family::Raw, name: "RAW" });
    }
    if let Some(name) = find(HDR) {
        return Some(Format { family: Family::Hdr, name });
    }
    if let Some(name) = find(VECTOR) {
        return Some(Format { family: Family::Vector, name });
    }
    find(UNSUPPORTED).map(|name| Format { family: Family::Unsupported, name })
}

#[must_use]
pub fn sniffed(bytes: &[u8]) -> Option<&'static str> {
    let format = image::guess_format(bytes).ok()?;
    Some(match format {
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Png => "PNG",
        ImageFormat::Gif => "GIF",
        ImageFormat::WebP => "WebP",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Ico => "ICO",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Qoi => "QOI",
        ImageFormat::Avif => "AVIF",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Traits {
    pub frames: u32,
    pub pages: u32,
}

#[must_use]
pub fn traits(path: &Path, format: Format) -> Traits {
    let mut traits = Traits { frames: 1, pages: 1 };
    if format.family != Family::Raster {
        return traits;
    }
    let Ok(file) = std::fs::File::open(path) else {
        return traits;
    };
    let reader = BufReader::new(file);
    match format.name {
        "GIF" => {
            if let Ok(decoder) = image::codecs::gif::GifDecoder::new(reader) {
                traits.frames = decoder.into_frames().take(2).flatten().count().max(1) as u32;
            }
        }
        "WebP" => {
            if let Ok(decoder) = image::codecs::webp::WebPDecoder::new(reader)
                && decoder.has_animation()
            {
                traits.frames = 2;
            }
        }
        "PNG" => {
            if let Ok(decoder) = image::codecs::png::PngDecoder::new(reader)
                && decoder.is_apng().unwrap_or(false)
            {
                traits.frames = 2;
            }
        }
        "TIFF" => traits.pages = tiff_pages(path),
        _ => {}
    }
    traits
}

fn tiff_pages(path: &Path) -> u32 {
    let Ok(file) = std::fs::File::open(path) else {
        return 1;
    };
    let Ok(mut decoder) = tiff::decoder::Decoder::new(BufReader::new(file)) else {
        return 1;
    };
    let mut pages = 1;
    while decoder.more_images() && pages < 999 {
        if decoder.next_image().is_err() {
            break;
        }
        pages += 1;
    }
    pages
}

#[must_use]
pub fn read_head(path: &Path, limit: usize) -> Vec<u8> {
    let mut head = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(limit as u64).read_to_end(&mut head);
    }
    head
}
