//! The drives that the desktop knows.

use std::rc::Rc;

use gtk::{gio, glib, prelude::*};

use super::{Drive, Locations};

/// The file system attribute that tells network drives from local ones.
const REMOTE: &str = "filesystem::remote";

/// Has the drives, and tells about their changes.
pub(super) type Monitor = gio::VolumeMonitor;

impl Locations {
    /// Show the desktop's drives and follow them as they come, go, and are mounted and unmounted.
    pub(super) fn follow_drives(self: &Rc<Self>) {
        let monitor = gio::VolumeMonitor::get();
        let mount_changed = {
            let weak = Rc::downgrade(self);
            move |_: &gio::VolumeMonitor, _: &gio::Mount| {
                if let Some(this) = weak.upgrade() {
                    this.update_drives();
                }
            }
        };
        let volume_changed = {
            let weak = Rc::downgrade(self);
            move |_: &gio::VolumeMonitor, _: &gio::Volume| {
                if let Some(this) = weak.upgrade() {
                    this.update_drives();
                }
            }
        };
        monitor.connect_mount_added(mount_changed.clone());
        monitor.connect_mount_removed(mount_changed.clone());
        monitor.connect_mount_changed(mount_changed);
        monitor.connect_volume_added(volume_changed.clone());
        monitor.connect_volume_removed(volume_changed.clone());
        monitor.connect_volume_changed(volume_changed);
        self.monitor.replace(Some(monitor));
        self.update_drives();
    }

    /// Show the drives the desktop has now, if it is followed.
    pub(super) fn update_drives(&self) {
        let monitor = self.monitor.borrow().clone();
        if let Some(monitor) = monitor {
            self.set_drives(self.listed(&monitor));
        }
    }

    /// The desktop's drives by the names it gives them: the mounted ones that have a local path,
    /// then those that can be mounted.
    fn listed(&self, monitor: &gio::VolumeMonitor) -> Vec<Drive> {
        let number = |volume: &gio::Volume| {
            let mut volumes = self.volumes.borrow_mut();
            let known = volumes.iter().position(|known| known == volume);
            let index = known.unwrap_or_else(|| {
                volumes.push(volume.clone());
                volumes.len() - 1
            });
            u32::try_from(index).expect("fewer drives than that")
        };
        let mounts = monitor.mounts().into_iter();
        let mounted = mounts
            .filter(|mount| !mount.is_shadowed())
            .filter_map(|mount| {
                Some(Drive {
                    number: mount.volume().as_ref().map(number),
                    name: mount.name().into(),
                    folder: Some(mount.root().path()?),
                })
            });
        let volumes = monitor.volumes().into_iter();
        let others = volumes
            .filter(|volume| match volume.get_mount() {
                Some(mount) => mount.root().path().is_none(),
                None => volume.can_mount(),
            })
            .map(|volume| Drive {
                number: Some(number(&volume)),
                name: volume.name().into(),
                folder: None,
            });
        mounted.chain(others).collect()
    }
}

/// Whether changes to a folder can be followed, which is so on a drive that is known to be local.
pub(super) async fn can_follow(folder: &gio::File) -> bool {
    let drive = folder.query_filesystem_info_future(REMOTE, glib::Priority::DEFAULT);
    drive.await.is_ok_and(|drive| is_local(&drive))
}

/// Whether a drive is local, given its [`REMOTE`] attribute.
fn is_local(drive: &gio::FileInfo) -> bool {
    drive.has_attribute(REMOTE) && !drive.boolean(REMOTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drives_known_to_be_local_are_followed() {
        let drive = gio::FileInfo::new();
        assert!(!is_local(&drive), "not known");
        drive.set_attribute_boolean(REMOTE, true);
        assert!(!is_local(&drive));
        drive.set_attribute_boolean(REMOTE, false);
        assert!(is_local(&drive));
    }
}
