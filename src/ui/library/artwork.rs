//! The picture of the song that is played.

use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
};

use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::{
    library::{Entry, Song},
    tags,
};

/// Reads the picture of one song at a time, and shows it in every place for it.
#[derive(Default)]
pub(super) struct Artwork {
    covers: RefCell<Vec<Cover>>,
    /// The file that was asked for last.
    asked: RefCell<Option<Rc<Entry>>>,
    /// How often a file was asked for.
    number: Cell<u64>,
}

impl Artwork {
    /// Have `cover` show the picture as well.
    pub(super) fn show_in(&self, cover: &Cover) {
        self.covers.borrow_mut().push(cover.clone());
    }

    /// Show the picture of a song. The one before stays until this one has been read, as songs of
    /// an album have the same one.
    pub(super) fn show(self: &Rc<Self>, song: &Song) {
        let entry = &song.entry;
        let before = self.asked.replace(Some(Rc::clone(entry)));
        if before.is_some_and(|before| same_picture(&before, entry)) {
            return;
        }
        let path = song.path();
        self.number.update(|number| number + 1);
        let number = self.number.get();
        let artwork = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let picture = gio::spawn_blocking(move || read(&path)).await;
            let artwork = artwork.upgrade();
            if let Some(artwork) = artwork.filter(|artwork| artwork.number.get() == number) {
                let picture = picture.ok().flatten();
                for cover in &*artwork.covers.borrow() {
                    cover.set(picture.clone());
                }
            }
        });
    }
}

/// Whether two states of a file have the same picture. A file outside the library has no stamp to
/// tell, so it can have another one each time that it was read.
fn same_picture(a: &Rc<Entry>, b: &Rc<Entry>) -> bool {
    let unchanged = a.stamp.is_some() && a.stamp == b.stamp && a.path == b.path && a.root == b.root;
    Rc::ptr_eq(a, b) || unchanged
}

/// The picture of a file, if it has one that can be shown.
fn read(path: &Path) -> Option<gdk::Texture> {
    let picture = tags::picture(path).ok()??;
    gdk::Texture::from_bytes(&glib::Bytes::from_owned(picture)).ok()
}

mod imp {
    use super::super::super::icons::{self, Icon};
    use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    pub struct Cover {
        pub(super) picture: RefCell<Option<gdk::Texture>>,
        /// The width and height of a slot that stays the same. Without one, the cover is as wide
        /// as it can be, as high as the picture is then, and not there without a picture.
        pub(super) slot: Cell<Option<i32>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Cover {
        const NAME: &'static str = "SlopCover";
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
                        let height = i64::from(for_size.max(0)) * i64::from(picture.height());
                        i32::try_from(height / i64::from(picture.width().max(1))).unwrap_or(0)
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

    /// A cover as wide as its place, which is not there while there is no picture.
    pub(super) fn wide() -> Self {
        let cover: Self = glib::Object::new();
        cover.set(None);
        cover
    }

    fn set(&self, picture: Option<gdk::Texture>) {
        let label = if picture.is_some() {
            "Cover"
        } else {
            "No cover"
        };
        self.update_property(&[gtk::accessible::Property::Label(label)]);
        if self.imp().slot.get().is_none() {
            self.set_visible(picture.is_some());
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
    use slop_media_organizer::{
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
