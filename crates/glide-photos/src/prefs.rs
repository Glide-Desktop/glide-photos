use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Album {
    pub name: String,
    pub photos: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Prefs {
    pub folders: Vec<PathBuf>,
    pub albums: Vec<Album>,
    pub favourites: Vec<PathBuf>,
    pub captions: BTreeMap<PathBuf, String>,
    pub zoom: usize,
    pub dismissed_cards: Vec<PathBuf>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            albums: Vec::new(),
            favourites: Vec::new(),
            captions: BTreeMap::new(),
            zoom: 3,
            dismissed_cards: Vec::new(),
        }
    }
}

#[must_use]
pub fn path() -> Option<PathBuf> {
    Some(glide_config::config_home()?.join("glide/photos.toml"))
}

#[must_use]
pub fn load() -> Prefs {
    path().map(|path| load_from(&path)).unwrap_or_default()
}

fn load_from(file: &Path) -> Prefs {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Prefs::default();
    };
    toml::from_str(&text).unwrap_or_else(|error| {
        // The next save replaces the file, so the albums in it need a copy first.
        let backup = file.with_extension("toml.broken");
        tracing::error!(%error, backup = %backup.display(), "the photo settings cannot be read");
        if let Err(error) = std::fs::copy(file, &backup) {
            tracing::error!(%error, "could not back the photo settings up");
        }
        Prefs::default()
    })
}

pub fn save_to(file: &Path, prefs: &Prefs) -> std::io::Result<()> {
    let text = toml::to_string_pretty(prefs).map_err(std::io::Error::other)?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = file.with_extension(format!("toml.{}.part", std::process::id()));
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, file)
}

impl Prefs {
    #[must_use]
    pub fn roots(&self) -> Vec<PathBuf> {
        if self.folders.is_empty() {
            crate::library::user_dir("XDG_PICTURES_DIR").into_iter().collect()
        } else {
            self.folders.clone()
        }
    }

    #[must_use]
    pub fn is_favourite(&self, path: &Path) -> bool {
        self.favourites.iter().any(|known| known == path)
    }

    pub fn set_favourite(&mut self, path: &Path, on: bool) {
        self.favourites.retain(|known| known != path);
        if on {
            self.favourites.push(path.to_path_buf());
        }
    }

    pub fn add_to_album(&mut self, album: usize, paths: &[PathBuf]) {
        if let Some(album) = self.albums.get_mut(album) {
            for path in paths {
                if !album.photos.contains(path) {
                    album.photos.push(path.clone());
                }
            }
        }
    }

    pub fn forget(&mut self, path: &Path) {
        self.favourites.retain(|known| known != path);
        self.captions.remove(path);
        for album in &mut self.albums {
            album.photos.retain(|known| known != path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_keys_are_skipped_and_a_broken_file_is_backed_up() {
        let file = std::env::temp_dir().join(format!("glide-photos-prefs-{}.toml", std::process::id()));
        std::fs::write(&file, "zoom = 5\nfrom-the-future = true\n").unwrap();
        assert_eq!(load_from(&file).zoom, 5);
        std::fs::write(&file, "zoom = \"wide\"").unwrap();
        assert_eq!(load_from(&file), Prefs::default());
        let backup = file.with_extension("toml.broken");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "zoom = \"wide\"");
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_file(&backup);
    }

    #[test]
    fn prefs_round_trip_through_toml_and_keep_albums_unique() {
        let mut prefs =
            Prefs { albums: vec![Album { name: "Карпати".into(), photos: Vec::new() }], ..Prefs::default() };
        let a = PathBuf::from("/p/a.jpg");
        prefs.add_to_album(0, &[a.clone(), a.clone()]);
        prefs.set_favourite(&a, true);
        prefs.captions.insert(a.clone(), "Озеро".into());
        let text = toml::to_string_pretty(&prefs).unwrap();
        let back: Prefs = toml::from_str(&text).unwrap();
        assert_eq!(back, prefs);
        assert_eq!(back.albums[0].photos, std::slice::from_ref(&a));
        let mut back = back;
        back.forget(&a);
        assert!(back.albums[0].photos.is_empty() && back.favourites.is_empty() && back.captions.is_empty());
    }
}
