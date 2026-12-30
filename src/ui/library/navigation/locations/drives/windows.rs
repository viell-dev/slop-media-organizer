//! The drives of Windows. `GLib` does not tell when they change, and would ask for their names on
//! the main thread.

use std::{
    collections::{HashMap, HashSet},
    fs,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
    rc::Rc,
};

use futures_channel::mpsc;
use gdk4_win32::{Win32Display, Win32DisplayFilterHandle, Win32MessageFilterReturn};
use gtk::{gdk, gio, glib, prelude::*};
use media_organizer::apartment::Apartment;
use windows::{
    Win32::{
        Foundation::{ERROR_NOT_READY, HANDLE, NO_ERROR},
        NetworkManagement::WNet::WNetGetConnectionW,
        Storage::FileSystem::{
            BusTypeUsb, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM,
            FILE_FLAGS_AND_ATTRIBUTES, GetDriveTypeW, GetLogicalDrives,
        },
        System::{
            IO::DeviceIoControl,
            Ioctl::{
                IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
                STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
            },
            WindowsProgramming::{DRIVE_CDROM, DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE},
        },
        UI::{
            Shell::{SHFILEINFOW, SHGFI_DISPLAYNAME, SHGetFileInfoW},
            WindowsAndMessaging::{DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, WM_DEVICECHANGE},
        },
    },
    core::{HSTRING, PWSTR},
};

use super::{Drive, Icon, Locations};

/// Tells about changes of the drives until it is dropped.
pub(super) struct Monitor {
    changed: mpsc::UnboundedSender<()>,
    _messages: Option<Win32DisplayFilterHandle>,
}

impl Locations {
    /// Show the drives and follow them as they come and go.
    pub(super) fn follow_drives(self: &Rc<Self>) {
        let (changed, mut news) = mpsc::unbounded();
        let told = changed.clone();
        let display = gdk::Display::default().and_downcast::<Win32Display>();
        let messages = display.map(|display| {
            display.add_filter(move |_, message, _| {
                let what = u32::try_from(message.wParam.0).unwrap_or_default();
                if message.message == WM_DEVICECHANGE
                    && [DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE].contains(&what)
                {
                    // This fails once the window has closed.
                    let _ = told.unbounded_send(());
                }
                Win32MessageFilterReturn::Continue
            })
        });
        self.monitor.replace(Some(Monitor {
            changed,
            _messages: messages,
        }));
        self.update_drives();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while news.recv().await.is_ok() {
                // Every window of the app is told about a change.
                while news.try_recv().is_ok() {}
                let drives = gio::spawn_blocking(drives).await;
                let Some(this) = weak.upgrade() else {
                    break;
                };
                this.set_drives(drives.expect("listing drives does not panic"));
            }
        });
    }

    /// Show the drives that there are now, if they are followed.
    pub(super) fn update_drives(&self) {
        if let Some(monitor) = &*self.monitor.borrow() {
            let _ = monitor.changed.unbounded_send(());
        }
    }
}

/// The drives with a letter, except for those without a disc or card.
fn drives() -> Vec<Drive> {
    #[expect(unsafe_code, reason = "the standard library has no such list")]
    // SAFETY: The call has no conditions.
    let letters = unsafe { GetLogicalDrives() };
    let _apartment = Apartment::new();
    (b'A'..=b'Z')
        .enumerate()
        .filter(|(bit, _)| letters >> bit & 1 == 1)
        .map(|(_, letter)| format!("{}:", char::from(letter)))
        .filter_map(|letter| {
            let top = format!("{letter}\\");
            // Anything else would wait for the other computer, which can be out of reach.
            let (name, icon) = match share(&letter) {
                Some(share) => (Some(share_name(&share, &letter)), Icon::NetworkDrive),
                None => match drive_type(&top) {
                    DRIVE_REMOTE => (None, Icon::NetworkDrive),
                    _ if is_empty(&top) => return None,
                    kind => (name(Path::new(&top)), local_icon(kind, || is_usb(&letter))),
                },
            };
            Some(Drive {
                icon,
                number: None,
                name: name.unwrap_or_else(|| top.clone()),
                folder: Some(top.into()),
            })
        })
        .collect()
}

/// The network share that has a letter, if it is one.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
fn share(letter: &str) -> Option<String> {
    let mut share = [0; 1024];
    let mut length = u32::try_from(share.len()).ok()?;
    let start = PWSTR(share.as_mut_ptr());
    // SAFETY: The call writes at most `length` units to the buffer, which has as many.
    let result =
        unsafe { WNetGetConnectionW(&HSTRING::from(letter), Some(start), &raw mut length) };
    let share = share.split(|&unit| unit == 0).next()?;
    (result == NO_ERROR).then(|| String::from_utf16_lossy(share))
}

/// This also tells about a share that is not connected now.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
fn drive_type(top: &str) -> u32 {
    // SAFETY: The call only reads the text, which ends with a zero.
    unsafe { GetDriveTypeW(&HSTRING::from(top)) }
}

/// USB hard disks can be fixed drives and a removable drive can be a card reader.
fn local_icon(kind: u32, usb: impl Fn() -> bool) -> Icon {
    match kind {
        DRIVE_CDROM => Icon::Disc,
        DRIVE_FIXED | DRIVE_REMOVABLE if usb() => Icon::UsbDrive,
        _ => Icon::HardDisk,
    }
}

/// Ask for the connection of the volume, without asking for access to its contents.
#[expect(
    unsafe_code,
    reason = "the standard library does not report the storage bus"
)]
fn is_usb(letter: &str) -> bool {
    let path = format!(r"\\.\{letter}");
    let Ok(volume) = fs::File::options().access_mode(0).open(path) else {
        return false;
    };
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let mut device = STORAGE_DEVICE_DESCRIPTOR::default();
    let input = u32::try_from(size_of_val(&query)).expect("a small query");
    let output = u32::try_from(size_of_val(&device)).expect("a small descriptor");
    let mut returned = 0;
    // SAFETY: The volume stays open for this synchronous call. The input and output buffers
    // have the sizes given, and the descriptor consists only of integers.
    let read = unsafe {
        DeviceIoControl(
            HANDLE(volume.as_raw_handle()),
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            input,
            Some((&raw mut device).cast()),
            output,
            Some(&raw mut returned),
            None,
        )
    };
    read.is_ok() && returned >= output && device.BusType == BusTypeUsb
}

/// What the Explorer calls a share with a letter, unless the user has named it.
fn share_name(share: &str, letter: &str) -> String {
    match share.rsplit_once('\\') {
        Some((place, name)) => format!("{name} ({place}) ({letter})"),
        None => format!("{share} ({letter})"),
    }
}

fn is_empty(top: &str) -> bool {
    let error = fs::metadata(top).err();
    let code = error.and_then(|error| error.raw_os_error());
    code.and_then(|code| u32::try_from(code).ok()) == Some(ERROR_NOT_READY.0)
}

/// The name that the Explorer gives a drive or a folder.
#[expect(unsafe_code, reason = "GLib only gives it on the main thread")]
fn name(path: &Path) -> Option<String> {
    let mut info = SHFILEINFOW::default();
    let size = u32::try_from(size_of::<SHFILEINFOW>()).ok()?;
    // SAFETY: The call writes to the structure, which has the given size.
    let found = unsafe {
        SHGetFileInfoW(
            &HSTRING::from(path),
            FILE_FLAGS_AND_ATTRIBUTES::default(),
            Some(&raw mut info),
            size,
            SHGFI_DISPLAYNAME,
        )
    };
    let name = info.szDisplayName.split(|&unit| unit == 0).next()?;
    (found != 0 && !name.is_empty()).then(|| String::from_utf16_lossy(name))
}

/// Whether changes to a folder can be followed, which is so on a drive that is known to be local.
pub(super) async fn can_follow(folder: &gio::File) -> bool {
    let Some(folder) = folder.path() else {
        return false;
    };
    let local = gio::spawn_blocking(move || is_local(&folder));
    local.await.is_ok_and(|local| local)
}

/// The links in a folder that only Windows itself uses, by their names. A home folder has some for
/// old programs, such as **My Documents** beside **Documents**, and nobody can list what is in them.
pub(super) async fn own_links(folder: &gio::File) -> HashSet<PathBuf> {
    const OWN: u32 = FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0;
    let Some(folder) = folder.path() else {
        return HashSet::new();
    };
    let links = gio::spawn_blocking(move || {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        // These are the attributes of a link itself.
        let own = entries.filter(|entry| {
            let entry = entry.metadata();
            entry.is_ok_and(|entry| entry.file_attributes() & OWN == OWN)
        });
        own.map(|entry| entry.file_name().into()).collect()
    });
    links.await.unwrap_or_default()
}

/// The names that the Explorer shows for folders in a folder in place of their own, such as “Musik”
/// for `Music` in the home folder of a Swedish Windows.
pub(super) async fn other_names(folder: &gio::File) -> HashMap<PathBuf, String> {
    // The Explorer only looks for a name in the `desktop.ini` of such a folder.
    const MARKED: u32 = FILE_ATTRIBUTE_READONLY.0 | FILE_ATTRIBUTE_SYSTEM.0;
    let Some(folder) = folder.path() else {
        return HashMap::new();
    };
    let names = gio::spawn_blocking(move || {
        let _apartment = Apartment::new();
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        let marked = entries.filter(|entry| {
            let entry = entry.metadata();
            entry.is_ok_and(|entry| entry.is_dir() && entry.file_attributes() & MARKED != 0)
        });
        let names = marked.filter_map(|entry| {
            let shown = name(&entry.path())?;
            (*entry.file_name() != *shown).then(|| (entry.file_name().into(), shown))
        });
        names.collect()
    });
    names.await.unwrap_or_default()
}

/// Whether a folder is on this computer. A network drive turns out to be a share.
fn is_local(folder: &Path) -> bool {
    let real = fs::canonicalize(folder);
    real.is_ok_and(|real| match real.components().next() {
        Some(Component::Prefix(prefix)) => {
            !matches!(prefix.kind(), Prefix::VerbatimUNC(..) | Prefix::UNC(..))
        }
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    #[test]
    fn the_drive_of_windows_is_listed_and_local() {
        let system = env::var("SystemDrive").unwrap();
        let top = format!("{system}\\");
        let drives = drives();
        let folder = |drive: &&Drive| drive.folder.as_deref() == Some(Path::new(&top));
        let drive = drives.iter().find(folder).unwrap();
        assert!(drive.name.contains(&system), "{drive:?}");
        assert!(is_local(Path::new(&top)));
        assert!(!is_local(Path::new("C:\\no such folder")), "not known");
        assert_eq!(share(&system), None);
        assert_ne!(drive_type(&top), DRIVE_REMOTE);
        assert!(matches!(drive.icon, Icon::HardDisk | Icon::UsbDrive));
    }

    #[test]
    fn only_a_usb_connection_gives_a_usb_icon() {
        for kind in [DRIVE_FIXED, DRIVE_REMOVABLE] {
            assert_eq!(local_icon(kind, || true), Icon::UsbDrive);
            assert_eq!(local_icon(kind, || false), Icon::HardDisk);
        }
        assert_eq!(local_icon(DRIVE_CDROM, || unreachable!()), Icon::Disc);
    }

    #[test]
    fn a_share_is_called_as_in_the_explorer() {
        for (share, name) in [
            (r"\\nas\Music", r"Music (\\nas) (M:)"),
            (r"\\nas\Media\Music", r"Music (\\nas\Media) (M:)"),
        ] {
            assert_eq!(share_name(share, "M:"), name);
        }
    }

    /// Each computer has a share of its system drive for administrators.
    #[test]
    fn shares_are_not_local() {
        let share = Path::new(r"\\localhost\C$\");
        if share.is_dir() {
            assert!(!is_local(share));
        }
    }
}
