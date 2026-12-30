//! What there is to choose from in a video, which are the titles of a disc, chapters, audio tracks and
//! subtitles, and for the visualizer, which are its styles.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gtk::{gio, prelude::*};
use media_organizer::{
    folder::{clock, printable_string},
    languages,
    player::{Chapter, Contents, DiscMenu, DiscTitle, Kind, Track},
    tr, tr_count, tr_in, translation,
    visualizer::Style,
};

use super::{Wish, visualizer::Visualizer};

/// How the commands of each menu begin.
const GROUP: &str = "video";
const STYLES: &str = "visualizer";

/// Each has the number of what is chosen as its state: that of the title or the chapter from 0 on,
/// or that of the track, or this.
const CHOICES: [&str; 4] = ["title", "chapter", "audio", "subtitles"];
const NONE: i64 = 0;
// Title numbers start at zero. In a menu, none of them is playing.
const NO_TITLE: i64 = -1;

/// Commands that go on with another title, part or track.
pub(super) struct Choices {
    pub(super) model: gio::Menu,
    /// The section of the menu with the lists of what this video has.
    lists: gio::Menu,
    actions: gio::SimpleActionGroup,
    contents: RefCell<Contents>,
}

impl Choices {
    /// Have `ask` called with what the user chooses.
    pub(super) fn new(ask: impl Fn(Wish) + 'static) -> Rc<Self> {
        let choices = Rc::new(Self {
            model: gio::Menu::new(),
            lists: gio::Menu::new(),
            actions: gio::SimpleActionGroup::new(),
            contents: RefCell::default(),
        });
        let ask = Rc::new(ask);
        for name in CHOICES {
            let kind = Some(&*i64::static_variant_type());
            let action = gio::SimpleAction::new_stateful(name, kind, &NONE.to_variant());
            let (choices_, ask) = (Rc::downgrade(&choices), Rc::clone(&ask));
            action.connect_activate(move |_, number| {
                let number = number.and_then(i64::from_variant);
                if let Some(choices) = choices_.upgrade()
                    && let Some(wish) = number.and_then(|number| choices.wish(name, number))
                {
                    ask(wish);
                }
            });
            choices.actions.add_action(&action);
        }
        let disc = gio::SimpleAction::new("disc", None);
        disc.connect_activate(move |_, _| ask(Wish::OpenMenu));
        choices.actions.add_action(&disc);
        choices.model.append_section(None, &choices.lists);
        choices.model.append_section(None, &views());
        choices
    }

    /// Have the commands work in `widget` and what it contains.
    pub(super) fn install(&self, widget: &impl IsA<gtk::Widget>) {
        widget.insert_action_group(GROUP, Some(&self.actions));
    }

    fn wish(&self, name: &str, number: i64) -> Option<Wish> {
        let track = Some(number).filter(|number| *number != NONE);
        Some(match name {
            "title" => Wish::Title(number),
            "chapter" => {
                let contents = self.contents.borrow();
                let chapter = contents.chapters.get(usize::try_from(number).ok()?)?;
                Wish::GoTo(chapter.start)
            }
            "audio" => Wish::Choose(Kind::Audio, track),
            _ => Wish::Choose(Kind::Subtitles, track),
        })
    }

    /// Offer what this video has.
    pub(super) fn show(&self, contents: &Contents) {
        let title = contents.titles.iter().find(|title| title.chosen);
        self.set("title", title.map_or(NO_TITLE, |title| title.number));
        self.set("audio", chosen(&contents.audio));
        self.set("subtitles", chosen(&contents.subtitles));
        let before = self.contents.replace(contents.clone());
        // A menu that is open would close with another model.
        let same = |one: &[Track], other: &[Track]| {
            one.len() == other.len() && one.iter().zip(other).all(|(one, other)| one.is(other))
        };
        let titles = |contents: &Contents| -> Vec<_> {
            let titles = contents.titles.iter();
            titles.map(|title| (title.number, title.length)).collect()
        };
        if before.menu == contents.menu
            && titles(&before) == titles(contents)
            && before.chapters == contents.chapters
            && same(&before.audio, &contents.audio)
            && same(&before.subtitles, &contents.subtitles)
        {
            return;
        }
        // GTK would go on to show the lists of the video before if the whole section was replaced.
        self.lists.remove_all();
        if matches!(
            contents.menu,
            DiscMenu::Available | DiscMenu::Playing | DiscMenu::Shown
        ) {
            self.lists
                .append(Some(tr!("Disc Menu")), Some("video.disc"));
        }
        let add = |title: &str, name: &str, items: Vec<(i64, String)>| {
            let menu = gio::Menu::new();
            for (number, label) in items {
                // An underscore would be the mark of a key.
                let item = gio::MenuItem::new(Some(&label.replace('_', "__")), None);
                let action = format!("{GROUP}.{name}");
                item.set_action_and_target_value(Some(&action), Some(&number.to_variant()));
                menu.append_item(&item);
            }
            if menu.n_items() > 0 {
                self.lists.append_submenu(Some(title), &menu);
            }
        };
        // One of a kind leaves nothing to choose.
        let add_several = |title: &str, name: &str, items: Vec<_>| {
            if items.len() > 1 {
                add(title, name, items);
            }
        };
        // Translators: The videos of a DVD or Blu-ray disc, which players number as titles.
        let videos = tr_in!("disc", "Titles");
        let titles = contents.titles.iter();
        let titles = titles.map(|title| (title.number, describe_title(title)));
        if matches!(
            contents.menu,
            DiscMenu::Opening | DiscMenu::Playing | DiscMenu::Shown
        ) {
            // Even a single title is a way out of the disc's menus.
            add(videos, "title", titles.collect());
        } else {
            add_several(videos, "title", titles.collect());
        }
        let chapters = (0..).zip(&contents.chapters);
        let chapters = chapters.map(|(index, chapter)| (index, describe_chapter(index, chapter)));
        add_several(tr!("Chapters"), "chapter", chapters.collect());
        let tracks = |tracks: &[Track]| -> Vec<_> {
            let tracks = tracks.iter();
            tracks
                .map(|track| (track.number, describe(track)))
                .collect()
        };
        // Translators: Opens the list of the audio tracks of a video.
        add_several(tr!("Audio"), "audio", tracks(&contents.audio));
        let mut subtitles = tracks(&contents.subtitles);
        if !subtitles.is_empty() {
            subtitles.insert(0, (NONE, tr_in!("subtitles", "Off").to_owned()));
        }
        add(tr!("Subtitles"), "subtitles", subtitles);
    }

    fn set(&self, name: &str, number: i64) {
        self.actions.change_action_state(name, &number.to_variant());
    }

    /// Follow the position in the video.
    pub(super) fn follow(&self, position: Duration) {
        if let Some(index) = self.chapter(position) {
            self.set("chapter", index.try_into().unwrap_or_default());
        }
    }

    /// The chapter at this position.
    fn chapter(&self, position: Duration) -> Option<usize> {
        let contents = self.contents.borrow();
        let started = |chapter: &Chapter| chapter.start <= position;
        contents.chapters.iter().rposition(started)
    }

    /// Where the next chapter starts, or the one before. A chapter that has played for a while comes
    /// before itself.
    pub(super) fn beside(&self, position: Duration, forward: bool) -> Option<Duration> {
        const WHILE: Duration = Duration::from_secs(3);
        let index = if forward {
            self.chapter(position).map_or(0, |index| index + 1)
        } else {
            self.chapter(position.saturating_sub(WHILE))?
        };
        let contents = self.contents.borrow();
        contents.chapters.get(index).map(|chapter| chapter.start)
    }
}

/// The commands for larger places.
fn views() -> gio::Menu {
    let views = gio::Menu::new();
    views.append(Some(tr!("Theater Mode")), Some("win.theater"));
    views.append(Some(tr!("Fullscreen")), Some("win.fullscreen"));
    views
}

/// Commands that show the sound in another style.
pub(super) struct Styles {
    pub(super) model: gio::Menu,
    /// It has the key of the current style as its state.
    pub(super) action: gio::SimpleAction,
}

impl Styles {
    pub(super) fn new(visualizer: &Visualizer) -> Self {
        let kind = Some(&*String::static_variant_type());
        let first = visualizer.style().key().to_variant();
        let action = gio::SimpleAction::new_stateful("style", kind, &first);
        let visualizer = visualizer.downgrade();
        action.connect_change_state(move |action, key| {
            if let Some(key) = key
                && let Some(style) = key.str().and_then(Style::of)
                && let Some(visualizer) = visualizer.upgrade()
            {
                visualizer.set_style(style);
                action.set_state(key);
            }
        });
        let styles = gio::Menu::new();
        for style in Style::ALL {
            let action = format!("{STYLES}.style");
            let name = translation::find_in("visualizer", style.name());
            let item = gio::MenuItem::new(Some(name), None);
            item.set_action_and_target_value(Some(&action), Some(&style.key().to_variant()));
            styles.append_item(&item);
        }
        let model = gio::Menu::new();
        model.append_section(None, &styles);
        model.append_section(None, &views());
        Self { model, action }
    }

    /// Have the commands work in `widget` and what it contains.
    pub(super) fn install(&self, widget: &impl IsA<gtk::Widget>) {
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&self.action);
        widget.insert_action_group(STYLES, Some(&actions));
    }

    pub(super) fn choose(&self, style: Style) {
        self.action.change_state(&style.key().to_variant());
    }
}

fn chosen(tracks: &[Track]) -> i64 {
    let mut tracks = tracks.iter();
    let chosen = tracks.find(|track| track.chosen);
    chosen.map_or(NONE, |track| track.number)
}

/// Its number, counted as players do, and how long it is, such as `Title 2 · 62:03`.
fn describe_title(title: &DiscTitle) -> String {
    tr!(
        // Translators: A video of a DVD or Blu-ray disc, as in “Title 2 · 62:03”.
        "Title {number} · {length}",
        number = title.number + 1,
        length = clock(title.length.as_secs())
    )
}

/// Its name and where it starts, such as `Second song · 4:05`.
fn describe_chapter(index: i64, chapter: &Chapter) -> String {
    let title = printable_string(chapter.title.trim());
    let start = clock(chapter.start.as_secs());
    if title.is_empty() {
        // Translators: {start} is where the chapter starts in the video, as in “4:05”.
        tr!("Chapter {number} · {start}", number = index + 1, start)
    } else {
        format!("{title} · {start}")
    }
}

/// What tells a track from the others, such as `Commentary · English · AC3 5.1`.
fn describe(track: &Track) -> String {
    let format = track.channels.map(|channels| {
        // `pcm_bluray` is PCM for whoever chooses.
        let codec = track.codec.split('_').next().unwrap_or_default();
        let channels = match channels {
            1 => tr!("mono").to_owned(),
            2 => tr!("stereo").to_owned(),
            6 => "5.1".to_owned(),
            7 => "6.1".to_owned(),
            8 => "7.1".to_owned(),
            channels => tr_count!("{channels} channel", "{channels} channels", channels),
        };
        format!("{} {channels}", codec.to_uppercase())
    });
    let title = printable_string(track.title.trim());
    let language = printable_string(&languages::display_name(track.language.trim()));
    let parts = [title, language, format.unwrap_or_default()];
    let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    if parts.is_empty() {
        tr!("Track {number}", number = track.number)
    } else {
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, language: &str, codec: &str, channels: Option<u32>) -> Track {
        Track {
            number: 3,
            title: title.to_owned(),
            language: language.to_owned(),
            codec: codec.to_owned(),
            channels,
            chosen: false,
        }
    }

    #[test]
    fn tracks_are_told_apart_by_what_is_known() {
        for (track, expected) in [
            (track("", "ger", "ac3", Some(6)), "German · AC3 5.1"),
            (
                track("Commentary", "en-US", "pcm_bluray", Some(2)),
                "Commentary · English (en-US) · PCM stereo",
            ),
            (track("", "tlh", "subrip", None), "tlh"),
            (track(" ", "und", "subrip", None), "Track 3"),
        ] {
            assert_eq!(describe(&track), expected);
        }
    }

    #[test]
    fn titles_are_offered_if_there_are_several() {
        let choices = Choices::new(|_| {});
        let title = |number, seconds, chosen| DiscTitle {
            number,
            length: Duration::from_secs(seconds),
            chosen,
        };
        let submenus = |titles: Vec<DiscTitle>| -> Vec<(String, i32)> {
            choices.show(&Contents {
                titles,
                ..Contents::default()
            });
            let lists = &choices.lists;
            let submenu = |index| {
                let menu = lists.item_link(index, gio::MENU_LINK_SUBMENU)?;
                let label = lists.item_attribute_value(index, gio::MENU_ATTRIBUTE_LABEL, None)?;
                Some((label.get()?, menu.n_items()))
            };
            (0..lists.n_items()).filter_map(submenu).collect()
        };
        assert_eq!(submenus(vec![title(0, 60, true)]), []);
        let titles = vec![title(0, 60, false), title(2, 3725, true)];
        assert_eq!(describe_title(&titles[1]), "Title 3 · 62:05");
        assert_eq!(submenus(titles), [("Titles".to_owned(), 2)]);
        let chosen = choices.actions.action_state("title");
        assert_eq!(chosen.and_then(|chosen| chosen.get()), Some(2_i64));
        assert_eq!(choices.wish("title", 0), Some(Wish::Title(0)));
        assert_eq!(submenus(Vec::new()), []);
        assert_eq!(choices.lists.n_items(), 0);

        // A disc menu always has a way back to playing a title directly.
        let mut contents = Contents {
            menu: DiscMenu::Available,
            titles: vec![title(0, 60, true)],
            ..Contents::default()
        };
        choices.show(&contents);
        assert_eq!(choices.lists.n_items(), 1);
        let action = choices
            .lists
            .item_attribute_value(0, gio::MENU_ATTRIBUTE_ACTION, None);
        assert_eq!(
            action.as_ref().and_then(gtk::glib::Variant::str),
            Some("video.disc")
        );
        contents.menu = DiscMenu::Opening;
        contents.titles[0].chosen = false;
        choices.show(&contents);
        assert_eq!(choices.lists.n_items(), 1);
        assert!(choices.lists.item_link(0, gio::MENU_LINK_SUBMENU).is_some());
        contents.menu = DiscMenu::Shown;
        choices.show(&contents);
        assert_eq!(choices.lists.n_items(), 2);
        let chosen = choices.actions.action_state("title");
        assert_eq!(chosen.and_then(|chosen| chosen.get()), Some(NO_TITLE));
    }

    #[test]
    fn chapters_can_be_gone_through() {
        let choices = Choices::new(|_| {});
        let seconds = Duration::from_secs;
        assert_eq!(choices.beside(seconds(10), true), None);
        let chapter = |start| Chapter {
            title: String::new(),
            start: seconds(start),
        };
        choices.show(&Contents {
            chapters: vec![chapter(5), chapter(60), chapter(125)],
            ..Contents::default()
        });
        for (position, before, after) in [
            (0, None, Some(5)),
            (6, None, Some(60)),
            (8, Some(5), Some(60)),
            (61, Some(5), Some(125)),
            (63, Some(60), Some(125)),
            (300, Some(125), None),
        ] {
            let beside = |forward| choices.beside(seconds(position), forward);
            assert_eq!(beside(false), before.map(seconds), "before {position}");
            assert_eq!(beside(true), after.map(seconds), "after {position}");
        }
        assert_eq!(
            describe_chapter(1, &chapter(125)),
            "Chapter 2 · 2:05".to_owned()
        );
    }
}
