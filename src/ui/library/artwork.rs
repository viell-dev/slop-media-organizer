//! The picture of the song that is played.

#[cfg_attr(windows, path = "artwork/export/windows.rs")]
#[cfg_attr(not(windows), path = "artwork/export/unix.rs")]
mod export;

use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
    thread,
};

use gtk::{gdk, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    disc,
    library::{Entry, Song},
    tags, tr,
};

use super::super::picture::unpack;
pub(super) use export::Export;
use export::{Exporter, Kept};

/// Reads the picture of one song at a time, and shows it in every place for it.
pub(super) struct Artwork {
    covers: RefCell<Vec<Cover>>,
    asked: RefCell<Option<(u64, Rc<Entry>)>>,
    number: Cell<u64>,
    load: mpsc::Sender<(u64, Option<PathBuf>)>,
    export: RefCell<Option<Export>>,
    changed: RefCell<Option<Box<dyn Fn()>>>,
}

impl Artwork {
    pub(super) fn new() -> Rc<Self> {
        let (load, work) = mpsc::channel();
        let (done, mut results) = futures_channel::mpsc::unbounded();
        let artwork = Rc::new(Self {
            covers: RefCell::default(),
            asked: RefCell::default(),
            number: Cell::default(),
            load,
            export: RefCell::default(),
            changed: RefCell::default(),
        });
        let _ = thread::Builder::new()
            .name("artwork".into())
            .spawn(move || {
                let exporter = Exporter::new();
                let mut picture = None;
                while let Ok(request) = work.recv() {
                    let (number, path) = work.try_iter().last().unwrap_or(request);
                    let next = path.as_deref().and_then(read);
                    let (texture, export) = update(&mut picture, next, &exporter);
                    if done.unbounded_send((number, texture, export)).is_err() {
                        break;
                    }
                }
            });
        let weak = Rc::downgrade(&artwork);
        glib::spawn_future_local(async move {
            while let Ok((number, texture, export)) = results.recv().await
                && let Some(artwork) = weak.upgrade()
            {
                if artwork.number.get() == number && artwork.asked.borrow().is_some() {
                    for cover in &*artwork.covers.borrow() {
                        cover.set(texture.clone());
                    }
                    artwork.publish(export);
                }
            }
        });
        artwork
    }

    /// Have `cover` show the picture as well.
    pub(super) fn show_in(&self, cover: &Cover) {
        self.covers.borrow_mut().push(cover.clone());
    }

    /// Show the song's picture when ready. The widget keeps the one before while this one loads.
    pub(super) fn show(&self, playback: u64, song: &Song) {
        let entry = &song.entry;
        let before = self.asked.replace(Some((playback, Rc::clone(entry))));
        if let Some((number, before)) = before {
            if number == playback && same_picture(&before, entry) {
                return;
            }
            if before.path != entry.path || before.root != entry.root {
                self.publish(None);
            }
        }
        self.request(Some(song.path()));
    }

    /// Stop publishing the cover and discard any result that is still on its way.
    pub(super) fn clear(&self) {
        if self.asked.take().is_some() {
            self.publish(None);
            self.request(None);
        }
    }

    fn request(&self, path: Option<PathBuf>) {
        self.number.update(|number| number + 1);
        let _ = self.load.send((self.number.get(), path));
    }

    /// The picture for the desktop.
    pub(super) fn export(&self) -> Option<Export> {
        self.export.borrow().clone()
    }

    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.changed.replace(Some(Box::new(changed)));
    }

    fn publish(&self, export: Option<Export>) {
        if *self.export.borrow() != export {
            self.export.replace(export);
            if let Some(changed) = &*self.changed.borrow() {
                changed();
            }
        }
    }
}

/// Whether two states of a file have the same picture. A file outside the library has no stamp to
/// tell, so it can have another one each time that it was read.
fn same_picture(a: &Rc<Entry>, b: &Rc<Entry>) -> bool {
    let unchanged = a.stamp.is_some() && a.stamp == b.stamp && a.path == b.path && a.root == b.root;
    Rc::ptr_eq(a, b) || unchanged
}

struct Picture {
    bytes: glib::Bytes,
    texture: gdk::Texture,
}

struct Published {
    picture: Picture,
    kept: Option<Kept>,
}

/// How much of the height of its place a wide cover can take.
const SHARE: f64 = 0.48;

/// The names of the picture that a folder has for its songs, the preferred one first. Programs write
/// them with or without capital letters.
const COVERS: [&str; 6] = [
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "folder.jpg",
    "folder.jpeg",
    "folder.png",
];

/// The picture in the file, or else the cover in its folder.
fn read(path: &Path) -> Option<Picture> {
    let decode = |bytes| {
        let bytes = glib::Bytes::from_owned(bytes);
        let texture = unpack(&bytes)?;
        Some(Picture { bytes, texture })
    };
    if let Some(embedded) = tags::picture(path).ok().flatten().and_then(decode) {
        return Some(embedded);
    }
    let folder = disc::folder(path).or(path.parent())?;
    let files = fs::read_dir(folder).ok()?.flatten();
    let covers = files.filter_map(|file| {
        let name = file.file_name();
        let place = COVERS
            .iter()
            .position(|cover| name.eq_ignore_ascii_case(cover))?;
        Some((place, name, file.path()))
    });
    let mut covers: Vec<_> = covers.collect();
    covers.sort();
    let mut covers = covers.into_iter();
    covers.find_map(|(.., path)| fs::read(path).ok().and_then(decode))
}

/// Own the export on the same thread that writes it, so replacing it never unlinks on GTK's thread.
fn update(
    published: &mut Option<Published>,
    next: Option<Picture>,
    exporter: &Exporter,
) -> (Option<gdk::Texture>, Option<Export>) {
    let before = published.as_ref().map(|old| &old.picture.bytes);
    if before != next.as_ref().map(|picture| &picture.bytes) {
        *published = next.map(|picture| {
            let kept = exporter.keep(&picture.bytes);
            Published { picture, kept }
        });
    }
    published.as_ref().map_or((None, None), |published| {
        let export = published.kept.as_ref().map(Kept::export);
        (Some(published.picture.texture.clone()), export)
    })
}

mod imp {
    use super::super::super::icons::{self, Icon};
    use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    pub struct Cover {
        pub(super) picture: RefCell<Option<gdk::Texture>>,
        /// The width and height of a slot that stays the same. Without one, the cover is as wide
        /// as it can be, as high as the picture is then but no higher than wide or than `most`,
        /// and not there without a picture.
        pub(super) slot: Cell<Option<i32>>,
        pub(super) most: Cell<Option<i32>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Cover {
        const NAME: &'static str = "MediaOrganizerCover";
        type Type = super::Cover;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("cover");
            class.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Cover {}

    impl WidgetImpl for Cover {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            if self.slot.get().is_some() {
                gtk::SizeRequestMode::ConstantSize
            } else {
                gtk::SizeRequestMode::HeightForWidth
            }
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let size = self.slot.get().unwrap_or_else(|| {
                let picture = self.picture.borrow();
                match &*picture {
                    Some(picture) if orientation == gtk::Orientation::Vertical => {
                        let width = for_size.max(0);
                        let height = i64::from(width) * i64::from(picture.height());
                        let height = height / i64::from(picture.width().max(1));
                        let height =
                            i32::try_from(height).map_or(width, |height| height.min(width));
                        self.most.get().map_or(height, |most| height.min(most))
                    }
                    _ => 0,
                }
            });
            (size, size, -1, -1)
        }

        #[expect(clippy::cast_precision_loss, reason = "sizes in pixels are small")]
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let (width, height) = (widget.width() as f32, widget.height() as f32);
            let picture = self.picture.borrow();
            if let Some(picture) = &*picture {
                let (across, down) = (picture.width() as f32, picture.height() as f32);
                let scale = (width / across).min(height / down);
                let (across, down) = (across * scale, down * scale);
                let place = graphene::Rect::new(
                    ((width - across) / 2.0).round(),
                    ((height - down) / 2.0).round(),
                    across,
                    down,
                );
                // The others are rough where a picture is made much smaller.
                snapshot.append_scaled_texture(picture, gsk::ScalingFilter::Trilinear, &place);
                return;
            }
            let color = widget.color();
            let faint = color.with_alpha(0.2);
            let edge =
                gsk::RoundedRect::from_rect(graphene::Rect::new(0.0, 0.0, width, height), 0.0);
            snapshot.append_border(&edge, &[1.0; 4], &[faint; 4]);
            let size = icons::SIZE as f32;
            let corner = ((width - size) / 2.0, (height - size) / 2.0);
            snapshot.translate(&graphene::Point::new(corner.0.round(), corner.1.round()));
            Icon::Album.draw(snapshot.upcast_ref(), &color);
        }
    }
}

glib::wrapper! {
    /// A place for the picture of a song, which fits in it whole.
    pub struct Cover(ObjectSubclass<imp::Cover>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Cover {
    /// A square with sides of `size` pixels, which has an icon while there is no picture.
    pub(super) fn slot(size: i32) -> Self {
        let cover: Self = glib::Object::new();
        cover.imp().slot.set(Some(size));
        cover.set_valign(gtk::Align::Center);
        cover.set(None);
        cover
    }

    /// A cover as wide as its place, which is not there while there is no picture. It needs a
    /// [name](Self::name).
    pub(super) fn wide() -> Self {
        let cover: Self = glib::Object::new();
        cover.set(None);
        cover
    }

    /// Keep a wide cover from filling what `scrolled` shows, so that what is below it stays in view.
    pub(super) fn leave_room_in(&self, scrolled: &gtk::ScrolledWindow) {
        scrolled
            .vadjustment()
            .connect_page_size_notify(glib::clone!(
                #[weak(rename_to = cover)]
                self,
                move |shown| {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "sizes in pixels are small"
                    )]
                    let most = (shown.page_size() * SHARE) as i32;
                    cover.imp().most.set(Some(most));
                    // GTK forgets a request from within the layout that this is a part of.
                    cover.add_tick_callback(|cover, _| {
                        cover.queue_resize();
                        glib::ControlFlow::Break
                    });
                }
            ));
    }

    /// What assistive technologies call the picture.
    pub(super) fn name(&self, name: &str) {
        self.update_property(&[gtk::accessible::Property::Label(name)]);
    }

    fn set(&self, picture: Option<gdk::Texture>) {
        let any = picture.is_some();
        if self.imp().slot.get().is_none() {
            self.set_visible(any);
        } else {
            self.name(if any { tr!("Cover") } else { tr!("No cover") });
        }
        self.imp().picture.replace(picture);
        self.queue_resize();
        self.queue_draw();
    }

    #[cfg(test)]
    pub(super) fn picture(&self) -> Option<gdk::Texture> {
        self.imp().picture.borrow().clone()
    }
}

#[test]
fn a_file_without_a_stamp_is_read_again_with_its_tags() {
    use media_organizer::{
        library::{Content, FileId, Presence, RootId, Stamp},
        tags::Kept,
    };
    let entry = |stamp| {
        Rc::new(Entry {
            id: FileId(1),
            root: RootId(1),
            path: "a.flac".into(),
            stamp,
            content: Content::Unread,
            kept: Kept::default(),
            presence: Presence::Found,
            within: None,
        })
    };
    let outside = entry(None);
    assert!(same_picture(&outside, &Rc::clone(&outside)));
    assert!(!same_picture(&outside, &entry(None)));
    let stamp = Some(Stamp {
        size: 1,
        modified_ns: 1,
        device: 1,
        inode: 1,
    });
    assert!(same_picture(&entry(stamp), &entry(stamp)));
    assert!(!same_picture(&entry(stamp), &entry(None)));
}
