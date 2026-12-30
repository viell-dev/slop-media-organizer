//! The picture of a video, or the visualizer in its place: in a panel below **Now Playing**, in the
//! theater above the player, or on the whole screen.
//!
//! Each is one widget over the rest of the window, which only gets another size and place. In another
//! part of the window, the picture of a video would lose its OpenGL context, and with that itself.

/// What libepoxy, which GTK uses, has under a name.
#[cfg_attr(windows, path = "video/exported/windows.rs")]
#[cfg_attr(not(windows), path = "video/exported/unix.rs")]
mod exported;
mod menu;
mod visualizer;

use std::{
    cell::{Cell, OnceCell, RefCell},
    ffi::{CStr, c_int, c_void},
    ptr,
    rc::Rc,
    time::Duration,
};

use futures_channel::mpsc;
use gtk::{accessible::Property, gdk, gio, glib, prelude::*};
use media_organizer::{
    player::{Contents, DiscAction, DiscMenu, Kind, Output, Player, Screen},
    tr, tr_in,
    visualizer::Style,
};

use super::panels::{close_button, heading};
use super::save_later::SaveLater;
use crate::ui::{appearance::Panel, context_menu, icons::Icon, show_hand};
use menu::{Choices, Styles};
pub(super) use visualizer::Shown;
use visualizer::Visualizer;

/// How long after a click to wait for a second one, which makes it one for the whole screen.
const CLICK: Duration = Duration::from_millis(250);

/// How long the player stays over the whole screen once the pointer rests.
const REST: Duration = Duration::from_millis(2500);

/// How far the arrow keys go.
const STEP: Duration = Duration::from_secs(5);

/// Where the picture is.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum View {
    #[default]
    Panel,
    /// Above the player, instead of all panels.
    Theater,
    Fullscreen,
}

/// What the user wants of the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Wish {
    OpenMenu,
    Navigate(DiscAction),
    /// Go this far from the current position, forward or back.
    GoBy(Duration, bool),
    GoTo(Duration),
    /// Play this title of the disc.
    Title(i64),
    /// Play this track, or none of its kind.
    Choose(Kind, Option<i64>),
}

/// The widgets around the picture.
struct Around {
    /// Everything below the title bar. The picture is over it.
    whole: gtk::Overlay,
    content: gtk::Box,
    /// The panels.
    columns: gtk::Widget,
    /// The player, with the line above it.
    line: gtk::Separator,
    player: gtk::Widget,
}

pub(super) struct Video {
    pub(super) panel: gtk::Box,
    /// The button of the player that opens and closes what there is to see, a video or the
    /// visualizer.
    pub(super) toggle: gtk::ToggleButton,
    pub(super) theater: gtk::Box,
    /// The places for the picture in the panel and in the theater.
    pub(super) places: [Place; 2],
    /// The button that closes the panel.
    close: gtk::Button,
    around: OnceCell<Around>,
    pub(super) area: gtk::GLArea,
    pub(super) visualizer: Visualizer,
    /// The size of the picture in pixels of the screen.
    size: Cell<(c_int, c_int)>,
    screen: RefCell<Option<Screen>>,
    /// Whether there was a try to have a screen.
    prepared: Cell<bool>,
    output: Output,
    /// Whether a video is played, and whether what is played is paused.
    shows: Cell<bool>,
    paused: Cell<bool>,
    in_menu: Cell<bool>,
    /// Whether the user wants the picture of videos, and the visualizer while none is played.
    watches: Cell<bool>,
    visualizes: Cell<bool>,
    view: Cell<View>,
    /// Where the picture was before it had the whole screen, and whether the window was maximized.
    before: Cell<View>,
    maximized: Cell<bool>,
    /// What had the keyboard before the theater.
    focus: glib::WeakRef<gtk::Widget>,
    /// The click that waits for a second one.
    click: RefCell<Option<glib::SourceId>>,
    /// Hides the player from the whole screen.
    rest: RefCell<Option<glib::SourceId>>,
    /// Where the pointer was last.
    pointer: Cell<(f64, f64)>,
    /// Keeps the screen on.
    inhibits: Cell<Option<u32>>,
    choices: Rc<Choices>,
    styles: Styles,
    save: OnceCell<Rc<SaveLater>>,
    /// Does what the user wants of the player.
    ask: Rc<OnceCell<Ask>>,
    position: Cell<Duration>,
}

type Ask = Box<dyn Fn(Wish)>;

/// An area for the picture, or for the reason why there is none, with the heading above it.
pub(super) struct Place {
    title: gtk::Label,
    /// The buttons that open the menu of a video and that of the visualizer.
    choices: gtk::MenuButton,
    styles: gtk::MenuButton,
    widget: gtk::Overlay,
    area: gtk::DrawingArea,
    pub(super) reason: gtk::Label,
}

impl Place {
    fn new(choices: &Choices, styles: &Styles) -> Self {
        let area = gtk::DrawingArea::builder().vexpand(true).build();
        let reason = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .margin_start(12)
            .margin_end(12)
            .visible(false)
            .build();
        let widget = gtk::Overlay::builder().child(&area).build();
        widget.add_overlay(&reason);
        Self {
            title: gtk::Label::new(None),
            choices: menu_button(tr!("Video menu"), &choices.model),
            styles: menu_button(tr_in!("visualizer", "Style"), &styles.model),
            widget,
            area,
            reason,
        }
    }

    /// Have the place in this column, below a heading with these buttons.
    fn build(&self, column: &gtk::Box, buttons: &[&gtk::Button]) {
        let head = heading(&self.title, buttons);
        head.insert_child_after(&self.choices, Some(&self.title));
        head.insert_child_after(&self.styles, Some(&self.choices));
        column.append(&head);
        column.append(&self.widget);
    }

    /// Make it one for a video or for the visualizer.
    fn set_video(&self, video: bool) {
        self.title.set_text(name(video));
        self.choices.set_visible(video);
        self.styles.set_visible(!video);
        self.widget.set_css_classes(&[if video {
            "video-place"
        } else {
            "visualizer-place"
        }]);
        self.reason
            .set_visible(video && !self.reason.text().is_empty());
    }
}

fn name(video: bool) -> &'static str {
    if video {
        tr!("Video")
    } else {
        tr!("Visualizer")
    }
}

/// The button that closes the panel with one of the two.
fn close_label(video: bool) -> &'static str {
    if video {
        tr!("Close Video")
    } else {
        tr!("Close Visualizer")
    }
}

/// The address of an OpenGL function. GTK calls them through libepoxy, which has a variable with
/// each of them.
fn function(name: &CStr) -> *mut c_void {
    let name = [b"epoxy_", name.to_bytes_with_nul()].concat();
    let name = CStr::from_bytes_with_nul(&name).expect("only its end is NUL");
    let variable = exported::address(name).cast::<*mut c_void>();
    #[expect(unsafe_code, reason = "the bindings of GTK have no OpenGL")]
    // SAFETY: What has such a name is a variable with an address, which stays as long as GTK.
    let function = unsafe { variable.as_ref() };
    function.copied().unwrap_or(ptr::null_mut())
}

/// The number of the framebuffer that GTK has chosen for the picture.
fn framebuffer() -> c_int {
    const DRAW_FRAMEBUFFER_BINDING: u32 = 0x8CA6;
    let get = function(c"glGetIntegerv");
    let mut number = 0;
    if !get.is_null() {
        #[expect(unsafe_code, reason = "the bindings of GTK have no OpenGL")]
        // SAFETY: This is the type of the function with that name, which writes one number.
        unsafe {
            let get: unsafe extern "C" fn(u32, *mut c_int) = std::mem::transmute(get);
            get(DRAW_FRAMEBUFFER_BINDING, &raw mut number);
        }
    }
    number
}

/// The button in a heading that opens a menu.
fn menu_button(label: &str, model: &gio::Menu) -> gtk::MenuButton {
    let button = gtk::MenuButton::builder()
        .child(&Icon::Choices.image())
        .tooltip_text(label)
        .menu_model(model)
        .focus_on_click(false)
        .valign(gtk::Align::Center)
        .build();
    show_hand(&button);
    button.update_property(&[Property::Label(label)]);
    if let Some(menu) = button.popover().and_downcast() {
        open_at_choice(&menu);
    }
    button
}

/// Have the same menu as in the heading open where the pointer is in the picture.
fn add_menu(picture: &impl IsA<gtk::Widget>, model: &gio::Menu) {
    let menu = gtk::PopoverMenu::builder()
        .menu_model(model)
        .has_arrow(false)
        .halign(gtk::Align::Start)
        .css_classes(["menu"])
        .build();
    menu.set_parent(picture);
    open_at_choice(&menu);
    picture.connect_destroy(glib::clone!(
        #[weak]
        menu,
        move |_| menu.unparent()
    ));
    let click = gtk::GestureClick::builder()
        .button(gdk::BUTTON_SECONDARY)
        .build();
    let weak = picture.downgrade();
    click.connect_pressed(move |_, _, x, y| {
        if let Some(picture) = weak.upgrade() {
            context_menu::open(&menu, &picture, x, y);
        }
    });
    picture.add_controller(click);
}

/// Have a list in this menu open where the current title, chapter or track is, which can be far from
/// its top.
fn open_at_choice(menu: &gtk::PopoverMenu) {
    let find = |kind: glib::Type| find(menu.upcast_ref(), &|widget| widget.type_().is_a(kind));
    let window = find(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>();
    let pages = find(gtk::Stack::static_type()).and_downcast::<gtk::Stack>();
    let (Some(window), Some(pages)) = (window, pages) else {
        return;
    };
    // On Wayland the menu can grow taller than the screen. Limit the list so it can scroll to
    // the current chapter.
    window.set_max_content_height(480);
    // The menu gets the size of the new page at once. Below a widget that is not made for menus, it
    // only does if it is told to.
    pages.set_interpolate_size(false);
    pages.connect_visible_child_notify(glib::clone!(
        #[weak]
        menu,
        move |_| {
            if menu.is_mapped() {
                menu.present();
            }
        }
    ));
    // There is something to scroll once the list has its size.
    window.vadjustment().connect_page_size_notify(glib::clone!(
        #[weak]
        pages,
        move |scroll| {
            let scroll = scroll.clone();
            glib::idle_add_local_once(move || show_choice(&pages, &scroll));
        }
    ));
}

/// Scroll to the item with the mark on the current page of a menu, if there is one.
fn show_choice(pages: &gtk::Stack, scroll: &gtk::Adjustment) {
    // GTK has no public type for the items of a menu.
    let is_chosen = |widget: &gtk::Widget| {
        let active = widget.find_property("active");
        active.is_some_and(|active| active.value_type() == bool::static_type())
            && widget.property("active")
    };
    let page = pages.visible_child();
    if let Some(item) = page.and_then(|page| find(&page, &is_chosen))
        && let Some(place) = item.compute_bounds(pages)
    {
        // This scrolls too, but only until the item is just there.
        item.grab_focus();
        let middle = f64::from(place.y() + place.height() / 2.0);
        scroll.set_value(middle - scroll.page_size() / 2.0);
    }
}

/// The first widget in this one, or itself, for which this is true.
fn find(widget: &gtk::Widget, is_it: &impl Fn(&gtk::Widget) -> bool) -> Option<gtk::Widget> {
    if is_it(widget) {
        return Some(widget.clone());
    }
    let mut children = std::iter::successors(widget.first_child(), gtk::Widget::next_sibling);
    children.find_map(|child| find(&child, is_it))
}

impl Video {
    /// The picture that `toggle` opens and closes.
    pub(super) fn new(output: Output, toggle: gtk::ToggleButton) -> Rc<Self> {
        let column = || {
            gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .css_classes(Panel::NowPlaying.classes())
                .visible(false)
                .build()
        };
        let (panel, theater) = (column(), column());
        let to_theater = gtk::Button::builder()
            .child(&Icon::Theater.image())
            .tooltip_text(tr!("Theater mode"))
            .action_name("win.theater")
            .focus_on_click(false)
            .valign(gtk::Align::Center)
            .build();
        show_hand(&to_theater);
        to_theater.update_property(&[Property::Label(tr!("Theater mode"))]);
        let ask: Rc<OnceCell<Ask>> = Rc::default();
        let asked = Rc::clone(&ask);
        let choices = Choices::new(move |wish| {
            if let Some(ask) = asked.get() {
                ask(wish);
            }
        });
        let visualizer = Visualizer::new();
        let styles = Styles::new(&visualizer);
        let places = [(); 2].map(|()| Place::new(&choices, &styles));
        let close = close_button(close_label(true), &panel);
        places[0].build(&panel, &[&to_theater, &close]);
        let leave = close_button(tr!("Close theater mode"), &theater);
        places[1].build(&theater, &[&leave]);
        let area = gtk::GLArea::builder()
            .auto_render(false)
            .focusable(true)
            .visible(false)
            .build();
        area.update_property(&[Property::Label(name(true))]);
        let video = Rc::new(Self {
            panel,
            toggle,
            theater,
            places,
            close: close.clone(),
            around: OnceCell::new(),
            area,
            visualizer,
            size: Cell::default(),
            screen: RefCell::default(),
            prepared: Cell::default(),
            output,
            shows: Cell::default(),
            paused: Cell::new(true),
            in_menu: Cell::new(false),
            watches: Cell::new(true),
            visualizes: Cell::default(),
            view: Cell::default(),
            before: Cell::default(),
            maximized: Cell::default(),
            focus: glib::WeakRef::new(),
            click: RefCell::default(),
            rest: RefCell::default(),
            pointer: Cell::default(),
            inhibits: Cell::default(),
            choices,
            styles,
            save: OnceCell::new(),
            ask,
            position: Cell::default(),
        });
        video.connect_closing(&close, &leave);
        video.connect_area();
        video.connect_clicks(&video.area);
        video.connect_clicks(&video.visualizer);
        add_menu(&video.area, &video.choices.model);
        add_menu(&video.visualizer, &video.styles.model);
        video
    }

    /// Have `ask` called with what the user wants of the player.
    pub(super) fn connect_asked(&self, ask: impl Fn(Wish) + 'static) {
        let set = self.ask.set(Box::new(ask));
        assert!(set.is_ok(), "there is one player");
    }

    fn ask(&self, wish: Wish) {
        if let Some(ask) = self.ask.get() {
            ask(wish);
        }
    }

    /// Offer what a video has to choose from.
    pub(super) fn set_contents(self: &Rc<Self>, contents: &Contents) {
        self.choices.show(contents);
        let active = contents.menu == DiscMenu::Shown;
        if self.in_menu.replace(active) == active {
            return;
        }
        if !active {
            return self.reveal_player();
        }
        if let Some(waiting) = self.click.take() {
            waiting.remove();
        }
        if let Some(around) = self.around.get() {
            around.whole.set_cursor(None);
        }
    }

    /// Follow the position in the video.
    pub(super) fn set_position(&self, position: Duration) {
        self.position.set(position);
        self.choices.follow(position);
        self.visualizer.follow();
    }

    fn connect_closing(self: &Rc<Self>, close: &gtk::Button, leave: &gtk::Button) {
        // Both hide what they are in, which is done here together with the rest.
        let weak = Rc::downgrade(self);
        close.connect_clicked(move |_| {
            if let Some(video) = weak.upgrade() {
                video.activate("win.picture");
            }
        });
        let weak = Rc::downgrade(self);
        leave.connect_clicked(move |_| {
            if let Some(video) = weak.upgrade() {
                video.set_view(View::Panel);
            }
        });
    }

    fn connect_area(self: &Rc<Self>) {
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(self);
        motion.connect_motion(move |motion, x, y| {
            // GTK also sends motion without a timestamp when keyboard focus changes.
            // A resting pointer would undo what the arrow key just selected.
            if motion.current_event_time() != gdk::CURRENT_TIME
                && let Some(video) = weak.upgrade()
                && video.in_menu.get()
            {
                video.point(x, y, DiscAction::Point);
            }
        });
        self.area.add_controller(motion);
        let weak = Rc::downgrade(self);
        self.area.connect_resize(move |_, width, height| {
            if let Some(video) = weak.upgrade() {
                video.size.set((width, height));
            }
        });
        let weak = Rc::downgrade(self);
        self.area.connect_render(move |_, _| {
            if let Some(video) = weak.upgrade()
                && let Some(screen) = &*video.screen.borrow()
            {
                let (width, height) = video.size.get();
                screen.draw(framebuffer(), width, height);
            }
            glib::Propagation::Stop
        });
        let weak = Rc::downgrade(self);
        self.area.connect_unrealize(move |area| {
            if let Some(video) = weak.upgrade() {
                area.make_current();
                video.screen.take();
            }
        });
    }

    fn point(&self, x: f64, y: f64, action: fn(f64, f64) -> DiscAction) {
        let x = x / f64::from(self.area.width());
        let y = y / f64::from(self.area.height());
        self.ask(Wish::Navigate(action(x, y)));
    }

    /// A click pauses, and two make the picture fill the screen or go back.
    fn connect_clicks(self: &Rc<Self>, picture: &impl IsA<gtk::Widget>) {
        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_PRIMARY)
            .build();
        let weak = Rc::downgrade(self);
        // A button can start a video before the second press of a double click.
        let menu = Rc::new(Cell::new(false));
        let first = Rc::clone(&menu);
        click.connect_pressed(move |_, presses, _, _| {
            let Some(video) = weak.upgrade() else {
                return;
            };
            if presses == 1 {
                first.set(video.in_menu.get());
            }
            if presses != 2 || first.get() || video.in_menu.get() {
                return;
            }
            if let Some(waiting) = video.click.take() {
                waiting.remove();
            } else {
                // The first one was taken for a single one.
                video.activate("win.play-pause");
            }
            video.activate("win.fullscreen");
        });
        let weak = Rc::downgrade(self);
        click.connect_released(move |_, presses, x, y| {
            let Some(video) = weak.upgrade().filter(|_| presses == 1) else {
                return;
            };
            if menu.get() || video.in_menu.get() {
                if menu.get() && video.in_menu.get() {
                    video.area.grab_focus();
                    video.point(x, y, DiscAction::Click);
                }
                return;
            }
            let weak = Rc::downgrade(&video);
            let waiting = glib::timeout_add_local_once(CLICK, move || {
                if let Some(video) = weak.upgrade() {
                    video.click.take();
                    video.activate("win.play-pause");
                }
            });
            if let Some(earlier) = video.click.replace(Some(waiting)) {
                earlier.remove();
            }
        });
        picture.add_controller(click);
    }

    fn activate(&self, action: &str) {
        // It says no if the command does not apply now.
        let _ = self.panel.activate_action(action, None);
    }

    /// What the window has below the title bar: the panels, and the `player` below them. The
    /// picture can be over all of it.
    pub(super) fn cover(
        self: &Rc<Self>,
        columns: &impl IsA<gtk::Widget>,
        player: &impl IsA<gtk::Widget>,
    ) -> gtk::Overlay {
        let line = gtk::Separator::new(gtk::Orientation::Horizontal);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(columns);
        content.append(&self.theater);
        content.append(&line);
        content.append(player);
        let whole = gtk::Overlay::builder().child(&content).build();
        whole.add_overlay(&self.area);
        whole.add_overlay(&self.visualizer);
        let weak = Rc::downgrade(self);
        whole.connect_get_child_position(move |whole, child| {
            let video = weak.upgrade()?;
            let pictures: [&gtk::Widget; 2] =
                [video.area.upcast_ref(), video.visualizer.upcast_ref()];
            if !pictures.contains(&child) {
                return None;
            }
            let place = match video.view.get() {
                View::Panel => &video.places[0].area,
                View::Theater => &video.places[1].area,
                View::Fullscreen => {
                    return Some(gdk::Rectangle::new(0, 0, whole.width(), whole.height()));
                }
            };
            let place = place.compute_bounds(whole)?;
            #[expect(clippy::cast_possible_truncation, reason = "these are whole numbers")]
            let [x, y, width, height] =
                [place.x(), place.y(), place.width(), place.height()].map(|size| size as i32);
            Some(gdk::Rectangle::new(x, y, width, height))
        });
        for place in &self.places {
            let whole = whole.downgrade();
            place.area.connect_resize(move |_, _, _| {
                if let Some(whole) = whole.upgrade() {
                    whole.queue_allocate();
                }
            });
        }
        self.choices.install(&whole);
        self.styles.install(&whole);
        self.connect_keys(&whole);
        self.connect_pointer(&whole);
        let around = Around {
            whole: whole.clone(),
            content,
            columns: columns.clone().upcast(),
            line,
            player: player.clone().upcast(),
        };
        assert!(self.around.set(around).is_ok(), "the window is built once");
        // The visualizer can have been left open.
        self.arrange();
        whole
    }

    /// Disc navigation while the picture has focus and playback keys in the larger views.
    fn connect_keys(self: &Rc<Self>, whole: &gtk::Overlay) {
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
            let Some(video) = weak.upgrade().filter(|_| modifiers.is_empty()) else {
                return glib::Propagation::Proceed;
            };
            if video.in_menu.get() && video.area.is_focus() {
                let action = match key {
                    gdk::Key::Left => Some(DiscAction::Left),
                    gdk::Key::Right => Some(DiscAction::Right),
                    gdk::Key::Up => Some(DiscAction::Up),
                    gdk::Key::Down => Some(DiscAction::Down),
                    gdk::Key::Return | gdk::Key::KP_Enter => Some(DiscAction::Select),
                    gdk::Key::BackSpace => Some(DiscAction::Back),
                    _ => None,
                };
                if let Some(action) = action {
                    video.ask(Wish::Navigate(action));
                    return glib::Propagation::Stop;
                }
            }
            if video.view.get() == View::Panel
                && !(key == gdk::Key::space && video.picture().has_focus())
            {
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::Escape => video.go_back(),
                gdk::Key::space => video.activate("win.play-pause"),
                gdk::Key::Left | gdk::Key::Right => {
                    video.ask(Wish::GoBy(STEP, key == gdk::Key::Right));
                }
                gdk::Key::Page_Up | gdk::Key::Page_Down => {
                    let forward = key == gdk::Key::Page_Down;
                    if let Some(start) = video.choices.beside(video.position.get(), forward) {
                        video.ask(Wish::GoTo(start));
                    }
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        whole.add_controller(keys);
    }

    /// Show the player over the whole screen while the pointer moves.
    fn connect_pointer(self: &Rc<Self>, whole: &gtk::Overlay) {
        let motion = gtk::EventControllerMotion::new();
        motion.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            if let Some(video) = weak.upgrade()
                // It also comes when something else moves below the pointer.
                && video.pointer.replace((x, y)) != (x, y)
                && video.view.get() == View::Fullscreen
                // Leave buttons near the bottom of the picture within reach.
                && (!video.in_menu.get() || y >= f64::from(video.area.height() - 8))
            {
                video.show_player();
            }
        });
        whole.add_controller(motion);
    }

    /// Show a message on the player even on the whole screen.
    pub(super) fn reveal_player(self: &Rc<Self>) {
        if self.view.get() == View::Fullscreen {
            self.show_player();
        }
    }

    fn show_player(self: &Rc<Self>) {
        let Some(around) = self.around.get() else {
            return;
        };
        around.player.set_visible(true);
        around.whole.set_cursor(None);
        let weak = Rc::downgrade(self);
        let rest = glib::timeout_add_local(REST, move || {
            let Some(video) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let Some(around) = video.around.get() else {
                return glib::ControlFlow::Break;
            };
            // The user is about to click there, or drags one of the tracks.
            let used = gtk::StateFlags::PRELIGHT | gtk::StateFlags::ACTIVE;
            if around.player.state_flags().intersects(used) {
                return glib::ControlFlow::Continue;
            }
            around.player.set_visible(false);
            if !video.in_menu.get() {
                around.whole.set_cursor_from_name(Some("none"));
            }
            video.rest.take();
            glib::ControlFlow::Break
        });
        if let Some(earlier) = self.rest.replace(Some(rest)) {
            earlier.remove();
        }
    }

    /// Have `player` show videos here. This is to be called before it gets the first one.
    pub(super) fn prepare(self: &Rc<Self>, player: &Player) {
        if self.prepared.replace(true) {
            return;
        }
        match self.open() {
            Ok(mut screen) => {
                player.set_screen(&mut screen);
                self.screen.replace(Some(screen));
            }
            Err(reason) => self.go_without_picture(&reason),
        }
    }

    /// Say in place of the picture that there is none for this reason. The sound is still heard.
    pub(super) fn go_without_picture(&self, reason: &str) {
        self.prepared.set(true);
        let text = tr!(
            "There is no picture, as OpenGL cannot be used: {reason}",
            reason
        );
        for place in &self.places {
            place.reason.set_text(&text);
        }
        self.arrange();
    }

    fn open(self: &Rc<Self>) -> Result<Screen, String> {
        self.area.realize();
        self.area.make_current();
        if let Some(error) = self.area.error() {
            return Err(error.message().to_owned());
        }
        let (send, mut news) = mpsc::unbounded();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while news.recv().await.is_ok()
                && let Some(video) = weak.upgrade()
            {
                video.changed();
            }
        });
        #[expect(unsafe_code, reason = "OpenGL draws in what is current")]
        // SAFETY: These are the functions that GTK uses. The context of the area is current now. GTK
        // makes it current to draw, and this module before each other use and at the end.
        unsafe {
            Screen::new(self.output, function, move || {
                // Nothing draws any more once the window has closed.
                let _ = send.unbounded_send(());
            })
        }
    }

    /// There can be another picture to draw.
    fn changed(&self) {
        let screen = self.screen.borrow();
        let Some(screen) = &*screen else {
            return;
        };
        self.area.make_current();
        // libmpv does not wait long for a picture to be drawn. While a video is paused, no other
        // one follows it.
        if !screen.is_due() && !self.paused.get() {
            return;
        }
        if self.area.is_mapped() {
            self.area.queue_render();
        } else {
            screen.skip();
        }
    }

    /// Follow the player: whether it has a video, and whether what it has is paused.
    pub(super) fn follow(self: &Rc<Self>, shows: bool, paused: bool) {
        self.paused.set(paused);
        if self.shows.replace(shows) != shows {
            self.change();
        }
        self.keep_awake();
        self.visualizer.follow();
    }

    /// Have the picture of videos open, and the visualizer while none is played, or not.
    pub(super) fn set_open(self: &Rc<Self>, watches: bool, visualizes: bool) {
        self.watches.set(watches);
        self.visualizes.set(visualizes);
        self.change();
    }

    /// Have the visualizer show the sound in this style.
    pub(super) fn set_style(&self, style: Style) {
        self.styles.choose(style);
    }

    /// Start listening after restoring the choices from the file.
    pub(super) fn keep_changes(&self, save: &Rc<SaveLater>) {
        assert!(self.save.set(Rc::clone(save)).is_ok());
        let save = Rc::clone(save);
        self.styles
            .action
            .connect_state_notify(move |_| save.later());
    }

    /// Open or close what there is for what is played now. The other of the two stays as it is.
    pub(super) fn change_open(self: &Rc<Self>) {
        let open = !self.is_open();
        if self.shows() {
            self.watches.set(open);
        } else {
            self.visualizes.set(open);
        }
        if !open {
            self.set_view(View::Panel);
        }
        self.change();
        self.save.get().expect("the player is ready").later();
    }

    /// Whether the picture of a video can be seen or, while none is played, the visualizer. In a
    /// larger place than the panel, a video can be seen while its panel is closed.
    pub(super) fn is_open(&self) -> bool {
        if self.shows() {
            self.watches() || self.view.get() != View::Panel
        } else {
            self.visualizes()
        }
    }

    pub(super) fn watches(&self) -> bool {
        self.watches.get()
    }

    pub(super) fn visualizes(&self) -> bool {
        self.visualizes.get()
    }

    /// Whether there is anything to see, in the panel or in a larger place.
    pub(super) fn has_picture(&self) -> bool {
        self.shows() || self.visualizes()
    }

    /// There is something else to see, or nothing.
    fn change(self: &Rc<Self>) {
        if !self.has_picture() {
            self.set_view(View::Panel);
        }
        self.arrange();
        if self.view.get() != View::Panel {
            self.picture().grab_focus();
        }
    }

    /// The widget with what there is to see.
    fn picture(&self) -> &gtk::Widget {
        if self.shows() {
            self.area.upcast_ref()
        } else {
            self.visualizer.upcast_ref()
        }
    }

    pub(super) fn shows(&self) -> bool {
        self.shows.get()
    }

    /// Have the desktop not turn the screen off while there is something to see.
    fn keep_awake(&self) {
        let large = self.view.get() == View::Fullscreen && self.visualizer.get_visible();
        let wanted =
            (self.area.get_visible() || large) && !self.paused.get() && !self.in_menu.get();
        let window = self.area.root().and_downcast::<gtk::Window>();
        let Some((window, app)) = window.and_then(|window| {
            let app = window.application()?;
            Some((window, app))
        }) else {
            return;
        };
        match self.inhibits.take() {
            Some(cookie) if !wanted => app.uninhibit(cookie),
            None if wanted => {
                // Translators: Desktops show this as the reason why the screen stays on.
                let why = Some(tr!("There is something to watch"));
                let flags = gtk::ApplicationInhibitFlags::IDLE;
                let cookie = app.inhibit(Some(&window), flags, why);
                self.inhibits
                    .set(Some(cookie).filter(|cookie| *cookie != 0));
            }
            cookie => self.inhibits.set(cookie),
        }
    }

    /// Go to the theater, or back from there.
    pub(super) fn change_theater(self: &Rc<Self>) {
        let theater = self.view.get() == View::Theater;
        self.set_view(if theater { View::Panel } else { View::Theater });
    }

    /// Have the picture fill the screen, or go back to where it was.
    pub(super) fn change_fullscreen(self: &Rc<Self>) {
        if self.view.get() == View::Fullscreen {
            self.go_back();
        } else {
            self.set_view(View::Fullscreen);
        }
    }

    /// Go one step back, from the whole screen to where the picture was before, or to the panel.
    fn go_back(self: &Rc<Self>) {
        let back = match self.view.get() {
            View::Fullscreen => self.before.get(),
            View::Theater | View::Panel => View::Panel,
        };
        self.set_view(back);
    }

    #[cfg(test)]
    pub(super) fn view(&self) -> View {
        self.view.get()
    }

    fn set_view(self: &Rc<Self>, view: View) {
        let from = self.view.replace(view);
        let Some(around) = self.around.get().filter(|_| from != view) else {
            return;
        };
        let window = self.area.root().and_downcast::<gtk::Window>();
        if from == View::Panel
            && let Some(focus) = window.as_ref().and_then(GtkWindowExt::focus)
        {
            self.focus.set(Some(&focus));
        }
        if view == View::Fullscreen {
            self.before.set(from);
            around.content.remove(&around.player);
            around.player.set_valign(gtk::Align::End);
            around.whole.add_overlay(&around.player);
            self.show_player();
        } else if from == View::Fullscreen {
            if let Some(rest) = self.rest.take() {
                rest.remove();
            }
            around.whole.remove_overlay(&around.player);
            around.player.set_valign(gtk::Align::Fill);
            around.player.set_visible(true);
            around.content.append(&around.player);
            around.whole.set_cursor(None);
        }
        if let Some(window) = &window
            && [from, view].contains(&View::Fullscreen)
        {
            self.fill_screen(window, view == View::Fullscreen);
        }
        self.arrange();
        if view == View::Panel && !self.in_menu.get() {
            if let Some(focus) = self.focus.upgrade() {
                focus.grab_focus();
            }
        } else {
            self.picture().grab_focus();
        }
    }

    /// Have the window fill the whole screen, or go back to how it was.
    fn fill_screen(&self, window: &gtk::Window, fills: bool) {
        if fills {
            self.maximized.set(window.is_maximized());
        }
        window.set_fullscreened(fills);
        // On Windows, both ways end that it is maximized.
        if cfg!(windows) && !fills && self.maximized.get() {
            window.maximize();
        }
    }

    /// Whether the window was maximized before the picture had the whole screen, if it has that.
    pub(super) fn was_maximized(&self) -> Option<bool> {
        (self.view.get() == View::Fullscreen).then(|| self.maximized.get())
    }

    /// The desktop has ended the whole screen by itself.
    pub(super) fn unfullscreened(self: &Rc<Self>) {
        if self.view.get() == View::Fullscreen {
            self.go_back();
        }
    }

    /// Have the button say what it opens and closes now, and whether that is open.
    fn show_toggle(&self) {
        let shows = self.shows();
        let (icon, tip) = if shows {
            (Icon::Video, tr!("Video (or the visualizer for songs)"))
        } else {
            (
                Icon::Visualizer,
                tr!("Visualizer (or the picture of a video)"),
            )
        };
        icon.show_in(&self.toggle);
        self.toggle.set_active(self.is_open());
        self.toggle.set_tooltip_text(Some(tip));
        self.toggle.update_property(&[Property::Label(name(shows))]);
    }

    /// Show what there is to be shown for the current view.
    fn arrange(&self) {
        let Some(around) = self.around.get() else {
            return;
        };
        let (shows, view) = (self.shows.get(), self.view.get());
        let visualizes = !shows && self.visualizes();
        self.show_toggle();
        for place in &self.places {
            place.set_video(!visualizes);
        }
        let label = close_label(!visualizes);
        self.close.set_tooltip_text(Some(label));
        self.close.update_property(&[Property::Label(label)]);
        self.panel
            .set_visible(visualizes || shows && self.watches());
        around.columns.set_visible(view == View::Panel);
        around.line.set_visible(view != View::Fullscreen);
        self.theater.set_visible(view != View::Panel);
        // On the whole screen, it could be seen behind the bars of the visualizer.
        if let Some(heading) = self.places[1].title.parent() {
            heading.set_visible(view == View::Theater);
        }
        self.area
            .set_visible(shows && self.is_open() && self.screen.borrow().is_some());
        self.visualizer.set_visible(visualizes);
        around.whole.queue_allocate();
        self.keep_awake();
    }
}
