//! The app's own icons, drawn at 18 pixels in the color of the text around them.
//!
//! They look the same with every theme and icon set. Each is a few shapes, so that it stays sharp
//! at any scale and follows light, dark and high contrast without a file for each.

use std::cell::Cell;

use gtk::{gdk, glib, gsk, prelude::*, subclass::prelude::*};

/// The size that the shapes are drawn for.
pub(super) const SIZE: i32 = 18;

/// A shape of an icon, as an SVG path.
enum Shape {
    /// Filled where an odd number of outlines surround it, so that an outline inside another one
    /// is a hole.
    Holed(&'static str),
    /// Filled everywhere inside its outlines, also where they overlap.
    Solid(&'static str),
    /// A line of this width.
    Line(f32, &'static str),
    /// The part of the second path, filled everywhere inside, that is within the first one.
    Within(&'static str, &'static str),
}

use Shape::{Holed, Line, Solid, Within};

/// What an icon stands for.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(super) enum Icon {
    #[default]
    App,
    Collection,
    Library,
    Device,
    Home,
    FileSystem,
    HardDisk,
    NetworkDrive,
    UsbDrive,
    Disc,
    Warning,
    Artist,
    AlbumArtist,
    Album,
    Title,
    Genre,
    ReleaseYear,
    RecordingYear,
    ReleaseType,
    Label,
    Previous,
    Play,
    Pause,
    Stop,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    /// A loudspeaker with this many waves, from 0 to 3.
    Speaker(u8),
    Muted,
    Choices,
    Info,
    Close,
    Settings,
    Search,
    AddFolder,
    Refresh,
    EditTags,
    AddTag,
    Fill,
    Number,
    Split,
    Link,
    Wizard,
    Rename,
    Convert,
    /// The panels at the left, the bottom and the right of the window.
    LeftPanel,
    BottomPanel,
    RightPanel,
    Crossfade,
    Equalizer,
    Visualizer,
    Video,
    Picture,
    /// A picture that fills the window.
    Theater,
    /// A heart, filled or as an outline.
    Heart(bool),
    /// A lock, closed or open.
    Lock(bool),
    /// A star with this many of its halves filled, from 0 to 2.
    Star(u8),
    Columns,
    Save,
    Delete,
    /// Dots at which a row can be dragged.
    Handle,
    Folder,
    /// A file that is no song.
    File,
    /// A clock.
    Waiting,
}

/// The cone of the loudspeakers. It stays in place as the waves change.
const CONE: Shape = Solid("M0 6H3L7 2V16L3 12H0Z");
const NEAR: Shape = Line(1.6, "M9 6Q12 9 9 12");
const MIDDLE: Shape = Line(1.6, "M11.5 3.8Q17 9 11.5 14.2");
const FAR: Shape = Line(1.6, "M14 1.5Q21 9 14 16.5");

impl Icon {
    #[expect(clippy::too_many_lines, reason = "it is a list")]
    fn shapes(self) -> &'static [Shape] {
        match self {
            Self::App => &[Holed("M0 2H2V16H0ZM4 2H6V16H4ZM8 2H18V16H8ZM11 5V13L16 9Z")],
            Self::Collection => &[
                Holed("M1 0H17V18H15V17H3V18H1ZM3 2V8H15V2ZM3 10V15H15V10Z"),
                Solid(
                    "M4 3H6V8H4ZM7 4H9V8H7ZM10 3.5L12 3L14 8H12ZM4 12H9V15H4ZM10 11H12V15H10Z\
                     M13 11H14V15H13Z",
                ),
            ],
            Self::Library => &[Solid(
                "M0 15H18V17H0ZM2 3H5V14H2ZM6 1H9V14H6ZM10 4L13 3L16.5 13L13.5 14Z",
            )],
            Self::Device => &[Holed(
                "M3 2H15L18 9H0ZM0 10H18V16H0ZM2 12H10V14H2ZM14 12H16V14H14Z",
            )],
            Self::Home => &[Solid(
                "M0 8L9 0L18 8L16.5 9.5L9 3L1.5 9.5ZM2.5 10L9 4.5L15.5 10V17H11V11H7V17H2.5Z",
            )],
            Self::FileSystem => &[Solid(
                "M6 1H12V6H10V8H16V12H18V17H12V12H14V10H4V12H6V17H0V12H2V8H8V6H6Z",
            )],
            Self::HardDisk => &[Holed(
                "M2 0H16V18H2ZM9 2A5.5 5.5 0 1 0 9 13A5.5 5.5 0 1 0 9 2Z\
                 M9 5.5A2 2 0 1 0 9 9.5A2 2 0 1 0 9 5.5ZM4 14H7V16H4Z",
            )],
            Self::NetworkDrive => &[Holed(
                "M3 1H15L17 6V11H10V13H12V14H18V16H12V18H6V16H0V14H6V13H8V11H1V6Z\
                 M3 6H15V9H3ZM11 7H14V8H11Z",
            )],
            Self::UsbDrive => &[Holed(
                "M5 0H13V6H15V15L12 18H6L3 15V6H5ZM6.5 2H8V4H6.5ZM10 2H11.5V4H10ZM6 13H12V15H6Z",
            )],
            Self::Disc => &[Holed(
                "M9 0A9 9 0 1 0 9 18A9 9 0 1 0 9 0ZM9 6A3 3 0 1 0 9 12A3 3 0 1 0 9 6Z\
                 M9 1.5A7.5 7.5 0 0 1 14.3 3.7L12 6A4.2 4.2 0 0 0 9 4.8Z",
            )],
            Self::Warning => &[Holed("M9 1L18 17H0ZM8 6H10V12H8ZM8 13H10V15H8Z")],
            Self::Artist => &[Solid(
                "M9 0C6.5 0 5 1.9 5 4.5Q5 7 7 9V10L3 12Q1 13 1 16V17H17V16Q17 13 15 12L11 10V9\
                 Q13 7 13 4.5C13 1.9 11.5 0 9 0Z",
            )],
            Self::AlbumArtist => &[
                Solid(
                    "M4 0C1.5 0 0 1.8 0 4Q0 6.5 2.5 8V9.5L0 11V16H7V10.5L5.5 9.5V8Q8 6.5 8 4\
                     C8 1.8 6.5 0 4 0Z",
                ),
                Holed(
                    "M8 8H18V18H8ZM9 9V17H17V9ZM13 10A3 3 0 1 0 13 16A3 3 0 1 0 13 10Z\
                     M13 12A1 1 0 1 0 13 14A1 1 0 1 0 13 12Z",
                ),
            ],
            Self::Album => &[Holed(
                "M0 1H18V17H0ZM2 3V15H3V3ZM5 3V15H16V3ZM10.5 4A5 5 0 1 0 10.5 14A5 5 0 1 0 10.5 4Z\
                 M10.5 7.5A1.5 1.5 0 1 0 10.5 10.5A1.5 1.5 0 1 0 10.5 7.5Z",
            )],
            Self::Title => &[Holed(
                "M0 14L1.7 4H4L5.8 14H4.1L3.8 12H2L1.7 14ZM2.2 10.5H3.6L2.9 6Z\
                 M6.6 4H9.4Q12 4 12 6.6Q12 8.2 10.9 8.8Q12.2 9.5 12.2 11.3Q12.2 14 9.4 14H6.6Z\
                 M8.3 5.6V8H9.3Q10.4 8 10.4 6.8Q10.4 5.6 9.3 5.6Z\
                 M8.3 9.6V12.4H9.4Q10.5 12.4 10.5 11Q10.5 9.6 9.4 9.6Z\
                 M18 4V5.8H16Q14.8 5.8 14.8 7V11Q14.8 12.2 16 12.2H18V14H16Q13 14 13 11V7\
                 Q13 4 16 4Z",
            )],
            Self::Genre => &[Solid(
                "M6 3L17 1V12C17 16 10 17 10 13.5Q10 10.5 15 10V5L8 6.3V14C8 18 1 19 1 15.5\
                 Q1 12.5 6 12Z",
            )],
            Self::ReleaseYear => &[Solid(
                "M0 1H2V16H18V18H0ZM4 12H7V15H4ZM9 10H12V15H9ZM14 8H17V15H14Z\
                 M3 9L13 2H10V0H17V6H15V3L4.2 10.6Z",
            )],
            Self::RecordingYear => &[Solid(
                "M0 8H2V10H0ZM3 5H5V13H3ZM6 0H8V18H6ZM9 6H11V12H9ZM12 3H14V15H12ZM15 7H17V11H15Z",
            )],
            Self::ReleaseType => &[Holed(
                "M0 5H13V18H0ZM6.5 7A4.5 4.5 0 1 0 6.5 16A4.5 4.5 0 1 0 6.5 7Z\
                 M6.5 10A1.5 1.5 0 1 0 6.5 13A1.5 1.5 0 1 0 6.5 10Z\
                 M2 2.5H15.5V16H14V4H2ZM5 0H18V13H16.5V1.5H5Z",
            )],
            Self::Label => &[Holed(
                "M1 17V1H12V6H17V17H10V13H7V17ZM3 3H5V5H3ZM7 3H9V5H7ZM3 7H5V9H3ZM7 7H9V9H7Z\
                 M3 11H5V13H3ZM13 8H15V10H13ZM13 12H15V14H13Z",
            )],
            Self::Previous => &[Solid("M0 0H3V18H0ZM18 0L5 9L18 18Z")],
            Self::Play => &[Solid("M2 0L17 9L2 18Z")],
            Self::Pause => &[Solid("M2 0H7V18H2ZM11 0H16V18H11Z")],
            Self::Stop => &[Solid("M0 0H18V18H0Z")],
            Self::Next => &[Solid("M0 0L13 9L0 18ZM15 0H18V18H15Z")],
            Self::Shuffle => &[Solid(
                "M0 4H5L13 12H14V9L18 13L14 17V14H12L4 6H0ZM0 12H4L6 10L7.5 11.5L5 14H0Z\
                 M10 6L12 4H14V1L18 5L14 9V6H13L11.5 7.5Z",
            )],
            Self::Repeat => &[Solid(
                "M9 1L12 4L9 7V5H5A3 3 0 0 0 2 8V10Q2 11.2 2.9 12.1L1.5 13.5A5 5 0 0 1 0 10V8\
                 A5 5 0 0 1 5 3H9Z\
                 M9 17L6 14L9 11V13H13A3 3 0 0 0 16 10V8Q16 6.8 15.1 5.9L16.5 4.5A5 5 0 0 1 18 8V10\
                 A5 5 0 0 1 13 15H9Z",
            )],
            Self::RepeatOne => &[Solid(
                "M8 1L11 4L8 7V5H5A3 3 0 0 0 2 8V10Q2 11.2 2.9 12.1L1.5 13.5A5 5 0 0 1 0 10V8\
                 A5 5 0 0 1 5 3H8Z\
                 M9 17L6 14L9 11V13H13A3 3 0 0 0 16 10V9H18V10A5 5 0 0 1 13 15H9Z\
                 M12 2L14 0H16V7H18V8H12V7H14V2L12 4Z",
            )],
            Self::Speaker(0) => const { &[CONE] },
            Self::Speaker(1) => const { &[CONE, NEAR] },
            Self::Speaker(2) => const { &[CONE, NEAR, MIDDLE] },
            Self::Speaker(_) => const { &[CONE, NEAR, MIDDLE, FAR] },
            Self::Muted => const { &[CONE, Line(2.0, "M10 5.5L17 12.5M10 12.5L17 5.5")] },
            Self::Choices => &[Solid(
                "M1 3H3V5H1ZM5 3H17V5H5ZM1 8H3V10H1ZM5 8H17V10H5ZM1 13H3V15H1ZM5 13H17V15H5Z",
            )],
            Self::Info => &[Holed(
                "M9 0A9 9 0 1 0 9 18A9 9 0 1 0 9 0ZM8 4H10V6H8ZM8 8H10V14H8Z",
            )],
            Self::Close => &[Solid(
                "M3 4.5L4.5 3L9 7.5L13.5 3L15 4.5L10.5 9L15 13.5L13.5 15L9 10.5L4.5 15L3 13.5L7.5 9Z",
            )],
            Self::Settings => &[Holed(
                "M7.5 0H10.5L11 2.4L12.3 3L14.4 1.6L16.4 3.6L15 5.7L15.6 7L18 7.5V10.5L15.6 11\
                 L15 12.3L16.4 14.4L14.4 16.4L12.3 15L11 15.6L10.5 18H7.5L7 15.6L5.7 15L3.6 16.4\
                 L1.6 14.4L3 12.3L2.4 11L0 10.5V7.5L2.4 7L3 5.7L1.6 3.6L3.6 1.6L5.7 3L7 2.4Z\
                 M9 5.5A3.5 3.5 0 1 0 9 12.5A3.5 3.5 0 1 0 9 5.5Z",
            )],
            Self::Search => &[
                Line(
                    2.5,
                    "M7 1.25A5.75 5.75 0 1 0 7 12.75A5.75 5.75 0 1 0 7 1.25Z",
                ),
                Solid("M10 12L12 10L18 16L16 18Z"),
            ],
            Self::AddFolder => &[Solid(
                "M6 1H8C8 5 13 6 10 12Q10 9 8 8V14C8 18 0 19 0 15Q0 11 6 12Z\
                 M13 0H15V3H18V5H15V8H13V5H10V3H13Z",
            )],
            Self::Refresh => &[
                Within(
                    "M0 0H8V5A6 6 0 0 0 14 11V18H0Z",
                    "M0 5A6 2.5 0 1 0 12 5A6 2.5 0 1 0 0 5Z\
                     M0 7Q6 10.5 12 7V10Q6 14 0 10ZM0 11.5Q6 15.5 12 11.5V15Q6 19 0 15Z",
                ),
                Line(2.0, "M17 6A3.5 3.5 0 1 1 16 2"),
                Solid("M18 0V5H13Z"),
            ],
            Self::EditTags => &[Holed(
                "M1 3H11L17 9L11 15H1ZM11 7.5A1.5 1.5 0 1 0 11 10.5A1.5 1.5 0 1 0 11 7.5Z",
            )],
            Self::AddTag => &[Holed(
                "M1 6H9L14 11L9 16H1ZM9 9.5A1.5 1.5 0 1 0 9 12.5A1.5 1.5 0 1 0 9 9.5Z\
                 M13 0H15V3H18V5H15V8H13V5H10V3H13Z",
            )],
            Self::Fill => &[Solid(
                "M1 1H17V4H1ZM8 5H10V11H14L9 16L4 11H8ZM1 16H6V18H1ZM12 16H17V18H12Z",
            )],
            Self::Number => &[Holed(
                "M5 1H7L6 5H12L13 1H15L14 5H18V7H13.5L12.5 11H17V13H12L11 17H9L10 13H4L3 17H1L2 13\
                 H0V11H2.5L3.5 7H1V5H4ZM5.5 7L4.5 11H10.5L11.5 7Z",
            )],
            Self::Split => &[Solid(
                "M1 8H5L10 3H13V0L18 4L13 8V5H11L7 9L11 13H13V10L18 14L13 18V15H10L5 10H1Z",
            )],
            Self::Link => &[Solid(
                "M1 5H9V7H3V11H9V13H1ZM17 5H10V7H15V11H10V13H17ZM5 8H13V10H5Z",
            )],
            Self::Wizard => &[Holed(
                "M1 7H8L12.5 11.5L8 16H1ZM8.5 10A1.5 1.5 0 1 0 8.5 13A1.5 1.5 0 1 0 8.5 10Z\
                 M10 6L12 5L17 12L15 13ZM9 0L10 2L12 3L10 4L9 6L8 4L6 3L8 2Z",
            )],
            Self::Rename => &[Solid(
                "M0 4H6L8 6V7H0ZM0 8H17L15 16H0ZM9 3H13V0L18 4L13 8V5H9Z",
            )],
            Self::Convert => &[Solid(
                "M1 3H10V0L17 5L10 10V7H1ZM17 11H8V8L1 13L8 18V15H17Z",
            )],
            Self::LeftPanel => &[Holed("M0 2H18V16H0ZM6 4H16V14H6Z")],
            Self::BottomPanel => &[Holed("M0 2H18V16H0ZM2 4H16V10H2Z")],
            Self::RightPanel => &[Holed("M0 2H18V16H0ZM2 4H12V14H2Z")],
            Self::Crossfade => &[Solid(
                "M0 2H3C9 2 11 14 15 14H18V16H15C9 16 7 4 3 4H0Z\
                 M0 14H3C7 14 9 2 15 2H18V4H15C11 4 9 16 3 16H0Z",
            )],
            Self::Equalizer => &[Solid(
                "M2 0H4V4H6V8H4V18H2V8H0V4H2ZM8 0H10V10H12V14H10V18H8V14H6V10H8Z\
                 M14 0H16V3H18V7H16V18H14V7H12V3H14Z",
            )],
            Self::Visualizer => &[Solid(
                "M0 10H2V18H0ZM4 4H6V18H4ZM8 7H10V18H8ZM12 1H14V18H12ZM16 8H18V18H16Z",
            )],
            Self::Picture => &[
                Holed("M0 2H18V16H0ZM2 4V14H16V4Z"),
                Solid("M2 12L6 8L9 11L12 7L16 12V14H2ZM6 5A1.3 1.3 0 1 0 6 7.6A1.3 1.3 0 1 0 6 5Z"),
            ],
            Self::Video => &[Holed("M0 2H18V16H0ZM2 4V14H16V4ZM7 6L13 9L7 12Z")],
            Self::Theater => &[Holed("M0 3H18V15H0ZM2 5V13H16V5Z")],
            Self::Lock(true) => &[
                Solid("M2 8H16V17H2Z"),
                Line(2.0, "M5 8V5.5A4 4 0 0 1 13 5.5V8"),
            ],
            Self::Lock(false) => &[
                Holed("M2 8H16V17H2ZM3.6 9.6V15.4H14.4V9.6Z"),
                Line(1.6, "M5 8.4V5A4 4 0 0 1 12.6 3.4"),
            ],
            Self::Heart(false) => &[Line(
                1.7,
                "M9 15.8L2.3 9C-1.9 4.6 4.1 -1.4 9 4.4C13.9 -1.4 19.9 4.6 15.7 9Z",
            )],
            Self::Heart(true) => &[Solid(
                "M9 17L1.6 9.5C-3 4.6 3.5 -2.6 9 3.6C14.5 -2.6 21 4.6 16.4 9.5Z",
            )],
            Self::Star(0) => &[Holed(
                "M9 0L11.7 5.8L18 6.6L13.3 11L14.6 17.4L9 14.2L3.4 17.4L4.7 11L0 6.6L6.3 5.8Z\
                 M9 4.1L10.5 7.3L14.4 7.8L11.5 10.5L12.3 14.2L9 12.3L5.7 14.2L6.5 10.5L3.6 7.8\
                 L7.5 7.3Z",
            )],
            Self::Star(1) => &[Holed(
                "M9 0L11.7 5.8L18 6.6L13.3 11L14.6 17.4L9 14.2L3.4 17.4L4.7 11L0 6.6L6.3 5.8Z\
                 M9 4.1L10.5 7.3L14.4 7.8L11.5 10.5L12.3 14.2L9 12.3Z",
            )],
            Self::Star(_) => &[Solid(
                "M9 0L11.7 5.8L18 6.6L13.3 11L14.6 17.4L9 14.2L3.4 17.4L4.7 11L0 6.6L6.3 5.8Z",
            )],
            Self::Columns => &[Holed(
                "M0 3H18V16H0ZM2 6V14H5V6ZM7 6V14H11V6ZM13 6V14H16V6Z",
            )],
            Self::Save => &[Holed(
                "M1 1H14L17 4V17H1ZM4 2.5V7H12V2.5ZM8.5 3H10.5V6H8.5ZM4 10V15.5H14V10Z",
            )],
            Self::Delete => &[Holed(
                "M6 0H12V2H17V4H1V2H6ZM2 5H16V18H2ZM5 7V16H7V7ZM8 7V16H10V7ZM11 7V16H13V7Z",
            )],
            Self::Handle => &[Solid(
                "M6 3H8V5H6ZM10 3H12V5H10ZM6 8H8V10H6ZM10 8H12V10H10ZM6 13H8V15H6ZM10 13H12V15H10Z",
            )],
            Self::Folder => &[Solid("M1 3H7L9 5H17V15H1Z")],
            Self::File => &[Holed("M3 1H11L15 5V17H3ZM10 2.5V6H13.5Z")],
            Self::Waiting => &[
                Line(
                    1.7,
                    "M9 1.85A7.15 7.15 0 1 0 9 16.15A7.15 7.15 0 1 0 9 1.85Z",
                ),
                Line(1.7, "M9 4.5V9.5L12.3 11.5"),
            ],
        }
    }

    /// Five stars with this many of their halves filled.
    pub(super) fn stars(halves: u8) -> [Self; 5] {
        [0, 2, 4, 6, 8].map(|before| Self::Star(halves.saturating_sub(before).min(2)))
    }

    /// Draw the icon at the origin.
    pub(super) fn draw(self, snapshot: &gdk::Snapshot, color: &gdk::RGBA) {
        let snapshot = snapshot
            .downcast_ref::<gtk::Snapshot>()
            .expect("GTK draws on its own snapshots");
        let parse = |path| gsk::Path::parse(path).expect("the icon has valid paths");
        for shape in self.shapes() {
            let (Holed(path) | Solid(path) | Line(_, path) | Within(_, path)) = shape;
            let path = parse(path);
            match shape {
                Holed(_) => snapshot.append_fill(&path, gsk::FillRule::EvenOdd, color),
                Solid(_) => snapshot.append_fill(&path, gsk::FillRule::Winding, color),
                Within(bounds, _) => {
                    snapshot.push_fill(&parse(bounds), gsk::FillRule::Winding);
                    snapshot.append_fill(&path, gsk::FillRule::Winding, color);
                    snapshot.pop();
                }
                Line(width, _) => snapshot.append_stroke(&path, &gsk::Stroke::new(*width), color),
            }
        }
    }

    pub(super) fn paintable(self) -> Drawing {
        let drawing: Drawing = glib::Object::new();
        drawing.imp().icon.set(self);
        drawing
    }

    /// The icon at its own size, which says nothing to assistive technologies.
    pub(super) fn image(self) -> gtk::Image {
        let image = gtk::Image::builder()
            .pixel_size(SIZE)
            // GTK 4.18 and older make it as large as the space for it otherwise.
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        image.add_css_class("app-icon");
        self.show(&image);
        image
    }

    /// Have a button with an image from [`image`](Self::image) show this icon.
    pub(super) fn show_in(self, button: &impl IsA<gtk::Button>) {
        if let Some(image) = button.child().and_downcast::<gtk::Image>() {
            self.show(&image);
        }
    }

    /// Have an image from [`image`](Self::image) show this icon.
    pub(super) fn show(self, image: &gtk::Image) {
        image.set_paintable(Some(&self.paintable()));
    }

    /// The icon that a button shows.
    #[cfg(test)]
    pub(super) fn of(button: &impl IsA<gtk::Button>) -> Option<Self> {
        let image = button.child().and_downcast::<gtk::Image>()?;
        Self::in_image(&image)
    }

    #[cfg(test)]
    pub(super) fn in_image(image: &gtk::Image) -> Option<Self> {
        let drawing = image.paintable().and_downcast::<Drawing>()?;
        Some(drawing.imp().icon.get())
    }
}

mod imp {
    use super::{Cell, Icon, ObjectImpl, ObjectSubclass, PaintableImpl, SIZE, gdk, glib};
    use gtk::{prelude::*, subclass::prelude::SymbolicPaintableImpl};

    #[derive(Default)]
    pub struct Drawing {
        pub(super) icon: Cell<Icon>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Drawing {
        const NAME: &'static str = "MediaOrganizerIcon";
        type Type = super::Drawing;
        type Interfaces = (gdk::Paintable, gtk::SymbolicPaintable);
    }

    impl ObjectImpl for Drawing {}

    impl PaintableImpl for Drawing {
        fn flags(&self) -> gdk::PaintableFlags {
            gdk::PaintableFlags::STATIC_SIZE | gdk::PaintableFlags::STATIC_CONTENTS
        }

        fn intrinsic_width(&self) -> i32 {
            SIZE
        }

        fn intrinsic_height(&self) -> i32 {
            SIZE
        }

        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            self.snapshot_symbolic(snapshot, width, height, &[gdk::RGBA::BLACK]);
        }
    }

    impl SymbolicPaintableImpl for Drawing {
        #[expect(clippy::cast_possible_truncation, reason = "icons are small")]
        fn snapshot_symbolic(
            &self,
            snapshot: &gdk::Snapshot,
            width: f64,
            height: f64,
            colors: &[gdk::RGBA],
        ) {
            let size = f64::from(SIZE);
            let Some(snapshot) = snapshot.downcast_ref::<gtk::Snapshot>() else {
                return;
            };
            snapshot.save();
            snapshot.scale((width / size) as f32, (height / size) as f32);
            let color = colors.first().unwrap_or(&gdk::RGBA::BLACK);
            self.icon.get().draw(snapshot.upcast_ref(), color);
            snapshot.restore();
        }
    }
}

glib::wrapper! {
    /// An [`Icon`] that takes the color of the widget that shows it.
    pub struct Drawing(ObjectSubclass<imp::Drawing>)
        @implements gdk::Paintable, gtk::SymbolicPaintable;
}
