//! The drives that the desktop knows.

use std::{
    collections::{HashMap, HashSet},
    future,
    path::PathBuf,
    rc::Rc,
};

use gtk::{gio, glib, prelude::*};

use super::{Drive, Icon, Locations};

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
                let folder = mount.root().path()?;
                let volume = mount.volume();
                Some(Drive {
                    number: volume.as_ref().map(number),
                    icon: icon(volume.as_ref(), Some(&mount)),
                    name: mount.name().into(),
                    folder: Some(folder),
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
                icon: icon(Some(&volume), None),
                name: volume.name().into(),
                folder: None,
            });
        mounted.chain(others).collect()
    }
}

/// Use only what the desktop already knows. Asking a file system here could block the window
/// or mount a drive. A mount may have no volume, and a volume may have no drive.
fn icon(volume: Option<&gio::Volume>, mount: Option<&gio::Mount>) -> Icon {
    let class = volume.and_then(|volume| volume.identifier(gio::VOLUME_IDENTIFIER_KIND_CLASS));
    let drive = volume
        .and_then(gio::Volume::drive)
        .or_else(|| mount.and_then(gio::Mount::drive));
    let icons = [
        mount.map(gio::Mount::icon),
        volume.map(gio::Volume::icon),
        drive.map(|drive| drive.icon()),
    ];
    drive_icon(class.as_deref(), icons.into_iter().flatten())
}

/// The names of themed icons describe the medium, the drive or both. An optical drive can
/// itself be connected by USB. Removable media alone tell nothing about the connection.
fn drive_icon(class: Option<&str>, icons: impl Iterator<Item = gio::Icon>) -> Icon {
    if class == Some("network") {
        return Icon::NetworkDrive;
    }
    let themed = icons.filter_map(|icon| icon.downcast::<gio::ThemedIcon>().ok());
    let mut found = Icon::HardDisk;
    for name in themed.flat_map(|icon| icon.names()) {
        let name = name.as_str();
        if name.starts_with("media-optical") || name.starts_with("drive-optical") {
            return Icon::Disc;
        }
        if name.starts_with("folder-remote")
            || name.starts_with("network-server")
            || name.starts_with("drive-harddisk-network")
        {
            return Icon::NetworkDrive;
        }
        if name.split('-').any(|part| part == "usb") {
            found = Icon::UsbDrive;
        }
    }
    found
}

/// Whether changes to a folder can be followed, which is so on a drive that is known to be local.
pub(super) async fn can_follow(folder: &gio::File) -> bool {
    let drive = folder.query_filesystem_info_future(REMOTE, glib::Priority::DEFAULT);
    drive.await.is_ok_and(|drive| is_local(&drive))
}

/// The links in a folder that only the system itself uses, which only Windows has.
pub(super) fn own_links(_folder: &gio::File) -> impl Future<Output = HashSet<PathBuf>> {
    future::ready(HashSet::new())
}

/// The names that the system shows for folders in a folder in place of their own, which only
/// Windows has.
pub(super) fn other_names(_folder: &gio::File) -> impl Future<Output = HashMap<PathBuf, String>> {
    future::ready(HashMap::new())
}

/// Whether a drive is local, given its [`REMOTE`] attribute.
fn is_local(drive: &gio::FileInfo) -> bool {
    drive.has_attribute(REMOTE) && !drive.boolean(REMOTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_follow_the_desktop_even_for_a_disc_in_a_usb_drive() {
        let icon = |names: &[&str]| {
            let icons = names.iter().map(|name| gio::ThemedIcon::new(name).upcast());
            drive_icon(None, icons)
        };
        assert_eq!(icon(&[]), Icon::HardDisk);
        assert_eq!(icon(&["drive-removable-media"]), Icon::HardDisk);
        assert_eq!(
            icon(&["drive-harddisk", "drive-harddisk-usb"]),
            Icon::UsbDrive
        );
        assert_eq!(
            icon(&["drive-removable-media-usb-symbolic"]),
            Icon::UsbDrive
        );
        assert_eq!(
            icon(&["drive-harddisk-usb", "media-optical-cd-rom"]),
            Icon::Disc
        );
        assert_eq!(icon(&["drive-optical"]), Icon::Disc);
        assert_eq!(icon(&["folder-remote"]), Icon::NetworkDrive);
        assert_eq!(
            drive_icon(Some("network"), std::iter::empty()),
            Icon::NetworkDrive
        );
    }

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
