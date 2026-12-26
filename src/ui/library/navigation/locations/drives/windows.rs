//! The drives of Windows. `GLib` does not tell when they change, and would ask for their names on
//! the main thread.

use std::{
    fs,
    path::{Component, Path, Prefix},
    rc::Rc,
};

use futures_channel::mpsc;
use gdk4_win32::{Win32Display, Win32DisplayFilterHandle, Win32MessageFilterReturn};
use gtk::{gdk, gio, glib, prelude::*};
use windows::{
    Win32::{
        Foundation::{ERROR_NOT_READY, NO_ERROR},
        NetworkManagement::WNet::WNetGetConnectionW,
        Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, GetDriveTypeW, GetLogicalDrives},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            WindowsProgramming::DRIVE_REMOTE,
        },
        UI::{
            Shell::{SHFILEINFOW, SHGFI_DISPLAYNAME, SHGetFileInfoW},
            WindowsAndMessaging::{DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, WM_DEVICECHANGE},
        },
    },
    core::{HSTRING, PWSTR},
};

use super::{Drive, Locations};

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
            let name = match share(&letter) {
                Some(share) => Some(share_name(&share, &letter)),
                None if is_remote(&top) => None,
                None if is_empty(&top) => return None,
                None => name(&top),
            };
            Some(Drive {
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

/// Whether a drive is on another computer, which also tells for a share that is not connected now.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
fn is_remote(top: &str) -> bool {
    // SAFETY: The call only reads the text, which ends with a zero.
    unsafe { GetDriveTypeW(&HSTRING::from(top)) == DRIVE_REMOTE }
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

/// The name that the Explorer gives a drive.
#[expect(unsafe_code, reason = "GLib only gives it on the main thread")]
fn name(top: &str) -> Option<String> {
    let mut info = SHFILEINFOW::default();
    let size = u32::try_from(size_of::<SHFILEINFOW>()).ok()?;
    // SAFETY: The call writes to the structure, which has the given size.
    let found = unsafe {
        SHGetFileInfoW(
            &HSTRING::from(top),
            FILE_FLAGS_AND_ATTRIBUTES::default(),
            Some(&raw mut info),
            size,
            SHGFI_DISPLAYNAME,
        )
    };
    let name = info.szDisplayName.split(|&unit| unit == 0).next()?;
    (found != 0 && !name.is_empty()).then(|| String::from_utf16_lossy(name))
}

/// Lets a thread ask the Explorer's part of Windows, until it is dropped.
struct Apartment {
    entered: bool,
}

impl Apartment {
    #[expect(unsafe_code, reason = "the crate has no safe way")]
    fn new() -> Self {
        // SAFETY: The thread leaves the apartment again below.
        let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            entered: entered.is_ok(),
        }
    }
}

impl Drop for Apartment {
    #[expect(unsafe_code, reason = "the crate has no safe way")]
    fn drop(&mut self) {
        if self.entered {
            // SAFETY: This goes with the successful call above, on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Whether changes to a folder can be followed, which is so on a drive that is known to be local.
pub(super) async fn can_follow(folder: &gio::File) -> bool {
    let Some(folder) = folder.path() else {
        return false;
    };
    let local = gio::spawn_blocking(move || is_local(&folder));
    local.await.is_ok_and(|local| local)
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
        assert!(!is_remote(&top));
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
