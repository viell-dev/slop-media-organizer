//! Tags in files that are put together here, as real programs make them in many ways.

use std::fs;

use super::{
    super::{
        Container, Custom, Field, Format, Kept, Location, Rules, Use, plan, read, save::Change,
    },
    ebml::{build, checksum, number_bytes, stretched},
    *,
};

const AUDIO: TagKind = TagKind::MatroskaAudio;
const VIDEO: TagKind = TagKind::MatroskaVideo;

/// The header, and a segment with these elements, whose size takes eight bytes.
fn file(elements: &[Vec<u8>]) -> Vec<u8> {
    let header = build(id::HEADER, &build(id::NAME, b"matroska"));
    let content = elements.concat();
    let size = ebml::size(content.len() as u64, 8).unwrap();
    [header, id::SEGMENT.to_be_bytes().into(), size, content].concat()
}

/// Where the content of the segment starts in such a file.
const SEGMENT: usize = 16 + 12;

fn info(title: &str) -> Vec<u8> {
    let title = match title {
        "" => Vec::new(),
        title => build(id::TITLE, title.as_bytes()),
    };
    let others = [
        build(0x2a_d7b1, &number_bytes(1_000_000, 0)),
        build(0x4489, &2000_f32.to_be_bytes()),
        // The library and the program that made it.
        build(0x4d80, b"google/video-file"),
        build(0x5741, b"google/video-file"),
    ];
    build(id::INFO, &[others.concat(), title].concat())
}

fn tracks() -> Vec<u8> {
    let track = [
        build(id::TRACK_TYPE, &[2]),
        build(id::CODEC, b"A_FLAC"),
        build(id::AUDIO, &build(id::BIT_DEPTH, &[24])),
        // Players need what is here.
        build(0xd7, &[1]),
    ];
    build(id::TRACKS, &build(id::TRACK, &track.concat()))
}

fn cluster(byte: u8) -> Vec<u8> {
    let block = build(0xa3, &[byte; 40]);
    build(id::CLUSTER, &[build(0xe7, &[byte]), block].concat())
}

fn simple(name: &str, text: &str, more: &[Vec<u8>]) -> Vec<u8> {
    let name = build(id::TAG_NAME, name.as_bytes());
    let text = build(id::TAG_STRING, text.as_bytes());
    build(id::SIMPLE_TAG, &[name, text, more.concat()].concat())
}

fn tag(targets: &[Vec<u8>], simple: &[Vec<u8>]) -> Vec<u8> {
    let targets = build(id::TARGETS, &targets.concat());
    build(id::TAG, &[targets, simple.concat()].concat())
}

fn level(level: u8) -> Vec<u8> {
    build(id::TARGET_LEVEL, &[level])
}

fn void(length: usize) -> Vec<u8> {
    let mut bytes = ebml::void(length as u64).unwrap();
    bytes.resize(length, 0);
    bytes
}

/// A list of contents that leads to the elements at these places.
fn seek_head(places: &[(u32, usize)]) -> Vec<u8> {
    let entries = places.iter().map(|&(id, place)| {
        let id = build(id::SEEK_ID, &id.to_be_bytes());
        let place = build(id::SEEK_POSITION, &number_bytes(place as u64, 3));
        build(id::SEEK, &[id, place].concat())
    });
    build(id::SEEK_HEAD, &entries.collect::<Vec<_>>().concat())
}

/// The elements with a list of contents before them, which leads to all but the clusters.
fn with_list(elements: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let list = |start: usize| {
        let mut next = start;
        let mut places = Vec::new();
        for element in elements {
            let id = parts(element).unwrap()[0].id;
            if !matches!(id, id::CLUSTER | id::VOID) {
                places.push((id, next));
            }
            next += element.len();
        }
        seek_head(&places)
    };
    let length = list(0).len();
    [vec![list(length)], elements.to_vec()].concat()
}

fn attachment(name: &str, mime: &str, description: &str, data: &[u8], uid: u8) -> Vec<u8> {
    let fields = [
        build(id::FILE_UID, &[uid]),
        build(id::FILE_DATA, data),
        build(id::FILE_NAME, name.as_bytes()),
        build(id::FILE_TYPE, mime.as_bytes()),
        build(id::FILE_DESCRIPTION, description.as_bytes()),
    ];
    build(id::ATTACHED_FILE, &fields.concat())
}

#[test]
fn a_scan_and_a_full_read_agree_on_the_pictures_after_the_sound() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Pictures.mka");
    let files = [
        attachment("cover.jpg", "font/ttf", "", b"font", 1),
        attachment("small_cover.png", "image/png", "Small", b"first", 2),
        attachment("COVER.JPEG", "IMAGE/JPEG", "", b"front", 3),
        attachment("cover_land.jpg", "image/jpeg", "", b"wide", 4),
        attachment("back-2.png", "image/png", "", b"back", 5),
        attachment("untitled", "image/svg+xml", "", b"<svg/>", 6),
    ];
    let list = build(id::ATTACHMENTS, &files.concat());
    fs::write(&path, file(&with_list(&[tracks(), cluster(1), list]))).unwrap();
    let read = |art| Matroska::read(&path, AUDIO, art).unwrap().unwrap();
    let scan = read(false);
    assert_eq!(scan.pictures(), []);
    let opened = read(true);
    let items = scan.items(binary::name);
    assert_eq!(items, opened.items(binary::name));
    assert_eq!(
        items.get(PICTURE),
        ["Small", "Cover (front)", "Image", "Cover (back)", "Image"]
    );
    assert_eq!(opened.pictures()[0].data(), b"first");
    assert_eq!(opened.pictures()[1].data(), b"front");
}

#[test]
fn a_scan_skips_even_a_picture_larger_than_the_full_read_limit() {
    // A sparse file with the description beyond a 5 GiB gap, on any filesystem.
    const GAP: u64 = 5 << 30;
    struct Sparse {
        head: io::Cursor<Vec<u8>>,
        tail: Vec<u8>,
        read: usize,
    }

    impl Seek for Sparse {
        fn seek(&mut self, to: io::SeekFrom) -> io::Result<u64> {
            self.head.seek(to)
        }
    }

    impl Read for Sparse {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let position = self.head.position();
            let tail = self.head.get_ref().len() as u64 + GAP;
            let count = if position >= tail {
                let at = usize::try_from(position - tail).unwrap();
                let count = (&self.tail[at..]).read(buffer)?;
                self.head.set_position(position + count as u64);
                count
            } else {
                self.head.read(buffer)?
            };
            self.read += count;
            Ok(count)
        }
    }

    let header = |id: u32, length: u64| {
        let mut bytes = build(id, &[]);
        bytes.pop();
        bytes.extend(ebml::size(length, 8).unwrap());
        bytes
    };
    let fields = [
        build(id::FILE_NAME, b"cover.jpg"),
        build(id::FILE_TYPE, b"image/jpeg"),
        header(id::FILE_DATA, GAP),
    ]
    .concat();
    let tail = build(id::FILE_DESCRIPTION, b"Across the gap");
    let size = GAP + (fields.len() + tail.len()) as u64;
    let file = header(id::ATTACHED_FILE, size);
    let list = Element {
        id: id::ATTACHMENTS,
        start: 0,
        content: 0,
        end: Some(file.len() as u64 + size),
    };
    let mut reader = Sparse {
        head: io::Cursor::new([file, fields].concat()),
        tail,
        read: 0,
    };
    let mut tags = Matroska::new(AUDIO);
    tags.attachments(&mut reader, &list, false).unwrap();
    assert_eq!(tags.items(binary::name).get(PICTURE), ["Across the gap"]);
    assert!(reader.read < 128, "read {} bytes", reader.read);
    assert!(tags.attachments(&mut reader, &list, true).is_err());
}

#[test]
fn a_picture_in_the_column_opens_and_stays_on_a_save() {
    use crate::tags;
    let dir = tempfile::tempdir().unwrap();
    for extension in ["mkv", "webm"] {
        let name = format!("video.{extension}");
        let path = dir.path().join(&name);
        let mut bytes = fs::read(Path::new("tests/videos").join(name)).unwrap();
        let list = index(&mut io::Cursor::new(&bytes)).unwrap();
        let space = list.elements.iter().find(|e| e.id == id::VOID).unwrap();
        let start = usize::try_from(space.start).unwrap();
        let end = usize::try_from(space.end.unwrap()).unwrap();
        let art = attachment("art", "image/webp", "Sleeve", b"artwork", 1);
        let files = build(id::ATTACHMENTS, &art);
        let rest = void(end - start - files.len());
        bytes[start..end].copy_from_slice(&[rest, files].concat());
        fs::write(&path, bytes).unwrap();
        assert_eq!(tags::summary(&path).unwrap().tags.picture_text(), "Sleeve");
        let (_, first) = tags::first_picture(&path).unwrap().unwrap();
        assert_eq!(first, b"artwork");

        let mut custom = Custom::default();
        let mut rules = Rules::default();
        rules.remove_unmapped = true;
        custom.set_rules(rules.clone());
        let data = read(&path, &custom).unwrap();
        let edits = [(Field::Title, vec!["Film".to_owned()])]
            .into_iter()
            .collect();
        let change = plan(&data, &edits, Some(&Kept::default())).unwrap();
        let after = Change::new(&data, change).save(&path).unwrap();
        assert_eq!(after.tags.picture_text(), "Sleeve");
        let tagged = fs::read(&path).unwrap();
        for usage in [Use::Remove, Use::Take] {
            fs::write(&path, &tagged).unwrap();
            rules.choose(after.format, Location::MatroskaVideo, usage);
            custom.set_rules(rules.clone());
            let data = read(&path, &custom).unwrap();
            let change = plan(&data, &tags::Fields::new(), Some(&Kept::default())).unwrap();
            assert!(change.writes());
            assert!(
                !change.lost.iter().any(|lost| lost.name == PICTURE
                    || lost.values.iter().any(|value| value == "Sleeve"))
            );
            assert_eq!(change.stuck, [], "it does not have to move out of the tags");
            let after = Change::new(&data, change).save(&path).unwrap();
            assert_eq!(after.tags.picture_text(), "Sleeve");
            assert_eq!(after.fields.get(&Field::Title), None);
            assert!(
                fs::read(&path)
                    .unwrap()
                    .windows(art.len())
                    .any(|p| p == art)
            );
        }

        // The Pictures choice is independent of the one above, also for WebM and unknown images.
        let mut keys: Vec<_> = custom.keys(Field::Pictures).cloned().collect();
        for key in &mut keys {
            if key.location == Location::MatroskaVideo {
                key.usage = Use::Remove;
            }
        }
        custom.choose(Field::Pictures, Some(keys));
        let data = read(&path, &custom).unwrap();
        let change = plan(&data, &tags::Fields::new(), Some(&Kept::default())).unwrap();
        assert_eq!(change.lost.len(), 1);
        assert_eq!(change.lost[0].name, "Pictures");
        assert_eq!(change.lost[0].values, ["Sleeve"]);
        let preview = tags::Preview::new(&data, &tags::Fields::new(), None, Some(&change));
        assert!(!format!("{preview:?}").contains(PICTURE));
        let after = Change::new(&data, change).save(&path).unwrap();
        assert_eq!(after.tags.picture_text(), "");
        let list = index(&mut File::open(&path).unwrap()).unwrap();
        assert!(!list.elements.iter().any(|e| e.id == id::ATTACHMENTS));
    }
}

/// What the app shows of a file, in the order of the keys.
fn shown(path: &Path, kind: TagKind) -> Vec<(String, String)> {
    let tags = Matroska::read(path, kind, false).unwrap();
    let items = tags.map(|tags| tags.items(binary::name));
    let entries = items.iter().flat_map(Items::entries);
    entries
        .map(|(key, text, _)| (key.to_owned(), text.to_owned()))
        .collect()
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let pairs = pairs.iter();
    pairs
        .map(|(key, text)| ((*key).to_owned(), (*text).to_owned()))
        .collect()
}

/// Check what players rely on: every entry of a list of contents leads to what it says, and one
/// leads to the tags. The sound is where it was.
fn check(path: &Path, before: &[u8]) {
    let bytes = fs::read(path).unwrap();
    let mut reader = io::Cursor::new(&bytes);
    let index = index(&mut reader).unwrap();
    let start = index.segment.content;
    let mut listed = Vec::new();
    for list in index
        .elements
        .iter()
        .filter(|part| part.id == id::SEEK_HEAD)
    {
        for (id, position) in entries(&content(&mut reader, list, MOST).unwrap()).unwrap() {
            let element = element(&mut reader, start + position).unwrap();
            assert_eq!(element.id, id);
            listed.push(element.start);
        }
    }
    let find = |bytes: &[u8]| {
        let sound = |part: &[u8]| part == id::CLUSTER.to_be_bytes();
        let places = bytes.windows(4).enumerate();
        let places = places
            .filter(|(_, part)| sound(part))
            .map(|(place, _)| place);
        places.collect::<Vec<_>>()
    };
    assert_eq!(find(&bytes), find(before));
    for place in find(before) {
        assert_eq!(bytes[place..place + 50], before[place..place + 50]);
    }
    let sound = find(&bytes).first().map_or(u64::MAX, |place| *place as u64);
    let tags = index.elements.iter().find(|part| part.id == id::TAGS);
    if let Some(tags) = tags {
        assert!(tags.start < sound || listed.contains(&tags.start));
    }
}

/// Every place that a program can leave for tags, or none.
#[test]
fn tags_go_into_files_of_every_layout() {
    let dir = tempfile::tempdir().unwrap();
    let old = tag(&[], &[simple("ENCODER", "x", &[])]);
    let tags = build(id::TAGS, &old);
    let checked = |id, content: &[u8]| build(id, &[&checksum(content), content].concat());
    let last = [info(""), tracks(), cluster(1), cluster(2), tags.clone()];
    let first = [info("A"), tracks(), tags.clone(), cluster(1), cluster(2)];
    // Everything in it leads to something else than the tags, which are in the second list.
    let second = {
        let front = [info(""), tracks(), cluster(1), tags.clone()];
        let place = |list: usize, end: usize| list + front[..end].concat().len();
        let lead = |own: usize, size: usize| {
            [
                seek_head(&[(id::SEEK_HEAD, place(own, 4))]),
                seek_head(&[(id::TAGS, place(own, 3)), (id::INFO, place(own, 0))]),
            ][size]
                .clone()
        };
        let own = lead(0, 0).len();
        [vec![lead(own, 0)], front.to_vec(), vec![lead(own, 1)]].concat()
    };
    let mut unknown = file(&with_list(&last));
    unknown[SEGMENT - 8..SEGMENT].copy_from_slice(b"\x01\xff\xff\xff\xff\xff\xff\xff");
    let summed = [
        checked(id::INFO, parts(&info("A")).unwrap()[0].content),
        tracks(),
        cluster(1),
        checked(id::TAGS, &old),
    ];
    let layouts = [
        ("a list and tags at the end", file(&with_list(&last))),
        ("a list and tags in front", file(&with_list(&first))),
        ("tags in front without a list", file(&first)),
        ("a filler without a list", {
            let room = void(400);
            file(&[room, info(""), tracks(), cluster(1), cluster(2)])
        }),
        ("a filler behind the list", {
            let front = [void(90), info(""), tracks()];
            file(&with_list(
                &[&front[..], &[cluster(1), tags.clone()]].concat(),
            ))
        }),
        ("no room anywhere", {
            file(&with_list(&[info(""), tracks(), cluster(1), cluster(2)]))
        }),
        (
            "no room and no list",
            file(&[info(""), tracks(), cluster(1)]),
        ),
        ("two lists", file(&second)),
        ("a recording that was sent", unknown),
        ("checksums", file(&with_list(&summed))),
        ("something unknown", {
            let other = build(0x1a2b_3c4d, b"from a later version");
            file(&with_list(&[
                info(""),
                tracks(),
                other,
                cluster(1),
                tags.clone(),
            ]))
        }),
        ("no tags and nothing behind the sound", {
            file(&with_list(&[info(""), tracks(), void(40), cluster(1)]))
        }),
    ];
    let long = "A long title. ".repeat(40);
    for (name, before) in &layouts {
        let path = dir.path().join("Film.mkv");
        fs::write(&path, before).unwrap();
        let mut sizes = Vec::new();
        for title in ["Short", "Other", &long, "Short", "Other", ""] {
            let tags = Matroska::read(&path, VIDEO, false).unwrap();
            let mut tags = tags.unwrap_or_else(|| Matroska::new(VIDEO));
            let texts = Some(title.to_owned()).filter(|title| !title.is_empty());
            let texts: Vec<_> = texts.into_iter().collect();
            tags.replace("50:TITLE", &texts).unwrap();
            tags.replace(TITLE, &texts).unwrap();
            tags.save(&path)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            let mut now = shown(&path, VIDEO);
            now.retain(|(key, _)| key != "ENCODER");
            let expected = [("50:TITLE", title), (TITLE, title)];
            let expected = pairs(&expected[..texts.len() * 2]);
            assert_eq!(now, expected, "{name}: {title:.10}");
            check(&path, before);
            sizes.push(fs::metadata(&path).unwrap().len());
        }
        // It does not grow with each save.
        assert!(sizes[0] >= sizes[1], "{name}: {sizes:?}");
        assert_eq!(sizes[3], sizes[4], "{name}");
        assert!(sizes[2] + 100 >= sizes[3], "{name}: {sizes:?}");
    }
}

/// A file that has no place for the tags stays as it is, and so does one that is damaged.
#[test]
fn nothing_is_written_to_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let usual = file(&with_list(&[info(""), tracks(), cluster(1)]));
    // A size of two bytes is at most 16,382.
    let large = build(id::CLUSTER, &build(0xa3, &[1; 16_000]));
    let content = with_list(&[void(200), info(""), tracks(), large]).concat();
    let mut short = file(&[]);
    let size = ebml::size(content.len() as u64, 2).unwrap();
    short.splice(SEGMENT - 8.., [size, content].concat());
    let mut wrong = usual.clone();
    let place = |id: u32| {
        // The list of contents names it as well.
        let place = usual.windows(4).rposition(|part| part == id.to_be_bytes());
        place.unwrap()
    };
    wrong[place(id::INFO) + 4] += 1;
    for (name, bytes, expected) in [
        ("cut off", usual[..usual.len() - 5].to_vec(), "damaged"),
        (
            "more behind it",
            [&usual[..], b"ID3"].concat(),
            "something else",
        ),
        ("a wrong size", wrong, "damaged"),
        (
            "no list and no room",
            file(&[build(id::INFO, b""), tracks(), cluster(1)]),
            "no room",
        ),
        ("a small size", short, "size cannot be changed"),
    ] {
        let path = dir.path().join("Film.mkv");
        fs::write(&path, &bytes).unwrap();
        let mut tags = Matroska::new(VIDEO);
        let long = "A long title. ".repeat(40);
        tags.replace("50:TITLE", &[long]).unwrap();
        let error = tags.save(&path).unwrap_err().to_string();
        assert!(error.contains(expected), "{name}: {error}");
        assert!(fs::read(&path).unwrap() == bytes, "{name}");
    }
}

/// An edit changes the values with its key, and leaves everything else as it is.
#[test]
fn other_values_stay() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.mkv");
    let german = [
        build(id::TAG_LANGUAGE, b"ger"),
        build(id::TAG_DEFAULT, &[0]),
    ];
    let inside = simple("SORT_WITH", "Film, The", &[]);
    let data = build(id::TAG_BINARY, &[7; 9]);
    let data = [build(id::TAG_NAME, b"BLOB"), data].concat();
    let of_track = tag(
        &[build(id::TARGET_PARTS[0], &[1])],
        &[simple("BPS", "9", &[])],
    );
    // Zero stands for all of a kind, so this is about the whole file.
    let all = id::TARGET_PARTS.map(|part| build(part, &[0])).concat();
    let tags = [
        tag(
            &[level(50), all],
            &[
                simple("title", "Der Film", &german),
                simple("Title", "The Film", std::slice::from_ref(&inside)),
                simple("ARTIST", "One", &[]),
                simple("ARTIST", "Two", &[]),
                build(id::SIMPLE_TAG, &data),
            ],
        ),
        of_track.clone(),
        tag(
            &[],
            &[simple("DATE", "1999", &[]), simple("30:ODD", "x", &[])],
        ),
    ];
    let film = with_list(&[
        info(""),
        tracks(),
        cluster(1),
        build(id::TAGS, &tags.concat()),
    ]);
    fs::write(&path, file(&film)).unwrap();
    let expected = [
        ("50:ARTIST", "One"),
        ("50:ARTIST", "Two"),
        ("50:BLOB", "Binary data, 9 bytes"),
        ("50:TITLE", "The Film"),
        ("50:TITLE@GER", "Der Film"),
        ("DATE", "1999"),
    ];
    assert_eq!(shown(&path, VIDEO), pairs(&expected));

    let change = |changes: &[(&str, &[&str])]| {
        let mut tags = Matroska::read(&path, VIDEO, false).unwrap().unwrap();
        for (key, texts) in changes {
            let texts: Vec<_> = texts.iter().map(|text| (*text).to_owned()).collect();
            tags.replace(key, &texts).unwrap();
        }
        tags.save(&path).unwrap();
        let bytes = fs::read(&path).unwrap();
        let has = |part: &[u8]| bytes.windows(part.len()).any(|other| other == part);
        assert!(has(&of_track), "the tag of a track stays");
        assert!(has(&simple("30:ODD", "x", &[])));
        [has(&simple("title", "Der Film", &german)), has(&inside)]
    };
    let kept = change(&[
        ("50:TITLE", &["Another Film"]),
        ("50:ARTIST", &["One", "Three", "Four"]),
        ("60:TITLE", &["A Series"]),
        ("DATE", &[]),
    ]);
    assert_eq!(kept, [true, true]);
    let now = shown(&path, VIDEO);
    let texts = |key: &str| {
        let own = now.iter().filter(|(own, _)| own == key);
        own.map(|(_, text)| text.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(texts("50:TITLE"), ["Another Film"]);
    assert_eq!(texts("50:ARTIST"), ["One", "Three", "Four"]);
    assert_eq!(texts("60:TITLE"), ["A Series"]);
    assert_eq!(texts("50:BLOB").len(), 1);
    assert_eq!(texts("DATE"), [""; 0]);

    // The value in another language does not take the place of one that is gone.
    assert_eq!(change(&[("50:TITLE", &[])]), [true, false]);
    let now = shown(&path, VIDEO);
    let titles = now.iter().filter(|(key, _)| key.starts_with("50:TITLE"));
    assert_eq!(
        titles.collect::<Vec<_>>(),
        [&pairs(&[("50:TITLE@GER", "Der Film")])[0]]
    );

    let mut tags = Matroska::read(&path, VIDEO, false).unwrap().unwrap();
    tags.clear();
    tags.save(&path).unwrap();
    assert_eq!(shown(&path, VIDEO), []);
    // A save keeps what is left, although the app shows nothing of it.
    let mut tags = Matroska::read(&path, VIDEO, false).unwrap().unwrap();
    tags.replace("ARTIST", &["Three".to_owned()]).unwrap();
    tags.save(&path).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.windows(of_track.len()).any(|part| part == of_track));
}

/// The app does not show the tags of single tracks. They stay after an edit, and also if the
/// settings say to remove all metadata.
#[test]
fn a_save_keeps_tags_that_do_not_show() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.mkv");
    let videos = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos");
    fs::copy(videos.join("video.mkv"), &path).unwrap();
    let language = simple("LANGUAGE", "Swedish", &[]);
    let of_track = tag(&[build(id::TARGET_PARTS[0], &[7])], &[language]);
    let mut tags = Matroska::new(VIDEO);
    tags.tags
        .push(Tag::read(&parts(&of_track).unwrap()[0]).unwrap());
    tags.save(&path).unwrap();
    let is_there = || {
        let bytes = fs::read(&path).unwrap();
        bytes.windows(of_track.len()).any(|part| part == of_track)
    };

    let mut custom = Custom::default();
    let mut save = |edits: &[(Field, &str)], usage| {
        let mut rules = Rules::default();
        let video = Format::Video(Container::Matroska);
        rules.choose(video, Location::MatroskaVideo, usage);
        custom.set_rules(rules);
        let edits = edits
            .iter()
            .map(|(field, text)| (*field, vec![(*text).to_owned()]));
        let data = read(&path, &custom).unwrap();
        let plan = plan(&data, &edits.collect(), Some(&Kept::default())).unwrap();
        let steps = plan.steps.len();
        let saved = Change::new(&data, plan).save(&path).unwrap();
        (steps, saved.fields.get(&Field::Title).cloned())
    };
    let title = Some(vec!["A title".to_owned()]);
    assert_eq!(save(&[(Field::Title, "A title")], Use::Write), (1, title));
    assert!(is_there());
    assert_eq!(save(&[], Use::Remove), (1, None));
    assert!(is_there());
    // There is nothing left to remove.
    assert_eq!(save(&[], Use::Remove), (0, None));
}

/// Tags that are only about the whole file, with these values.
fn tags(simple: &[Vec<u8>]) -> Matroska {
    let mut tags = Matroska::new(VIDEO);
    let tag = tag(&[], simple);
    tags.tags.push(Tag::read(&parts(&tag).unwrap()[0]).unwrap());
    tags
}

/// The keys and texts that a program finds in the tags once they are written.
fn written(tags: &Matroska) -> Vec<(String, String)> {
    let mut read = Matroska::new(VIDEO);
    for tag in &tags.tags {
        read.tags
            .push(Tag::read(&parts(&tag.bytes()).unwrap()[0]).unwrap());
    }
    let items = read.items(binary::name);
    let entries = items.entries();
    entries
        .map(|(key, text, _)| (key.to_owned(), text.to_owned()))
        .collect()
}

fn language(code: &str) -> Vec<u8> {
    build(id::TAG_LANGUAGE, code.as_bytes())
}

#[test]
fn a_value_in_another_language_has_its_own_key() {
    let marked = build(id::TAG_DEFAULT, &[1]);
    let mut tags = tags(&[
        // A program can mark all of them as the main one.
        simple("TITLE", "The Film", &[language("eng"), marked.clone()]),
        simple("TITLE", "Der Film", &[language("ger"), marked]),
        simple(
            "TITLE",
            "Le Film",
            &[build(id::TAG_LANGUAGE_BCP47, b"fr-CA"), language("fre")],
        ),
        simple("ARTIST", "One", &[]),
    ]);
    let mut change = |key: &str, texts: &[&str]| {
        let texts: Vec<_> = texts.iter().map(|text| (*text).to_owned()).collect();
        tags.replace(key, &texts).unwrap();
        written(&tags)
    };
    let expected = [
        ("ARTIST", "One"),
        ("ARTIST", "Two"),
        ("TITLE", "The Film"),
        ("TITLE@FR-CA", "Le Film"),
        ("TITLE@GER", "Der Film"),
    ];
    assert_eq!(change("ARTIST", &["One", "Two"]), pairs(&expected));
    let expected = [
        ("ARTIST", "One"),
        ("ARTIST", "Two"),
        ("TITLE@FR-CA", "Le Film"),
        ("TITLE@GER", "Another"),
        ("TITLE@GER", "More"),
    ];
    change("TITLE", &[]);
    assert_eq!(change("TITLE@GER", &["Another", "More"]), pairs(&expected));
    change("ARTIST", &[]);
    change("TITLE@GER", &[]);
    change("TITLE@FR-CA", &[]);
    for key in ["30:TITLE@GER", "30:TITLE@DE-AT", "30:TITLE@XX"] {
        change(key, &["Neu"]);
    }
    let expected = [
        ("30:TITLE", "New"),
        ("30:TITLE@DE-AT", "Neu"),
        ("30:TITLE@GER", "Neu"),
        ("30:TITLE@XX", "Neu"),
    ];
    assert_eq!(change("30:TITLE", &["New"]), pairs(&expected));
}

/// The older kind of language has to be one with three letters. `FFmpeg` goes by the end of any
/// other one, so the French of Canada (`fr-ca`) would become Catalan (`ca`).
#[test]
fn a_new_value_has_both_kinds_of_language() {
    for (code, older) in [
        ("GER", "ger"),
        ("FR-CA", "fre"),
        ("GSW-CH", "gsw"),
        ("TA-LK", "tam"),
        ("XX", "mis"),
    ] {
        let mut expected = vec![language(older)];
        if code.len() != 3 {
            let newer = code.to_lowercase();
            expected.push(build(id::TAG_LANGUAGE_BCP47, newer.as_bytes()));
        }
        expected.push(build(id::TAG_DEFAULT, &[0]));
        let new = Simple::new("TITLE", Some(code), "A").bytes;
        assert!(
            new.windows(expected.concat().len())
                .any(|part| part == expected.concat()),
            "{code}"
        );
    }
}

/// `MKVToolNix` writes no mark if its user gives none, and by the standard, that is a main value.
/// `FFmpeg` writes none for translations either, but then there is a value without a language.
#[test]
fn a_language_without_a_mark_can_be_the_main_one() {
    let mut tags = tags(&[
        simple("ARTIST", "One", &[language("eng")]),
        simple("ARTIST", "Two", &[language("eng")]),
        simple("ARTIST", "Eins", &[language("ger")]),
        simple("GENRE", "Schauspiel", &[language("ger")]),
        simple("GENRE", "Drama", &[]),
        simple("title", "The Film", &[language("eng")]),
    ]);
    let expected = [
        ("ARTIST", "One"),
        ("ARTIST", "Two"),
        ("ARTIST@GER", "Eins"),
        ("GENRE", "Drama"),
        ("GENRE@GER", "Schauspiel"),
        ("TITLE@ENG", "The Film"),
    ];
    assert_eq!(written(&tags), pairs(&expected));
    for key in ["ARTIST", "GENRE"] {
        tags.replace(key, &[]).unwrap();
    }
    let expected = [
        ("ARTIST@GER", "Eins"),
        ("GENRE@GER", "Schauspiel"),
        ("TITLE@ENG", "The Film"),
    ];
    assert_eq!(written(&tags), pairs(&expected));
}

/// `FFmpeg` writes the title of a film into the file itself, and one in another language as a tag
/// that it does not mark. That one has to have the same key whether there is another title or not.
#[test]
fn a_translated_title_from_ffmpeg_stays() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.mkv");
    let videos = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/videos");
    fs::copy(videos.join("video.mkv"), &path).unwrap();
    let mut tags = tags(&[simple("TITLE", "Der Film", &[language("ger")])]);
    tags.title = Some("The Film".to_owned());
    tags.save(&path).unwrap();
    for (field, text) in [
        (Field::Genre, "Drama"),
        (Field::Title, ""),
        (Field::Title, "Another Film"),
    ] {
        let data = read(&path, &Custom::default()).unwrap();
        let texts = Some(text.to_owned()).filter(|text| !text.is_empty());
        let edits = std::iter::once((field, Vec::from_iter(texts))).collect();
        let plan = plan(&data, &edits, Some(&Kept::default())).unwrap();
        Change::new(&data, plan).save(&path).unwrap();
        let now = shown(&path, VIDEO);
        let titles = now.iter().filter(|(key, _)| key.starts_with("TITLE"));
        let expected = pairs(&[("TITLE@GER", "Der Film")]);
        assert!(titles.eq(&expected), "{field:?} {text}: {now:?}");
    }
    let data = read(&path, &Custom::default()).unwrap();
    assert_eq!(data.fields[&Field::Title], ["Another Film"]);
}

/// What is inside a value belongs to that one, also if another one is gone.
#[test]
fn values_keep_what_is_inside_them() {
    let inside = |text| simple("SORT_WITH", text, &[]);
    let mut tags = tags(&[
        simple("ARTIST", "The One", &[inside("One, The")]),
        simple("ARTIST", "The Two", &[inside("Two, The")]),
        simple("ARTIST", "The Six", &[inside("Six, The")]),
    ]);
    let mut change = |texts: &[&str]| {
        let texts: Vec<_> = texts.iter().map(|text| (*text).to_owned()).collect();
        tags.replace("ARTIST", &texts).unwrap();
        let simple = tags.tags[0].simple.iter();
        simple
            .map(|simple| simple.bytes.clone())
            .collect::<Vec<_>>()
    };
    let six = simple("ARTIST", "The Six", &[inside("Six, The")]);
    let two = simple("ARTIST", "The Two", &[inside("Two, The")]);
    assert_eq!(change(&["The Six", "The Two"]), [six.clone(), two.clone()]);
    let new = simple("ARTIST", "New", &[]);
    assert_eq!(change(&["The Six", "The Two", "New"]), [six, two, new]);
}

/// `MKVToolNix` leaves out the number of level 50, as that is the default one.
#[test]
fn the_name_of_a_level_can_stand_for_its_number() {
    let kind = |name: &[u8]| build(id::TARGET_TYPE, name);
    for (targets, expected) in [
        (vec![kind(b"ALBUM")], "50:TITLE"),
        (vec![kind(b"CONCERT")], "50:TITLE"),
        (vec![kind(b"ALBUM"), level(60)], "60:TITLE"),
        (vec![kind(b"SONG")], "TITLE"),
        (vec![], "TITLE"),
    ] {
        let tag = tag(&targets, &[simple("TITLE", "A", &[])]);
        let mut tags = Matroska::new(AUDIO);
        tags.tags.push(Tag::read(&parts(&tag).unwrap()[0]).unwrap());
        assert_eq!(written(&tags), pairs(&[(expected, "A")]));
    }
}

/// The specification asks for a list that is the first element and leads to all others.
#[test]
fn a_new_list_of_contents_is_complete() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Film.mkv");
    let other = build(id::CHAPTERS, b"");
    let cues = build(id::CUES, b"");
    let film = [void(120), info("A"), other, tracks(), cluster(1), cues];
    fs::write(&path, file(&film)).unwrap();
    let mut tags = Matroska::new(VIDEO);
    tags.replace("ARTIST", &["One".to_owned()]).unwrap();
    tags.save(&path).unwrap();
    let mut reader = io::Cursor::new(fs::read(&path).unwrap());
    let index = index(&mut reader).unwrap();
    let list = index.elements[0];
    assert_eq!(
        (list.id, list.start),
        (id::SEEK_HEAD, index.segment.content)
    );
    let entries = entries(&content(&mut reader, &list, MOST).unwrap()).unwrap();
    let mut listed: Vec<_> = entries.iter().map(|(id, _)| *id).collect();
    listed.sort_unstable();
    let mut all = [id::INFO, id::CHAPTERS, id::TRACKS, id::CUES, id::TAGS];
    all.sort_unstable();
    assert_eq!(listed, all);
}

/// A list can say that there are more elements inside of others. Reading each of them could go on for
/// minutes.
#[test]
fn a_list_of_contents_cannot_have_an_element_read_twice() {
    let inside = build(id::TAGS, &tag(&[], &[simple("ARTIST", "Two", &[])]));
    let artist = tag(&[], &[simple("ARTIST", "One", &[])]);
    let tags = build(id::TAGS, &[artist, inside.clone()].concat());
    let ends = tags.len() - inside.len();
    let length = seek_head(&[(id::TAGS, 0), (id::TAGS, 0)]).len();
    let list = seek_head(&[(id::TAGS, length + ends), (id::TAGS, length)]);
    let film = file(&[list, tags, tracks(), cluster(1)]);
    let index = index(&mut io::Cursor::new(film)).unwrap();
    let found: Vec<_> = index.elements.iter().map(|element| element.id).collect();
    assert_eq!(found, [id::SEEK_HEAD, id::TAGS, id::TRACKS]);
}

#[test]
fn an_element_has_no_more_parts_than_fit_in_memory() {
    let voids = |number| build(id::VOID, b"").repeat(number);
    assert_eq!(parts(&voids(1 << 20)).unwrap().len(), 1 << 20);
    assert!(parts(&voids((1 << 20) + 1)).is_err());
}

/// Players that know no levels take the last value of a name. That has to be the one of the song.
#[test]
fn the_tag_of_a_song_comes_after_that_of_its_album() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Song.mka");
    fs::write(&path, file(&with_list(&[info(""), tracks(), cluster(1)]))).unwrap();
    let mut tags = Matroska::new(AUDIO);
    for (key, text) in [
        ("TITLE", "Song"),
        ("30:TITLE", "Song"),
        ("50:TITLE", "Album"),
    ] {
        tags.replace(key, &[text.to_owned()]).unwrap();
    }
    tags.save(&path).unwrap();
    let tags = Matroska::read(&path, AUDIO, false).unwrap().unwrap();
    let levels: Vec<_> = tags.tags.iter().map(|tag| tag.level).collect();
    assert_eq!(levels, [Some(50), Some(30), None]);
    let bytes = fs::read(&path).unwrap();
    let album = [level(50), build(id::TARGET_TYPE, b"ALBUM")].concat();
    assert!(bytes.windows(album.len()).any(|part| part == album));
    assert_eq!(has_lossless_sound(&path).unwrap(), Some(true));
    assert_eq!(bits(&path).unwrap(), Some(24));
}

#[test]
fn checksums_and_longer_sizes_in_tags_are_read() {
    let inside = simple("TITLE", "A", &[]);
    let summed = build(id::TAG, &[checksum(&inside), inside].concat());
    let long = stretched(&summed).unwrap();
    for tag in [summed, long] {
        let mut tag = Tag::read(&parts(&tag).unwrap()[0]).unwrap();
        tag.simple[0].set("B").unwrap();
        let expected = simple("TITLE", "B", &[]);
        assert_eq!(tag.bytes(), build(id::TAG, &expected));
    }
    let content = [checksum(b"wrong"), build(id::TAG_NAME, b"TITLE")].concat();
    let whole = build(id::SIMPLE_TAG, &content);
    let mut simple_tag = Simple::read(&parts(&whole).unwrap()[0]).unwrap();
    simple_tag.set("C").unwrap();
    assert_eq!(simple_tag.bytes, simple("TITLE", "C", &[]));
}

#[test]
fn a_key_has_a_level_and_a_name() {
    for (typed, expected) in [
        ("30:mood", "30:MOOD"),
        ("50: Title", "50:TITLE"),
        ("50:title@de-AT", "50:TITLE@DE-AT"),
        ("title@de", "TITLE@GER"),
        ("title@deu", "TITLE@GER"),
        ("title@vi", "TITLE@VIE"),
        ("title@xx", "TITLE@XX"),
        ("title@ger", "TITLE@GER"),
        ("A@B", "A@B"),
        ("mood", "MOOD"),
        ("info:title", TITLE),
        ("MY:FIELD", "MY:FIELD"),
    ] {
        assert_eq!(normalize(typed).as_deref(), Ok(expected), "{typed}");
    }
    for typed in [
        "",
        "30:",
        "0:TITLE",
        "256:TITLE",
        "30:50:TITLE",
        "TITLE@DE@GER",
        "@GER",
        "INFO:DATE",
        "A\tB",
    ] {
        assert!(normalize(typed).is_err(), "{typed}");
    }
}

fn edit_list(path: &Path) -> (Matroska, crate::tags::pictures::List) {
    use crate::tags::{Native, pictures::List};
    let tags = Matroska::read(path, AUDIO, true).unwrap().unwrap();
    let native = Native::Matroska(tags);
    let before = native.listed();
    let Native::Matroska(tags) = native else {
        unreachable!()
    };
    (
        tags,
        List {
            location: Location::MatroskaAudio,
            after: before.clone(),
            before,
        },
    )
}

#[test]
fn an_edit_keeps_the_other_attached_files_and_the_right_targets() {
    use crate::tags::pictures::{Kind, Picture};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("art.mka");
    let font = attachment("BACK.PNG", "font/ttf", "", b"font", 3);
    let small = attachment("small_cover.jpg", "image/jpeg", "", b"image", 4);
    let unknown = build(0x4675, b"private");
    let first = attachment("cover.jpg", "image/jpeg", "Main", b"image", 1);
    let data = [unknown.clone(), parts(&first).unwrap()[0].content.to_vec()].concat();
    let first = build(id::ATTACHED_FILE, &[checksum(&data), data].concat());
    let other = attachment("cover-2.jpg", "image/jpeg", "Main", b"image", 2);
    let data = [first, font.clone(), small.clone(), other].concat();
    let files = build(id::ATTACHMENTS, &[checksum(&data), data].concat());
    let target = |uid| build(id::TAG_ATTACHMENT_UID, &[uid]);
    let about = |name, targets: &[Vec<u8>]| tag(targets, &[simple("ARTIST", name, &[])]);
    let kept = about("First", &[target(1)]);
    let track = build(id::TARGET_PARTS[0], &[8]);
    let tags = [
        kept.clone(),
        about("Second", &[target(2), track.clone()]),
        about("Both", &[target(1), target(2)]),
        about("All", &[target(2), target(0), track]),
        about("Every picture", &[target(1), target(0)]),
    ];
    let before = file(&with_list(&[
        void(100),
        info(""),
        tracks(),
        cluster(1),
        files,
        build(id::CUES, &[]),
        build(id::CHAPTERS, &[]),
        cluster(2),
        build(id::TAGS, &tags.concat()),
    ]));
    fs::write(&path, &before).unwrap();
    let (mut tags, mut list) = edit_list(&path);
    assert_eq!(list.before[1].name(), "Other (small_cover.jpg)");
    assert_eq!(list.before[1].description, "");
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[9; 2000]].concat();
    list.after[0] = Picture::with(&png)
        .unwrap()
        .described(Kind::of_code(4), "New")
        .replacing(&list.before[0]);
    list.after.pop();
    tags.attached.prepare(&mut list).unwrap();
    assert_eq!(
        tags.attached.losses(&list),
        [
            "Tag about a removed picture",
            "Link from a tag to a removed picture",
            "Tag about a removed picture",
        ]
    );
    tags.save_with(&path, Some(&list)).unwrap();
    check(&path, &before);
    let bytes = fs::read(&path).unwrap();
    let contains = |piece: &[u8]| bytes.windows(piece.len()).any(|part| part == piece);
    for other in [font, small, unknown, kept, about("Both", &[target(1)])] {
        assert!(contains(&other), "{other:?}");
    }
    assert!(!contains(b"Second") && !contains(b"All"));
    let (mut tags, mut stored) = edit_list(&path);
    assert_eq!(stored.before, list.after);
    let file = &tags.attached.pictures[0];
    assert_eq!((file.uid, file.name.as_str()), (1, "back-2.png"));
    stored.after.clear();
    tags.attached.prepare(&mut stored).unwrap();
    tags.save_with(&path, Some(&stored)).unwrap();
    check(&path, &before);
    let (tags, stored) = edit_list(&path);
    assert_eq!(stored.before, []);
    assert_eq!(tags.attached.targets, [[0; 0]; 0]);
    assert_eq!(tags.items(binary::name).get("ARTIST"), [] as [&str; 0]);
}

#[test]
fn an_edit_needs_distinct_numbers_and_cannot_break_a_track_link() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("art.mka");
    for number in [0, 1, 2] {
        let font = attachment("text", "font/ttf", "", b"font", number);
        let art = attachment("drawing", "image/svg+xml", "", b"<svg/>", 1);
        let files = build(id::ATTACHMENTS, &[font, art].concat());
        let link = build(id::TRACK, &build(id::ATTACHMENT_LINK, &[1]));
        let tracks = build(id::TRACKS, &link);
        fs::write(&path, file(&[info(""), tracks, files])).unwrap();
        let (tags, mut list) = edit_list(&path);
        list.after.clear();
        let why = tags.attached.prepare(&mut list).unwrap_err();
        assert_eq!(why.contains("track"), number == 2);
    }
}

#[test]
fn the_first_picture_also_has_to_share_names_with_other_files() {
    use crate::tags::pictures::Picture;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("art.mka");
    let font = attachment("Cover.JPG", "font/ttf", "", b"font", 9);
    let list = build(id::ATTACHMENTS, &font);
    fs::write(
        &path,
        file(&[info(""), tracks(), list, void(100), cluster(1)]),
    )
    .unwrap();
    let (mut tags, mut list) = edit_list(&path);
    list.after
        .push(Picture::with(&[0xff, 0xd8, 0xff, 0xe0]).unwrap());
    tags.attached.prepare(&mut list).unwrap();
    tags.save_with(&path, Some(&list)).unwrap();
    let (tags, stored) = edit_list(&path);
    assert_eq!(stored.before, list.after);
    let added = &tags.attached.pictures[0];
    assert_eq!(added.name, "cover-2.jpg");
    assert!(![0, 9].contains(&added.uid));
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.windows(font.len()).any(|part| part == font));
}
