//! Without a locale in the environment, `GLib` on Windows goes by the regional format.
//! The user can choose a different language for the desktop.

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "Windows gives the display languages in a buffer supplied by the caller"
)]
pub(super) fn languages() -> Option<Vec<String>> {
    use std::env;

    use windows::{
        Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME},
        core::PWSTR,
    };

    if ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .any(|key| env::var_os(key).is_some_and(|value| !value.is_empty()))
    {
        return None;
    }

    let (mut count, mut length) = (0, 0);
    // SAFETY: With no buffer and length zero, Windows only returns the size in wide characters.
    unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &raw mut count, None, &raw mut length)
    }
    .ok()?;
    let mut buffer = vec![0; length as usize];
    // SAFETY: The buffer has room for length wide characters. A larger list fails the call.
    unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &raw mut count,
            Some(PWSTR(buffer.as_mut_ptr())),
            &raw mut length,
        )
    }
    .ok()?;
    Some(names(&buffer))
}

fn names(buffer: &[u16]) -> Vec<String> {
    let mut result = Vec::new();
    for name in buffer
        .split(|&c| c == 0)
        .take_while(|name| !name.is_empty())
    {
        let name = String::from_utf16_lossy(name).replace('-', "_");
        // As with GLib, try sv_SE and then sv before going to the next preference.
        let base = name.split_once('_').map(|(base, _)| base.to_owned());
        result.push(name);
        result.extend(base);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_goes_before_the_next_region() {
        let list: Vec<_> = "sv-SE\0en-US\0de\0\0".encode_utf16().collect();
        assert_eq!(names(&list), ["sv_SE", "sv", "en_US", "en", "de"]);
    }
}
