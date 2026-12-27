//! What there is to choose from in a video: its chapters, sound tracks and subtitles.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gtk::{gio, prelude::*};
use slop_media_organizer::{
    folder::{clock, printable_string},
    player::{Chapter, Contents, Kind, Track},
};

use super::{Wish, languages};

/// How the commands of the menu begin.
const GROUP: &str = "video";

/// Each has the number of what is chosen as its state: that of the chapter from 0 on, or that of
/// the track, or this.
const CHOICES: [&str; 3] = ["chapter", "audio", "subtitles"];
const NONE: i64 = 0;

/// Commands that go on with another part or track.
pub(super) struct Choices {
    pub(super) model: gio::Menu,
    actions: gio::SimpleActionGroup,
    contents: RefCell<Contents>,
}

impl Choices {
    /// Have `ask` called with what the user chooses.
    pub(super) fn new(ask: impl Fn(Wish) + 'static) -> Rc<Self> {
        let choices = Rc::new(Self {
            model: gio::Menu::new(),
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
        choices.show(&Contents::default());
        choices
    }

    /// Have the commands work in `widget` and what it contains.
    pub(super) fn install(&self, widget: &impl IsA<gtk::Widget>) {
        widget.insert_action_group(GROUP, Some(&self.actions));
    }

    fn wish(&self, name: &str, number: i64) -> Option<Wish> {
        let track = Some(number).filter(|number| *number != NONE);
        Some(match name {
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
        self.set("audio", chosen(&contents.audio));
        self.set("subtitles", chosen(&contents.subtitles));
        let before = self.contents.replace(contents.clone());
        // A menu that is open would close with another model.
        let same = |one: &[Track], other: &[Track]| {
            one.len() == other.len() && one.iter().zip(other).all(|(one, other)| one.is(other))
        };
        if self.model.n_items() > 0
            && before.chapters == contents.chapters
            && same(&before.audio, &contents.audio)
            && same(&before.subtitles, &contents.subtitles)
        {
            return;
        }
        self.model.remove_all();
        let choices = gio::Menu::new();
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
                choices.append_submenu(Some(title), &menu);
            }
        };
        let chapters = (0..).zip(&contents.chapters);
        let chapters = chapters.map(|(index, chapter)| (index, describe_chapter(index, chapter)));
        let chapters = Some(chapters.collect::<Vec<_>>());
        let chapters = chapters.filter(|chapters| chapters.len() > 1);
        add("Chapters", "chapter", chapters.unwrap_or_default());
        let tracks = |tracks: &[Track]| -> Vec<_> {
            let tracks = tracks.iter();
            tracks
                .map(|track| (track.number, describe(track)))
                .collect()
        };
        let audio = Some(tracks(&contents.audio)).filter(|tracks| tracks.len() > 1);
        add("Audio", "audio", audio.unwrap_or_default());
        let mut subtitles = tracks(&contents.subtitles);
        if !subtitles.is_empty() {
            subtitles.insert(0, (NONE, "Off".to_owned()));
        }
        add("Subtitles", "subtitles", subtitles);
        if choices.n_items() > 0 {
            self.model.append_section(None, &choices);
        }
        let views = gio::Menu::new();
        views.append(Some("Theater mode"), Some("win.theater"));
        views.append(Some("Fullscreen"), Some("win.fullscreen"));
        self.model.append_section(None, &views);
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

fn chosen(tracks: &[Track]) -> i64 {
    let mut tracks = tracks.iter();
    let chosen = tracks.find(|track| track.chosen);
    chosen.map_or(NONE, |track| track.number)
}

/// Its name and where it starts, such as `Second song · 4:05`.
fn describe_chapter(index: i64, chapter: &Chapter) -> String {
    let title = printable_string(chapter.title.trim());
    let start = clock(chapter.start.as_secs());
    if title.is_empty() {
        format!("Chapter {} · {start}", index + 1)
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
            1 => "mono".to_owned(),
            2 => "stereo".to_owned(),
            6 => "5.1".to_owned(),
            7 => "6.1".to_owned(),
            8 => "7.1".to_owned(),
            channels => format!("{channels} channels"),
        };
        format!("{} {channels}", codec.to_uppercase())
    });
    let title = printable_string(track.title.trim());
    let language = printable_string(&languages::name(track.language.trim()));
    let parts = [title, language, format.unwrap_or_default()];
    let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    if parts.is_empty() {
        format!("Track {}", track.number)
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
