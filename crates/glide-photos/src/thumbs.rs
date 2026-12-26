use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::formats::{self, Failure, Family, Format, Request};

pub const SIDE: u32 = 320;

fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

#[must_use]
pub fn cache_name(path: &Path, modified_nanos: u128, len: u64) -> String {
    let key =
        fnv(path.as_os_str().as_bytes().iter().copied().chain(modified_nanos.to_le_bytes()).chain(len.to_le_bytes()));
    format!("{key:016x}-{SIDE}.png")
}

#[must_use]
pub fn cache_dir() -> Option<PathBuf> {
    Some(glide_config::cache_home()?.join("glide/thumbnails"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Thumb {
    Ready(PathBuf),
    Failed,
}

#[must_use]
pub fn make(input: &Path, format: Format) -> Thumb {
    cache_dir().map_or(Thumb::Failed, |dir| make_in(&dir, input, format))
}

#[must_use]
pub fn make_in(dir: &Path, input: &Path, format: Format) -> Thumb {
    let Some(meta) = std::fs::metadata(input).ok().filter(std::fs::Metadata::is_file) else {
        return Thumb::Failed;
    };
    let Some(modified) = meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()) else {
        return Thumb::Failed;
    };
    let name = cache_name(input, modified.as_nanos(), meta.len());
    let output = dir.join(match format.family {
        Family::Raw | Family::Unsupported => format!("converted-{name}"),
        _ => name,
    });
    if output.is_file() {
        return Thumb::Ready(output);
    }
    let failed = output.with_extension("fail");
    if failed.exists() || std::fs::create_dir_all(dir).is_err() {
        return Thumb::Failed;
    }
    let request =
        Request { path: input, format, max_side: Some(SIDE), page: 0, animate: false, density: None, stop: &|| false };
    let decoded = match formats::decode(&request) {
        Ok(decoded) => decoded,
        Err(failure) => {
            if !matches!(failure, Failure::Unsupported(name) if !formats::external_available(name)) {
                let _ = std::fs::write(&failed, b"");
            }
            return Thumb::Failed;
        }
    };
    let partial = output.with_extension(format!("{}.part.png", std::process::id()));
    if decoded.image.save_with_format(&partial, image::ImageFormat::Png).is_ok()
        && std::fs::rename(&partial, &output).is_ok()
    {
        return Thumb::Ready(output);
    }
    let _ = std::fs::remove_file(&partial);
    Thumb::Failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_are_cached_under_a_key_that_follows_the_file() {
        let dir = std::env::temp_dir().join(format!("glide-photos-thumbs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("wide.png");
        image::RgbImage::from_pixel(800, 400, image::Rgb([1, 2, 3])).save(&input).unwrap();
        let format = formats::of(&input).unwrap();
        let cache = dir.join("cache");
        let Thumb::Ready(first) = make_in(&cache, &input, format) else { panic!("no thumbnail") };
        assert_eq!(image::image_dimensions(&first).unwrap(), (SIDE, SIDE / 2));
        assert_eq!(make_in(&cache, &input, format), Thumb::Ready(first));
        let failed_marks = || {
            let files = std::fs::read_dir(&cache).unwrap().flatten();
            files.filter(|file| file.path().extension().is_some_and(|ext| ext == "fail")).count()
        };
        let comic = dir.join("comic.cbz");
        std::fs::write(&comic, b"no converter opens this").unwrap();
        assert_eq!(make_in(&cache, &comic, formats::of(&comic).unwrap()), Thumb::Failed);
        assert_eq!(failed_marks(), 0, "a missing converter may be installed later");
        let broken = dir.join("broken.jpg");
        std::fs::write(&broken, b"not a jpeg").unwrap();
        assert_eq!(make_in(&cache, &broken, formats::of(&broken).unwrap()), Thumb::Failed);
        assert_eq!(failed_marks(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
