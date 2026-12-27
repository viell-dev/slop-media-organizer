//! The moment at which libmpv has opened a file and made nothing of its sound yet, and what it says
//! about one that it cannot open.
//!
//! The bindings leave this out, as they do all of libmpv's hooks.

use libmpv2::{
    Error, Mpv,
    events::{Event, mpv_event_id},
};
use libmpv2_sys::{mpv_event_hook, mpv_hook_add, mpv_hook_continue, mpv_request_log_messages};

/// What a player has to tell.
pub(super) enum News<'a> {
    Event(Result<Event<'a>, Error>),
    /// It has written this into its log, as asked for with [`listen`]. That can come after the event
    /// that it is about.
    Said(&'a str),
    /// It has opened a file, and does nothing with it before [`Opened::go_on`].
    Opened(Opened),
}

/// A file that waits.
#[must_use = "the player waits for it"]
pub(super) struct Opened(u64);

impl Opened {
    /// Let the player, whose news it was, go on with the file.
    pub(super) fn go_on(self, mpv: &Mpv) {
        #[expect(unsafe_code, reason = "the bindings have no call for this")]
        // SAFETY: The handle is valid as long as `mpv` is. A wrong number only gives an error.
        unsafe {
            mpv_hook_continue(mpv.ctx.as_ptr(), self.0);
        }
    }
}

/// Have libmpv wait after it has opened a file, each time.
pub(super) fn wait(mpv: &Mpv) -> Result<(), Error> {
    let name = c"on_preloaded".as_ptr();
    #[expect(unsafe_code, reason = "the bindings have no call for this")]
    // SAFETY: The handle is valid as long as `mpv` is, and the name ends in NUL.
    let result = unsafe { mpv_hook_add(mpv.ctx.as_ptr(), 0, name, 0) };
    if result < 0 {
        return Err(Error::Raw(result));
    }
    Ok(())
}

/// Have libmpv say what goes wrong.
pub(super) fn listen(mpv: &Mpv) -> Result<(), Error> {
    let level = c"error".as_ptr();
    #[expect(unsafe_code, reason = "the bindings have no call for this")]
    // SAFETY: The handle is valid as long as `mpv` is, and the level ends in NUL.
    let result = unsafe { mpv_request_log_messages(mpv.ctx.as_ptr(), level) };
    if result < 0 {
        return Err(Error::Raw(result));
    }
    Ok(())
}

/// Wait for as long as it takes.
pub(super) const FOREVER: f64 = -1.0;

/// The next of a player's news, if there is any within this many seconds.
pub(super) fn next(mpv: &Mpv, wait: f64) -> Option<News<'_>> {
    let event = mpv.wait_event(wait)?;
    if let Ok(Event::Deprecated(raw)) = &event
        && raw.event_id == mpv_event_id::Hook
    {
        #[expect(unsafe_code, reason = "the bindings do not read this event")]
        // SAFETY: An event of this kind has this data, until the next event is taken.
        let hook = unsafe { &*raw.data.cast::<mpv_event_hook>() };
        return Some(News::Opened(Opened(hook.id)));
    }
    Some(match event {
        Ok(Event::LogMessage { text, .. }) => News::Said(text),
        // Nothing else has a path in it, which can be no valid text.
        Err(Error::InvalidUtf8) => News::Said(""),
        event => News::Event(event),
    })
}
