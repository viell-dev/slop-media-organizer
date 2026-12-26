//! The settings of Windows. GTK only knows whether they ask for high contrast.

use std::rc::Rc;

use futures_channel::mpsc;
use gtk::glib;
use windows::{
    Foundation::TypedEventHandler,
    UI::ViewManagement::{UIColorType, UISettings},
    Win32::UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{
            SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        },
    },
};

use super::{Desktop, Preference};

/// Hears of changes until it is dropped.
pub(super) struct Source {
    settings: UISettings,
    handler: i64,
}

impl Source {
    /// Tell the preference to `desktop`, now and when it changes. There is no portal to ask.
    pub(super) fn new(_portal: &'static str, desktop: &Rc<Desktop>) -> Option<Self> {
        // Tests say what is preferred, whatever this computer has.
        if cfg!(test) {
            return None;
        }
        let settings = UISettings::new().ok()?;
        desktop.set(read(&settings));
        // Windows tells about changes on a thread of its own.
        let (send, mut news) = mpsc::unbounded();
        let changed = TypedEventHandler::new(move |_, _| {
            // This fails once nobody listens any more.
            let _ = send.unbounded_send(());
            Ok(())
        });
        let handler = settings.ColorValuesChanged(&changed).ok()?;
        let (weak, asked) = (Rc::downgrade(desktop), settings.clone());
        glib::spawn_future_local(async move {
            while news.recv().await.is_ok()
                && let Some(desktop) = weak.upgrade()
            {
                desktop.set(read(&asked));
            }
        });
        Some(Self { settings, handler })
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.settings.RemoveColorValuesChanged(self.handler);
    }
}

fn read(settings: &UISettings) -> Preference {
    // Windows has no name for the mode of apps here, only the colors that come with it.
    let background = settings.GetColorValue(UIColorType::Background);
    let is_dark = |color: windows::UI::Color| {
        let [r, g, b] = [color.R, color.G, color.B].map(u32::from);
        5 * g + 2 * r + b < 8 * 128
    };
    Preference {
        dark: background.is_ok_and(is_dark),
        contrast: has_high_contrast(),
    }
}

#[expect(
    unsafe_code,
    reason = "neither GTK nor WinRT tells this to a desktop app"
)]
fn has_high_contrast() -> bool {
    let size = u32::try_from(size_of::<HIGHCONTRASTW>()).expect("the structure is small");
    let mut contrast = HIGHCONTRASTW {
        cbSize: size,
        ..HIGHCONTRASTW::default()
    };
    // SAFETY: The call writes to the structure that goes with this setting and has the given size.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            Some((&raw mut contrast).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        )
    };
    result.is_ok() && contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
}
