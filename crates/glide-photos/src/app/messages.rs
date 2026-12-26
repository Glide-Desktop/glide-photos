use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use glide_sdk::window::Action;
use iced::widget::image::Handle;
use image::{Rgba32FImage, RgbaImage};

use super::{Backdrop, Loaded, Place, Scale, Tool};
use crate::edit::{self, Filter, Output, Ratio, Slider};
use crate::formats::Failure;
use crate::library::{Card, Filter as Chip, Photo};
use crate::thumbs::Thumb;
use crate::trash::Trashed;

#[derive(Debug, Clone)]
pub enum Message {
    Window(Action),
    Close,
    Scanned(Vec<Photo>),
    CardScanned(Vec<Photo>),
    Thumbs(Vec<(PathBuf, Option<Thumb>)>),
    Go(Place),
    Scale(Scale),
    Query(String),
    ClearQuery,
    Chip(Chip),
    Zoom(usize),
    Scrolled(iced::Rectangle, f32),
    Frame(Instant),
    StartSelect,
    EndSelect,
    SelectAll,
    SelectDay(usize),
    Tile(usize),
    TileMenu(usize),
    Open(usize),
    PeriodPressed(i32, Option<u32>),
    Favourite(Vec<PathBuf>, bool),
    AlbumMenu(Vec<PathBuf>),
    AddTo(usize, Vec<PathBuf>),
    AskNewAlbum(Vec<PathBuf>),
    AlbumName(String),
    CreateAlbum,
    CancelModal,
    DeleteAlbumAsk(usize),
    DeleteAlbum(usize),
    RemoveFromAlbum(usize, Vec<PathBuf>),
    Trash(Vec<PathBuf>),
    Trashed(Vec<Trashed>, usize),
    UndoTrash(Vec<Trashed>),
    TrashList(Vec<Trashed>),
    Restore(Trashed),
    TrashMenu(Trashed),
    Purge(Trashed),
    Purged(Vec<PathBuf>),
    Rescan,
    AskEmptyTrash,
    EmptyTrash,
    Reveal(PathBuf),
    Rotate(Vec<PathBuf>, u8),
    Rotated(Vec<PathBuf>, usize),
    Export(Vec<PathBuf>),
    ExportTo(Vec<PathBuf>, glide_sdk::chooser::Chosen),
    Exported(usize),
    AddFolder,
    FolderChosen(glide_sdk::chooser::Chosen),
    UsePictures,
    RemoveFolder(PathBuf),
    FolderMenu(PathBuf),
    MountsChanged,
    Cards(u64, Vec<(Card, usize)>),
    CopyCard(Card),
    CardCopied(usize, usize),
    DismissCard(PathBuf),
    Eject(PathBuf),
    SavedPrefs,
    Tick,
    Viewer(ViewerEvent),
    Decoded(u64, Result<Box<Loaded>, Failure>),
    Exposed(Arc<Rgba32FImage>, f32, Handle),
    Editor(EditorEvent),
    EditSource(u64, Option<Source>),
    Rendered(u64, Box<Render>),
    Saved(Result<PathBuf, String>, bool),
    Caption(String),
    Ignore,
}

pub type Source = (Arc<RgbaImage>, Vec<(Filter, Handle)>);

#[derive(Debug, Clone)]
pub struct Render {
    pub preview: (Handle, (u32, u32)),
    pub framed: Option<(Handle, (u32, u32))>,
    pub bins: [[u32; edit::BINS]; 3],
}

#[derive(Debug, Clone, Copy)]
pub enum ViewerEvent {
    Moved,
    Back,
    Step(isize),
    Jump(usize),
    ToggleInfo,
    ZoomIn,
    ZoomOut,
    Fit,
    Fullscreen,
    Slideshow,
    TogglePlay,
    NextFrame,
    Page(u32),
    Exposure(f32),
    Backdrop(Backdrop),
    More,
    Copy,
    Edit,
}

#[derive(Debug, Clone)]
pub enum EditorEvent {
    Tool(Tool),
    Slider(Slider, i32),
    Release,
    Reset(Slider),
    Auto,
    ResetAll,
    Filter(Filter),
    Strength(i32),
    Ratio(Ratio),
    Portrait(bool),
    Turn(i8),
    FlipH,
    FlipV,
    Tilt(f32),
    Level,
    Crop(glide_sdk::widget::CropRect),
    ResetCrop,
    Undo,
    Redo,
    Compare(bool),
    Done,
    Cancel,
    SaveReplace(bool),
    SaveName(String),
    SaveOutput(Output),
    SaveConfirm,
    SaveDiscard,
    SaveCancel,
}
