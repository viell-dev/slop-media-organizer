//! The page about newer versions of the app. Not every copy of the app has it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{accessible::Relation, glib, prelude::*};
use media_organizer::{VERSION, tr, tr_in, update::Channel};
use semver::Version;

use super::{
    Settings,
    advanced::Lock,
    dialog::{Category, Draft, Page, note},
    flag,
};
use crate::ui::{dialog, library::Updates};

const LOOK: (&str, &str) = ("Updates", "look");
const CHANNEL: (&str, &str) = ("Updates", "channel");

/// Every channel with its name in the settings file.
const CHANNELS: [(Channel, &str); 4] = [
    (Channel::Stable, "stable"),
    (Channel::Candidate, "rc"),
    (Channel::Beta, "beta"),
    (Channel::Alpha, "alpha"),
];

pub(super) fn load(file: &glib::KeyFile) -> Option<bool> {
    flag(file, LOOK)
}

pub(super) fn load_channel(file: &glib::KeyFile) -> Option<Channel> {
    let stored = file.string(CHANNEL.0, CHANNEL.1).ok()?;
    let mut channels = CHANNELS.iter();
    channels.find_map(|(channel, name)| (*name == stored).then_some(*channel))
}

pub(super) fn store(look: bool, channel: Channel, file: &glib::KeyFile) {
    file.set_boolean(LOOK.0, LOOK.1, look);
    let name = CHANNELS.iter().find(|(other, _)| *other == channel);
    let (_, name) = name.expect("every channel is there");
    file.set_string(CHANNEL.0, CHANNEL.1, name);
}

/// The page, with what is known about this version and newer ones.
pub(super) fn page(draft: &Rc<Draft>, updates: &Rc<Updates>, lock: &Rc<Lock>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let about = note("");
    updates.describe_in(&about);
    let check = gtk::Button::builder()
        .label(tr!("Check for _Updates"))
        .use_underline(true)
        .halign(gtk::Align::Start)
        .build();
    check.connect_clicked(glib::clone!(
        #[weak]
        updates,
        #[weak]
        draft,
        move |_| updates.check(draft.read(|settings| settings.channel))
    ));
    content.append(&about);
    content.append(&check);
    let automatic = dialog::option(
        &content,
        tr!("Check auto_matically"),
        &note(tr!(
            "When the app starts, and once a day while it is open. A button in the title bar then \
             offers a new version. It is only installed if you choose that. The app asks GitHub \
             for the list of versions, and sends nothing about your library."
        )),
    );
    automatic.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |automatic| {
            let updates = automatic.is_active();
            draft.change(|settings| settings.updates = updates);
        }
    ));
    let channels = Channels::new(draft, lock);
    content.append(&channels.content);
    Page {
        category: Category::App,
        key: "updates",
        name: tr!("Updates"),
        content,
        show: Box::new(glib::clone!(
            #[weak]
            draft,
            move || {
                automatic.set_active(draft.read(|settings| settings.updates));
                channels.show(draft.read(|settings| settings.channel));
            }
        )),
        reset: Box::new(|settings| {
            let default = Settings::default();
            settings.updates = default.updates;
            settings.channel = default.channel;
        }),
    }
}

/// The list of the channels, with what the chosen one means.
struct Channels {
    content: gtk::Box,
    list: gtk::DropDown,
    about: gtk::Label,
    lock: Rc<Lock>,
    offered: RefCell<Vec<Channel>>,
    /// Whether the list gets its rows, and nobody chooses one.
    filling: Cell<bool>,
}

impl Channels {
    fn new(draft: &Rc<Draft>, lock: &Rc<Lock>) -> Rc<Self> {
        let list = gtk::DropDown::from_strings(&[]);
        let label = gtk::Label::builder()
            .label(tr!("_Versions to offer"))
            .use_underline(true)
            .mnemonic_widget(&list)
            .build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&label);
        row.append(&list);
        let about = note("");
        list.update_relation(&[Relation::DescribedBy(&[about.upcast_ref()])]);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        content.append(&row);
        content.append(&about);
        let channels = Rc::new(Self {
            content,
            list,
            about,
            lock: Rc::clone(lock),
            offered: RefCell::default(),
            filling: Cell::new(false),
        });
        channels.list.connect_selected_notify(glib::clone!(
            #[weak]
            channels,
            #[weak]
            draft,
            move |list| {
                let chosen = channels
                    .offered
                    .borrow()
                    .get(list.selected() as usize)
                    .copied();
                if let Some(channel) = chosen.filter(|_| !channels.filling.get()) {
                    draft.change(|settings| settings.channel = channel);
                    channels.about.set_text(&about_channel(channel, VERSION));
                }
            }
        ));
        lock.connect_unlocked(glib::clone!(
            #[weak]
            channels,
            #[weak]
            draft,
            move || channels.show(draft.read(|settings| settings.channel))
        ));
        channels
    }

    /// Have this channel chosen. Those with unfinished versions are only there for users who have
    /// unlocked the advanced settings, and for whoever has one already.
    fn show(&self, chosen: Channel) {
        let is_offered =
            |channel| channel <= Channel::Candidate || channel == chosen || self.lock.is_unlocked();
        let channels = CHANNELS.iter().map(|(channel, _)| *channel);
        let offered: Vec<_> = channels.filter(|channel| is_offered(*channel)).collect();
        let place = offered.iter().position(|channel| *channel == chosen);
        self.filling.set(true);
        if *self.offered.borrow() != offered {
            let names: Vec<_> = offered.iter().map(|channel| name(*channel)).collect();
            self.list.set_model(Some(&gtk::StringList::new(&names)));
            self.offered.replace(offered);
        }
        let place = place.and_then(|place| u32::try_from(place).ok());
        self.list
            .set_selected(place.expect("the chosen one is there"));
        self.filling.set(false);
        self.about.set_text(&about_channel(chosen, VERSION));
    }
}

fn name(channel: Channel) -> &'static str {
    match channel {
        // Translators: The kinds of versions of the app that it offers as updates.
        Channel::Stable => tr_in!("versions", "Stable"),
        // Translators: A version that becomes the stable one if nobody finds a fault in it.
        Channel::Candidate => tr_in!("versions", "Release candidates"),
        Channel::Beta => tr_in!("versions", "Betas"),
        Channel::Alpha => tr_in!("versions", "Alphas"),
    }
}

/// What the user gets with a channel, having this version.
fn about_channel(channel: Channel, version: &str) -> String {
    let about = match channel {
        Channel::Stable => tr!("Only finished versions."),
        Channel::Candidate => {
            tr!("Also versions that become the next stable one if nobody finds a fault in them.")
        }
        Channel::Beta => {
            tr!("Also versions that have all that is planned, but still need testing.")
        }
        Channel::Alpha => tr!(
            "All versions, as soon as they are there. Alphas still change, and have had the least \
             testing."
        ),
    };
    let version = Version::parse(version).expect("this version has a number");
    if Channel::of(&version) <= channel {
        return about.to_owned();
    }
    let number = format!("{}.{}.{}", version.major, version.minor, version.patch);
    let until = tr!(
        // Translators: {number} is a version such as 1.0.0. The user has a test version of it, such as
        // 1.0.0-beta.2, and wants more finished ones.
        "You have a test version of {number}. The app also offers newer ones of it, until there is a \
         version of the kind that you chose.",
        number
    );
    format!("{about} {until}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_says_when_a_choice_only_counts_later() {
        let later =
            |channel, version| about_channel(channel, version).contains("test version of 0.1.0");
        assert!(later(Channel::Stable, "0.1.0-beta.3"));
        assert!(later(Channel::Candidate, "0.1.0-alpha.3"));
        assert!(!later(Channel::Beta, "0.1.0-beta.3"));
        assert!(!later(Channel::Alpha, "0.1.0-rc.1"));
        assert!(!later(Channel::Stable, "0.1.0"));
    }
}
