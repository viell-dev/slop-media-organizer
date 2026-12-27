//! The picture of videos, which libmpv draws with OpenGL on the thread of the window.
//!
//! The player that plays the videos is made together with the screen, as libmpv only shows a
//! picture if there is a place for it when a file is opened. Without a screen, a player of its own
//! plays the sound.

use std::{
    ffi::{CStr, c_char, c_int, c_uint, c_void},
    fmt, mem, ptr,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread,
};

use libmpv2::{Error, Mpv};
use libmpv2_sys::{
    MPV_RENDER_API_TYPE_OPENGL, mpv_opengl_fbo, mpv_opengl_init_params, mpv_render_context,
    mpv_render_context_create, mpv_render_context_free, mpv_render_context_render,
    mpv_render_context_set_update_callback, mpv_render_context_update, mpv_render_param,
    mpv_render_param_type, mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE as API_TYPE,
    mpv_render_param_type_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME as BLOCK_FOR_TARGET_TIME,
    mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y as FLIP_Y,
    mpv_render_param_type_MPV_RENDER_PARAM_INVALID as END,
    mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO as OPENGL_FBO,
    mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS as OPENGL_INIT_PARAMS,
    mpv_render_param_type_MPV_RENDER_PARAM_SKIP_RENDERING as SKIP_RENDERING,
    mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as FRAME,
};

use super::{CLOSE_TIME, Output, core, reason};

/// Returns the address of an OpenGL function, or null if there is none with this name.
pub type Address = fn(&CStr) -> *mut c_void;

type Changed = Box<dyn Fn() + Send + Sync>;

/// Where the picture of videos is drawn.
pub struct Screen {
    context: *mut mpv_render_context,
    /// A handle of its own, with which libmpv stays until the screen is gone.
    mpv: Option<Mpv>,
    /// The handle for the player, until that has it.
    pub(super) player: Option<Core>,
    /// Closed once the player has no use for libmpv any more.
    ended: Receiver<()>,
    changed: *mut Changed,
}

/// The libmpv that plays the videos.
pub(super) struct Core {
    pub mpv: Mpv,
    /// Closed with it, for the screen.
    pub running: Option<Sender<()>>,
}

impl Core {
    /// One that plays only the sound.
    pub fn sound(output: Output) -> Result<Self, Error> {
        Ok(Self {
            mpv: core(output, false)?,
            running: None,
        })
    }
}

impl fmt::Debug for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Screen").finish_non_exhaustive()
    }
}

/// Look up a function for libmpv.
#[expect(unsafe_code, reason = "libmpv calls this")]
unsafe extern "C" fn address(find: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: libmpv passes on what it was given while that is still there, and a name that ends in
    // NUL.
    let (find, name) = unsafe { (*find.cast::<Address>(), CStr::from_ptr(name)) };
    find(name)
}

/// Tell the window that there is something new to draw.
#[expect(unsafe_code, reason = "libmpv calls this")]
unsafe extern "C" fn changed(changed: *mut c_void) {
    // SAFETY: It was given this, which stays until it has forgotten about it.
    let changed = unsafe { &*changed.cast::<Changed>() };
    changed();
}

fn param<T>(kind: mpv_render_param_type, data: &mut T) -> mpv_render_param {
    mpv_render_param {
        type_: kind,
        data: ptr::from_mut(data).cast(),
    }
}

/// The end of a list of parameters.
const fn end() -> mpv_render_param {
    mpv_render_param {
        type_: END,
        data: ptr::null_mut(),
    }
}

/// Whether the OpenGL context of this thread belongs to Mesa's drivers for computers without a
/// usable graphics card.
///
/// # Safety
///
/// The addresses have to be those of the functions, and a context has to be current.
#[expect(unsafe_code, reason = "the bindings have no OpenGL")]
unsafe fn is_drawn_by_processor(find: Address) -> bool {
    const RENDERER: c_uint = 0x1F01;
    let get = find(c"glGetString");
    if get.is_null() {
        return false;
    }
    // SAFETY: This is the type of the function with that name. What it returns is null or a text
    // that ends in NUL and stays as long as the context.
    let name = unsafe {
        let get: unsafe extern "C" fn(c_uint) -> *const c_char = mem::transmute(get);
        let name = get(RENDERER);
        if name.is_null() {
            return false;
        }
        CStr::from_ptr(name).to_string_lossy()
    };
    ["llvmpipe", "softpipe"]
        .iter()
        .any(|driver| name.starts_with(driver))
}

impl Screen {
    /// A screen for the OpenGL context of this thread, which finds its functions with `find`. After
    /// each change of the picture, `then` is called on any thread.
    ///
    /// # Errors
    ///
    /// Fails with the reason if libmpv cannot draw with this context.
    ///
    /// # Safety
    ///
    /// The addresses have to be those of the functions. The same context has to be current whenever
    /// the screen is used or dropped.
    #[expect(unsafe_code, reason = "OpenGL draws in what is current")]
    pub unsafe fn new(
        output: Output,
        mut find: Address,
        then: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let failed = |error: Error| reason(&error);
        let mpv = core(output, true).map_err(failed)?;
        // SAFETY: The caller is responsible for this.
        if unsafe { is_drawn_by_processor(find) } {
            // This is libmpv's choice for slow computers. What it does otherwise makes some
            // versions of Mesa draw black. Before mpv 0.37, there was no other choice to undo.
            let _ = mpv.command("apply-profile", &["fast"]);
        }
        let own = mpv.create_client(None).map_err(failed)?;
        let mut functions = mpv_opengl_init_params {
            get_proc_address: Some(address),
            get_proc_address_ctx: ptr::from_mut(&mut find).cast(),
        };
        let mut params = [
            mpv_render_param {
                type_: API_TYPE,
                data: ptr::from_ref(MPV_RENDER_API_TYPE_OPENGL).cast_mut().cast(),
            },
            param(OPENGL_INIT_PARAMS, &mut functions),
            end(),
        ];
        let mut context = ptr::null_mut();
        // SAFETY: The handle is valid, and so is what the parameters point to. libmpv only looks for
        // functions during this call.
        let result = unsafe {
            mpv_render_context_create(&raw mut context, own.ctx.as_ptr(), params.as_mut_ptr())
        };
        if result < 0 {
            return Err(failed(Error::Raw(result)));
        }
        let then = Box::into_raw(Box::new(Box::new(then) as Changed));
        // SAFETY: The context is valid, and `then` stays for as long as it is.
        unsafe { mpv_render_context_set_update_callback(context, Some(changed), then.cast()) };
        let (running, ended) = channel();
        Ok(Self {
            context,
            mpv: Some(own),
            player: Some(Core {
                mpv,
                running: Some(running),
            }),
            ended,
            changed: then,
        })
    }

    /// Whether there is another picture than the one that was drawn last. To be asked after each
    /// change.
    #[must_use]
    pub fn is_due(&self) -> bool {
        #[expect(unsafe_code, reason = "the bindings have no call for this")]
        // SAFETY: The context is valid as long as this is.
        let flags = unsafe { mpv_render_context_update(self.context) };
        flags & u64::from(FRAME) != 0
    }

    /// Draw the picture into the framebuffer with this number, which has this size in pixels.
    pub fn draw(&self, framebuffer: c_int, width: c_int, height: c_int) {
        let mut target = mpv_opengl_fbo {
            fbo: framebuffer,
            w: width,
            h: height,
            internal_format: 0,
        };
        let (mut flip, mut block): (c_int, c_int) = (1, 0);
        self.render(&mut [
            param(OPENGL_FBO, &mut target),
            param(FLIP_Y, &mut flip),
            param(BLOCK_FOR_TARGET_TIME, &mut block),
            end(),
        ]);
    }

    /// Go on without drawing the picture. libmpv waits a while for each that is not drawn.
    pub fn skip(&self) {
        let (mut skip, mut block): (c_int, c_int) = (1, 0);
        self.render(&mut [
            param(SKIP_RENDERING, &mut skip),
            param(BLOCK_FOR_TARGET_TIME, &mut block),
            end(),
        ]);
    }

    fn render(&self, params: &mut [mpv_render_param]) {
        #[expect(unsafe_code, reason = "the bindings have no call for this")]
        // SAFETY: The context and what the parameters point to are valid, and the list has an end.
        unsafe {
            mpv_render_context_render(self.context, params.as_mut_ptr());
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        // A player that never got it has no use for it.
        self.player = None;
        let mpv = self.mpv.take();
        // The next call waits until the video is closed. If a file on a share that does not answer
        // holds that up, the app is better off without it.
        if self.ended.recv_timeout(CLOSE_TIME) == Err(RecvTimeoutError::Timeout) {
            mem::forget(mpv);
            return;
        }
        #[expect(unsafe_code, reason = "the bindings have no call for this")]
        // SAFETY: Nothing uses the context after this, and with it goes the only use of `changed`.
        let changed = unsafe {
            mpv_render_context_free(self.context);
            Box::from_raw(self.changed)
        };
        drop(changed);
        // This closes libmpv, which nothing has to wait for.
        thread::spawn(move || drop(mpv));
    }
}
