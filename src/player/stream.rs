//! Files that libmpv reads through this program.

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    io::{self, BufRead, Seek, SeekFrom},
    path::Path,
    ptr,
};

use libmpv2::{Error, Mpv, mpv_error};
use libmpv2_sys::{mpv_stream_cb_add_ro, mpv_stream_cb_info};

/// Something that libmpv can read. It does so on threads of its own, but one after the other.
pub(super) trait Stream: BufRead + Seek + Send + Sized {
    /// What its addresses start with, before `://` and the path.
    const NAME: &CStr;

    fn open(path: &Path) -> io::Result<Self>;

    /// How many bytes it has.
    fn size(&self) -> u64;
}

/// Let libmpv open the addresses of this kind.
pub(super) fn add<T: Stream>(mpv: &Mpv) -> Result<(), Error> {
    #[expect(
        unsafe_code,
        reason = "the bindings abort where a file cannot be opened"
    )]
    // SAFETY: The handle is valid as long as `mpv` is, and the name ends in NUL. The function needs no
    // data.
    let result = unsafe {
        let name = T::NAME.as_ptr();
        mpv_stream_cb_add_ro(mpv.ctx.as_ptr(), name, ptr::null_mut(), Some(open::<T>))
    };
    if result < 0 {
        return Err(Error::Raw(result));
    }
    Ok(())
}

#[expect(unsafe_code, reason = "libmpv calls this")]
unsafe extern "C" fn open<T: Stream>(
    _: *mut c_void,
    address: *mut c_char,
    info: *mut mpv_stream_cb_info,
) -> c_int {
    // SAFETY: libmpv gives an address that ends in NUL.
    let address = unsafe { CStr::from_ptr(address) };
    let path = address
        .to_str()
        .ok()
        .and_then(|text| text.split_once("://"));
    let stream = path.and_then(|(_, path)| T::open(Path::new(path)).ok());
    let Some(stream) = stream else {
        return mpv_error::LoadingFailed;
    };
    let info_of = mpv_stream_cb_info {
        cookie: Box::into_raw(Box::new(stream)).cast(),
        read_fn: Some(read::<T>),
        seek_fn: Some(seek::<T>),
        size_fn: Some(size::<T>),
        close_fn: Some(close::<T>),
        cancel_fn: None,
    };
    // SAFETY: libmpv has room for this here.
    unsafe { info.write(info_of) };
    0
}

#[expect(unsafe_code, reason = "libmpv calls this")]
unsafe extern "C" fn read<T: Stream>(stream: *mut c_void, into: *mut c_char, room: u64) -> i64 {
    // SAFETY: This is what `open` has made, which nothing else uses meanwhile.
    let stream = unsafe { &mut *stream.cast::<T>() };
    let Ok(bytes) = stream.fill_buf() else {
        return -1;
    };
    let count = bytes.len().min(usize::try_from(room).unwrap_or(usize::MAX));
    // SAFETY: libmpv has this much room.
    unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), into.cast(), count) };
    stream.consume(count);
    i64::try_from(count).unwrap_or(-1)
}

#[expect(unsafe_code, reason = "libmpv calls this")]
unsafe extern "C" fn seek<T: Stream>(stream: *mut c_void, to: i64) -> i64 {
    // SAFETY: As for `read`.
    let stream = unsafe { &mut *stream.cast::<T>() };
    let place = u64::try_from(to).ok();
    let place = place.and_then(|to| stream.seek(SeekFrom::Start(to)).ok());
    let place = place.and_then(|place| i64::try_from(place).ok());
    place.unwrap_or(mpv_error::Generic.into())
}

#[expect(unsafe_code, reason = "libmpv calls this")]
unsafe extern "C" fn size<T: Stream>(stream: *mut c_void) -> i64 {
    // SAFETY: As for `read`.
    let size = unsafe { &*stream.cast::<T>() }.size();
    i64::try_from(size).unwrap_or(mpv_error::Unsupported.into())
}

#[expect(unsafe_code, reason = "libmpv calls this")]
unsafe extern "C" fn close<T: Stream>(stream: *mut c_void) {
    // SAFETY: This is what `open` has made, which libmpv does not use any more.
    drop(unsafe { Box::from_raw(stream.cast::<T>()) });
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::Cursor,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use libmpv2::events::Event;

    use super::*;
    use crate::player::{
        Output, core,
        tests::{fixture, read_samples},
    };

    /// How many of the files are open.
    static OPEN: AtomicUsize = AtomicUsize::new(0);

    struct Kept(Cursor<Vec<u8>>);

    impl Drop for Kept {
        fn drop(&mut self) {
            OPEN.fetch_sub(1, Ordering::Relaxed);
        }
    }

    impl io::Read for Kept {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            self.0.read(into)
        }
    }

    impl BufRead for Kept {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            self.0.fill_buf()
        }

        fn consume(&mut self, amount: usize) {
            self.0.consume(amount);
        }
    }

    impl Seek for Kept {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.0.seek(to)
        }
    }

    impl Stream for Kept {
        const NAME: &CStr = c"kept";

        fn open(path: &Path) -> io::Result<Self> {
            let file = fs::read(path)?;
            OPEN.fetch_add(1, Ordering::Relaxed);
            Ok(Self(Cursor::new(file)))
        }

        fn size(&self) -> u64 {
            self.0.get_ref().len() as u64
        }
    }

    /// Play the sound at an address from so many seconds on.
    fn play(mpv: &Mpv, address: &str, start: f64) -> Result<Vec<f32>, Error> {
        let dir = tempfile::tempdir().unwrap();
        let samples = dir.path().join("samples");
        for (name, value) in [
            ("ao", "pcm"),
            ("ao-pcm-file", samples.to_str().unwrap()),
            ("ao-pcm-waveheader", "no"),
            ("audio-format", "float"),
            ("start", &start.to_string()),
        ] {
            mpv.set_property(name, value).unwrap();
        }
        mpv.command("loadfile", &[address]).unwrap();
        loop {
            match mpv.wait_event(10.0).expect("the file ends") {
                Ok(Event::EndFile(_)) => break,
                Err(error) => return Err(error),
                Ok(_) => {}
            }
        }
        assert_eq!(OPEN.load(Ordering::Relaxed), 0, "it is closed");
        // This closes the file with the samples.
        mpv.command("ao-reload", &[]).unwrap();
        Ok(read_samples(&samples))
    }

    #[test]
    fn libmpv_plays_what_this_program_reads() {
        let mpv = core(Output::Silent, false).unwrap();
        add::<Kept>(&mpv).unwrap();
        let path = fixture("tone.wav");
        let path = path.to_str().unwrap();
        for start in [0.0, 0.03] {
            let expected = play(&mpv, path, start).unwrap();
            assert!(expected.len() > 100);
            let heard = play(&mpv, &format!("kept://{path}"), start).unwrap();
            assert!(heard == expected, "from {start}");
        }
        assert!(play(&mpv, "kept://no such file", 0.0).is_err());
        assert!(add::<Kept>(&mpv).is_err(), "the name is taken");
    }
}
