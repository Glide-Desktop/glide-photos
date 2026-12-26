use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use image::{AnimationDecoder, DynamicImage, ImageFormat, ImageReader, Rgba32FImage, RgbaImage};

use super::{Family, Format, orientation, oriented, oriented_size, tiff_pages};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    EmbeddedPreview,
    ToneMapped,
    Converted,
    Partial,
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub image: RgbaImage,
    pub delay_ms: u32,
}

#[derive(Debug, Clone)]
pub struct Decoded {
    pub image: RgbaImage,
    pub frames: Vec<Frame>,
    pub pages: u32,
    pub hdr: Option<Rgba32FImage>,
    pub note: Option<Note>,
    pub size: (u32, u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Unsupported(&'static str),
    Unreadable(String),
}

pub struct Request<'a> {
    pub path: &'a Path,
    pub format: Format,
    pub max_side: Option<u32>,
    pub page: u32,
    pub animate: bool,
    pub density: Option<f32>,
    pub stop: &'a dyn Fn() -> bool,
}

const FRAME_SIDE: u32 = 1600;
const ANIMATION_BYTES: usize = 512 << 20;
const EXTERNAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

fn run_converter(program: &str, args: &[&std::ffi::OsStr], stop: &dyn Fn() -> bool) -> bool {
    if stop() {
        return false;
    }
    let Ok(mut child) = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < EXTERNAL_TIMEOUT && !stop() => {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[must_use]
pub fn converters(name: &str) -> &'static [&'static str] {
    match name {
        "HEIC" | "HEIF" => &["heif-convert", "magick"],
        "JPEG XL" => &["djxl", "magick"],
        "CBZ" => &[],
        _ => &["magick"],
    }
}

fn external(path: &Path, name: &str, page: u32, stop: &dyn Fn() -> bool) -> Option<DynamicImage> {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("glide-photos-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let output = dir.join("out.png");
    let mut source = path.as_os_str().to_os_string();
    let decoded = converters(name).iter().any(|&program| {
        let converted = match program {
            "magick" => {
                source.push(format!("[{page}]"));
                let density = std::ffi::OsStr::new("-density");
                run_converter(program, &[density, std::ffi::OsStr::new("150"), &source, output.as_os_str()], stop)
            }
            _ => run_converter(program, &[path.as_os_str(), output.as_os_str()], stop),
        };
        converted && output.is_file()
    });
    let image = decoded.then(|| image::open(&output).ok()).flatten();
    let _ = std::fs::remove_dir_all(&dir);
    image
}

#[must_use]
pub fn external_available(name: &str) -> bool {
    converters(name).iter().any(|program| glide_config::on_path(program))
}

pub fn decode(request: &Request<'_>) -> Result<Decoded, Failure> {
    match request.format.family {
        Family::Unsupported => match external(request.path, request.format.name, request.page, request.stop) {
            Some(image) => {
                let turn = if request.format.name == "MPO" { orientation(request.path) } else { UPRIGHT };
                Ok(finish(image, request, Some(Note::Converted), 1, turn))
            }
            None => Err(Failure::Unsupported(request.format.name)),
        },
        Family::Vector => vector(request),
        Family::Raw => raw(request),
        Family::Hdr => hdr(request),
        Family::Raster => raster(request),
    }
}

fn unreadable(error: impl std::fmt::Display) -> Failure {
    Failure::Unreadable(error.to_string())
}

fn fit(image: DynamicImage, max_side: Option<u32>) -> DynamicImage {
    match max_side {
        Some(side) if image.width() > side || image.height() > side => image.thumbnail(side, side),
        _ => image,
    }
}

const UPRIGHT: u32 = 1;

fn finish(image: DynamicImage, request: &Request<'_>, note: Option<Note>, pages: u32, orientation: u32) -> Decoded {
    let size = oriented_size((image.width(), image.height()), orientation);
    let image = oriented(fit(image, request.max_side), orientation).into_rgba8();
    Decoded { image, frames: Vec::new(), pages, hdr: None, note, size }
}

fn raster(request: &Request<'_>) -> Result<Decoded, Failure> {
    if request.animate
        && matches!(request.format.name, "GIF" | "WebP" | "PNG")
        && let Some(decoded) = animation(request)
    {
        return Ok(decoded);
    }
    if request.format.name == "TIFF" && request.page > 0 {
        return tiff_page(request);
    }
    let reader = ImageReader::open(request.path).map_err(unreadable)?.with_guessed_format().map_err(unreadable)?;
    match reader.decode() {
        Ok(image) => {
            let pages = if request.format.name == "TIFF" { tiff_pages(request.path) } else { 1 };
            Ok(finish(image, request, None, pages, orientation(request.path)))
        }
        Err(error) => Err(unreadable(error)),
    }
}

/// Shrinks each frame as it is decoded, and all of them further once together they pass `limit` bytes.
fn shrunk(frames: image::Frames<'_>, mut side: u32, limit: usize) -> Option<Vec<Frame>> {
    let mut kept: Vec<Frame> = Vec::new();
    let mut bytes = 0;
    for frame in frames {
        let frame = frame.ok()?;
        let (numer, denom) = frame.delay().numer_denom_ms();
        let delay_ms = numer.checked_div(denom).filter(|&delay| delay > 10).map_or(100, |delay| delay.max(20));
        let image = fit(DynamicImage::ImageRgba8(frame.into_buffer()), Some(side)).into_rgba8();
        bytes += image.len();
        kept.push(Frame { image, delay_ms });
        while bytes > limit && side > 64 {
            side /= 2;
            bytes = 0;
            for frame in &mut kept {
                let image = DynamicImage::ImageRgba8(std::mem::take(&mut frame.image));
                frame.image = fit(image, Some(side)).into_rgba8();
                bytes += frame.image.len();
            }
        }
    }
    Some(kept)
}

fn animation(request: &Request<'_>) -> Option<Decoded> {
    let reader = BufReader::new(std::fs::File::open(request.path).ok()?);
    let frames = match request.format.name {
        "GIF" => image::codecs::gif::GifDecoder::new(reader).ok()?.into_frames(),
        "WebP" => {
            let decoder = image::codecs::webp::WebPDecoder::new(reader).ok()?;
            if !decoder.has_animation() {
                return None;
            }
            decoder.into_frames()
        }
        _ => {
            let decoder = image::codecs::png::PngDecoder::new(reader).ok()?;
            if !decoder.is_apng().ok()? {
                return None;
            }
            decoder.apng().ok()?.into_frames()
        }
    };
    let longest = request.max_side.unwrap_or(FRAME_SIDE).min(FRAME_SIDE);
    let frames = shrunk(frames, longest, ANIMATION_BYTES)?;
    if frames.len() < 2 {
        return None;
    }
    let first = frames.first()?.image.clone();
    let size = (first.width(), first.height());
    Some(Decoded { image: first, frames, pages: 1, hdr: None, note: None, size })
}

fn tiff_page(request: &Request<'_>) -> Result<Decoded, Failure> {
    let file = std::fs::File::open(request.path).map_err(unreadable)?;
    let mut decoder = tiff::decoder::Decoder::new(BufReader::new(file)).map_err(unreadable)?;
    for _ in 0..request.page {
        decoder.next_image().map_err(unreadable)?;
    }
    let (width, height) = decoder.dimensions().map_err(unreadable)?;
    let color = decoder.colortype().map_err(unreadable)?;
    let data = decoder.read_image().map_err(unreadable)?;
    let tiff::decoder::DecodingResult::U8(bytes) = data else {
        return Err(Failure::Unreadable("16-bit page".into()));
    };
    let image = match color {
        tiff::ColorType::RGBA(8) => RgbaImage::from_raw(width, height, bytes).map(DynamicImage::ImageRgba8),
        tiff::ColorType::RGB(8) => image::RgbImage::from_raw(width, height, bytes).map(DynamicImage::ImageRgb8),
        tiff::ColorType::Gray(8) => image::GrayImage::from_raw(width, height, bytes).map(DynamicImage::ImageLuma8),
        _ => None,
    }
    .ok_or_else(|| Failure::Unreadable("page colour type".into()))?;
    Ok(finish(image, request, None, tiff_pages(request.path), orientation(request.path)))
}

fn hdr(request: &Request<'_>) -> Result<Decoded, Failure> {
    let reader = ImageReader::open(request.path).map_err(unreadable)?.with_guessed_format().map_err(unreadable)?;
    let image = fit(reader.decode().map_err(unreadable)?, request.max_side.or(Some(2048)));
    let size = (image.width(), image.height());
    let float = image.into_rgba32f();
    let mapped = tone_map(&float, 0.0);
    Ok(Decoded { image: mapped, frames: Vec::new(), pages: 1, hdr: Some(float), note: Some(Note::ToneMapped), size })
}

#[must_use]
pub fn tone_map(image: &Rgba32FImage, exposure: f32) -> RgbaImage {
    let gain = 2f32.powf(exposure);
    let channel = |value: f32| {
        let v = (value * gain).max(0.0);
        let mapped = v / (1.0 + v);
        (mapped.powf(1.0 / 2.2) * 255.0).round().clamp(0.0, 255.0) as u8
    };
    RgbaImage::from_fn(image.width(), image.height(), |x, y| {
        let p = image.get_pixel(x, y).0;
        image::Rgba([channel(p[0]), channel(p[1]), channel(p[2]), (p[3].clamp(0.0, 1.0) * 255.0) as u8])
    })
}

pub(super) fn fonts() -> Arc<resvg::usvg::fontdb::Database> {
    use resvg::usvg::fontdb::{Database, Family, Query};
    static FONTS: OnceLock<Arc<Database>> = OnceLock::new();
    let load = || {
        let mut fonts = Database::new();
        fonts.load_system_fonts();
        let fallback = Query { families: &[Family::Serif], ..Query::default() };
        let missing = fonts.query(&fallback).is_none();
        let any = fonts.faces().find_map(|face| face.families.first()).map(|(name, _)| name.clone());
        if let (true, Some(name)) = (missing, any) {
            fonts.set_serif_family(name);
        }
        Arc::new(fonts)
    };
    FONTS.get_or_init(load).clone()
}

fn vector(request: &Request<'_>) -> Result<Decoded, Failure> {
    let bytes = std::fs::read(request.path).map_err(unreadable)?;
    let mut options = resvg::usvg::Options::default();
    if bytes.starts_with(&[0x1F, 0x8B]) || bytes.windows(4).any(|word| word == b"text") {
        options.fontdb = fonts();
    }
    let tree = resvg::usvg::Tree::from_data(&bytes, &options).map_err(unreadable)?;
    let size = tree.size();
    let target = request.max_side.unwrap_or(2048) as f32;
    let scale = (target / size.width().max(size.height())).min(request.density.unwrap_or(f32::MAX)).max(0.01);
    let width = (size.width() * scale).ceil().max(1.0) as u32;
    let height = (size.height() * scale).ceil().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).ok_or_else(|| unreadable("empty canvas"))?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut data = pixmap.take();
    unpremultiply(&mut data);
    let image = RgbaImage::from_raw(width, height, data).ok_or_else(|| unreadable("canvas size"))?;
    Ok(Decoded {
        image,
        frames: Vec::new(),
        pages: 1,
        hdr: None,
        note: None,
        size: (size.width().ceil() as u32, size.height().ceil() as u32),
    })
}

fn unpremultiply(data: &mut [u8]) {
    for pixel in data.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

fn raw(request: &Request<'_>) -> Result<Decoded, Failure> {
    let bytes = std::fs::read(request.path).map_err(unreadable)?;
    if let Some(image) = embedded_preview(&bytes) {
        return Ok(finish(image, request, Some(Note::EmbeddedPreview), 1, orientation(request.path)));
    }
    external(request.path, "RAW", 0, request.stop)
        .map(|image| finish(image, request, Some(Note::Converted), 1, UPRIGHT))
        .ok_or(Failure::Unsupported("RAW"))
}

#[must_use]
pub fn embedded_preview(bytes: &[u8]) -> Option<DynamicImage> {
    let starts: Vec<usize> = bytes
        .windows(3)
        .enumerate()
        .filter(|(_, window)| window[0] == 0xFF && window[1] == 0xD8 && window[2] == 0xFF)
        .map(|(at, _)| at)
        .collect();
    let mut spans: Vec<(usize, usize)> = starts
        .iter()
        .enumerate()
        .map(|(index, &start)| (start, starts.get(index + 1).copied().unwrap_or(bytes.len()) - start))
        .collect();
    spans.sort_by_key(|&(_, length)| std::cmp::Reverse(length));
    spans.into_iter().take(4).find_map(|(start, _)| {
        image::load_from_memory_with_format(&bytes[start..], ImageFormat::Jpeg)
            .ok()
            .filter(|image| image.width() >= 160 && image.height() >= 120)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_without_a_real_delay_plays_at_the_usual_pace() {
        let paced = |delay: u32| {
            let delay = image::Delay::from_numer_denom_ms(delay, 1);
            let frame = image::Frame::from_parts(RgbaImage::new(1, 1), 0, 0, delay);
            let frames = image::Frames::new(Box::new(std::iter::once(Ok(frame))));
            shrunk(frames, 1600, 1 << 20).unwrap()[0].delay_ms
        };
        assert_eq!([paced(0), paced(10), paced(15), paced(40)], [100, 100, 20, 40]);
    }

    #[test]
    fn a_converter_ends_as_soon_as_nobody_waits_for_it() {
        let asked = std::cell::Cell::new(0);
        let stop = || asked.replace(asked.get() + 1) >= 2;
        let started = std::time::Instant::now();
        assert!(!run_converter("sleep", &[std::ffi::OsStr::new("15")], &stop));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        assert!(run_converter("true", &[], &|| false));
    }

    #[test]
    fn a_long_animation_shrinks_to_fit_its_memory_limit() {
        let frames = |count: usize| {
            let frame = || Ok(image::Frame::new(RgbaImage::new(400, 200)));
            image::Frames::new(Box::new(std::iter::repeat_with(frame).take(count)))
        };
        let small = shrunk(frames(2), 1600, 1 << 20).unwrap();
        assert_eq!(small[1].image.dimensions(), (400, 200));
        let long = shrunk(frames(10), 1600, 1 << 20).unwrap();
        assert_eq!(long.len(), 10);
        assert!(long.iter().map(|frame| frame.image.len()).sum::<usize>() <= 1 << 20);
        assert!(long.iter().all(|frame| frame.image.dimensions() == (200, 100)));
    }
}
