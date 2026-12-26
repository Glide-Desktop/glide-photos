use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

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
    pub favourites: BTreeSet<PathBuf>,
    pub captions: BTreeMap<PathBuf, String>,
    pub zoom: usize,
    pub dismissed_cards: Vec<PathBuf>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            albums: Vec::new(),
            favourites: BTreeSet::new(),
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Default)]
struct Waiting {
    writing: Mutex<()>,
    newest: Mutex<Option<Prefs>>,
}

#[derive(Debug, Clone, Default)]
pub struct Unsaved(Arc<Waiting>);

impl Unsaved {
    #[must_use]
    pub fn put(&self, prefs: Prefs) -> bool {
        lock(&self.0.newest).replace(prefs).is_none()
    }

    pub fn write(&self, file: &Path) -> std::io::Result<()> {
        let _writing = lock(&self.0.writing);
        let Some(prefs) = lock(&self.0.newest).take() else {
            return Ok(());
        };
        save_to(file, &prefs)
    }
}

impl Prefs {
    #[must_use]
    pub fn is_favourite(&self, path: &Path) -> bool {
        self.favourites.contains(path)
    }

    pub fn set_favourite(&mut self, path: &Path, on: bool) {
        if on {
            self.favourites.insert(path.to_path_buf());
        } else {
            self.favourites.remove(path);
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

    pub fn join_albums_of(&mut self, source: &PathBuf, copy: &PathBuf) {
        for album in self.albums.iter_mut().filter(|album| album.photos.contains(source)) {
            if !album.photos.contains(copy) {
                album.photos.push(copy.clone());
            }
        }
    }

    pub fn forget(&mut self, path: &Path) {
        self.favourites.remove(path);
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
    fn only_the_newest_preferences_are_written_and_only_once() {
        let file = std::env::temp_dir().join(format!("glide-photos-unsaved-{}.toml", std::process::id()));
        let unsaved = Unsaved::default();
        assert!(unsaved.put(Prefs { zoom: 1, ..Prefs::default() }), "the first change needs a write");
        assert!(!unsaved.put(Prefs { zoom: 2, ..Prefs::default() }), "the write that waits takes this one too");
        unsaved.write(&file).unwrap();
        assert_eq!(load_from(&file).zoom, 2);
        std::fs::remove_file(&file).unwrap();
        unsaved.write(&file).unwrap();
        assert!(!file.exists(), "nothing is left to write");
        assert!(unsaved.put(Prefs::default()));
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
