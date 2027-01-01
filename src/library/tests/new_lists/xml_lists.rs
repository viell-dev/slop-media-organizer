//! Lists as written in files by Helium 11.5. The line endings and the fields without values are
//! part of the text.

use super::{
    super::kinds::{KINDS, chosen, put, stored},
    *,
};
use lofty::{
    config::WriteOptions,
    mp4::{Atom, AtomData, AtomIdent, DataType, Ilst},
    tag::TagExt,
};

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<Tracks>\r\n\
    <Track>\r\n<Artist>Artist&#32;A</Artist>\r\n<Title>Alpha</Title>\r\n<BPM>0</BPM>\r\n\
    <SongLength>12</SongLength>\r\n<Rating>0</Rating>\r\n<Obscure>0</Obscure>\r\n</Track>\r\n\
    <Track>\r\n<Artist>Artist&#32;B</Artist>\r\n<Title>Beta</Title>\r\n<BPM>0</BPM>\r\n\
    <SongLength>18</SongLength>\r\n<Rating>0</Rating>\r\n<Obscure>0</Obscure>\r\n</Track>\r\n\
    <Track>\r\n<Artist>Artist&#32;C</Artist>\r\n<Title>Gamma</Title>\r\n<BPM>0</BPM>\r\n\
    <SongLength>15</SongLength>\r\n<Rating>0</Rating>\r\n<Obscure>0</Obscure>\r\n</Track>\r\n\
    </Tracks>";
const MIX: &str = "TXXX:#Helium2 MixTag";

fn has(path: &Path, bytes: &[u8]) -> bool {
    fs::read(path)
        .unwrap()
        .windows(bytes.len())
        .any(|part| part == bytes)
}

#[test]
fn the_atom_of_a_list_keeps_its_type() {
    for code in [DataType::Reserved, DataType::Utf8, DataType::Utf16] {
        let kind = &KINDS[3];
        let dir = kind.folder(&[]);
        let path = dir.path().join(kind.file);
        let mut atoms = Ilst::default();
        let bytes = |text: &str| match code {
            DataType::Utf16 => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            _ => text.as_bytes().to_vec(),
        };
        let data = AtomData::Unknown {
            code,
            data: bytes(XML),
        };
        atoms.insert(Atom::new(AtomIdent::Fourcc(*b"sutr"), data));
        atoms.save_to_path(&path, WriteOptions::new()).unwrap();
        let atom = |text: &str| {
            let code = u32::from(code).to_be_bytes();
            let text = bytes(text);
            let length = u32::try_from(text.len() + 16).unwrap().to_be_bytes();
            [b"sutr".as_slice(), &length, b"data", &code, &[0; 4], &text].concat()
        };
        assert!(has(&path, &atom(XML)));
        let mut recording = Recording::open(dir, path);
        assert_eq!(recording.listed(), ["0 Alpha", "12 Beta", "30 Gamma"]);
        let mut draft = recording.draft();
        draft.edit(&[], &[(1, Title, "Dawn".into())]).unwrap();
        assert_eq!(recording.save(&draft, BESIDE), Ok(None));
        assert!(has(recording.path(), &atom(&XML.replace("Beta", "Dawn"))));
    }
}

#[test]
fn another_song_can_follow_one_that_has_no_length() {
    let list = XML.replace("<SongLength>15</SongLength>\r\n", "");
    let kind = &KINDS[2];
    let dir = kind.folder(&[(kind.helium, &list)]);
    let path = dir.path().join(kind.file);
    assert!(has(&path, format!("H2_Subtracks\0{list}").as_bytes()));
    let mut recording = Recording::open(dir, path);
    assert_eq!(recording.listed(), ["0 Alpha", "12 Beta", "30 Gamma"]);
    let mut draft = recording.draft();
    draft.split(Position::millis(35_000)).unwrap();
    assert_eq!(recording.save(&draft, BESIDE), Ok(None));
    let after = stored(recording.path(), kind.location, kind.helium).unwrap();
    let list = subtracks::read_helium(&after).unwrap();
    let starts = list.songs.iter().map(|song| song.start.time().as_secs());
    assert_eq!(starts.collect::<Vec<_>>(), [0, 12, 30, 35]);
    assert!(after.contains("<Title>Gamma</Title>"));
    assert!(after.contains("<SongLength>5</SongLength>"));
}

#[test]
fn a_wav_file_gets_the_same_list_in_its_new_id3_tag() {
    let kind = &KINDS[5];
    let dir = kind.folder(&[("SBTR", XML)]);
    let path = dir.path().join(kind.file);
    assert!(has(&path, format!("SBTR\x12\x02\0\0{XML}\0").as_bytes()));
    let before = read(&path, &Custom::default()).unwrap();
    assert!(before.tags.get(Location::Id3).is_none());
    assert!(!tags::plan(&before, &Fields::new(), None).unwrap().writes());
    let mut recording = Recording::open(dir, path);
    assert_eq!(recording.listed(), ["0 Alpha", "12 Beta", "30 Gamma"]);
    let mut draft = recording.draft();
    draft.edit(&[], &[(1, Title, "Dawn".into())]).unwrap();
    assert_eq!(recording.save(&draft, TAGS), Ok(None));
    let edited = XML.replace("Beta", "Dawn");
    for (location, key) in [(Location::Riff, "SBTR"), (Location::Id3, MIX)] {
        assert_eq!(
            stored(recording.path(), location, key).as_deref(),
            Some(edited.as_str()),
            "{key}"
        );
    }
}

#[test]
fn only_two_fields_that_are_updated_share_a_readable_list() {
    let kind = &KINDS[5];
    for (text, choices, copies) in [
        (XML, &[][..], true),
        ("Unknown", &[], false),
        (XML, &[("SBTR", Use::Read)], false),
        (XML, &[(MIX, Use::Read)], false),
    ] {
        let dir = kind.folder(&[("SBTR", text)]);
        let path = dir.path().join(kind.file);
        let edit = Fields::from([(Album, vec!["Pier".to_owned()])]);
        tags::write(&path, &edit, &chosen(choices)).unwrap();
        let data = read(&path, &Custom::default()).unwrap();
        assert!(data.tags.get(Location::Id3).is_some());
        assert_eq!(
            stored(&path, Location::Id3, MIX).as_deref(),
            copies.then_some(text)
        );
        assert_eq!(stored(&path, Location::Riff, "SBTR").as_deref(), Some(text));
    }
}

#[test]
fn an_edit_to_another_tag_can_fill_an_existing_id3_tag_but_never_replace_a_list() {
    let dir = KINDS[5].folder(&[("SBTR", XML)]);
    let path = dir.path().join("a.wav");
    let edit = Fields::from([(Album, vec!["Pier".to_owned()])]);
    tags::write(&path, &edit, &chosen(&[(MIX, Use::Ignore)])).unwrap();
    let data = read(&path, &Custom::default()).unwrap();
    assert!(data.tags.get(Location::Id3).is_some());
    assert_eq!(stored(&path, Location::Id3, MIX), None);
    assert!(!tags::plan(&data, &Fields::new(), None).unwrap().writes());
    let album = |name: &str| {
        let edit = Fields::from([(Album, vec![name.to_owned()])]);
        tags::write(&path, &edit, &Custom::default()).unwrap();
        stored(&path, Location::Id3, MIX).unwrap()
    };
    assert_eq!(album("Bay"), XML);
    let other = XML.replace("Beta", "Dusk");
    put(&path, Location::Id3, MIX, &other);
    assert_eq!(album("Cape"), other);
    assert_eq!(stored(&path, Location::Riff, "SBTR").as_deref(), Some(XML));
}

#[test]
fn copying_a_list_never_creates_the_id3_tag() {
    for usage in [Use::Update, Use::Read, Use::Ignore] {
        let dir = KINDS[5].folder(&[("SBTR", XML)]);
        let path = dir.path().join("a.wav");
        let mut custom = Custom::default();
        let mut rules = tags::Rules::default();
        rules.choose(Format::Wav, Location::Id3, usage);
        custom.set_rules(rules);
        let edit = Fields::from([(Album, vec!["Pier".to_owned()])]);
        tags::write(&path, &edit, &custom).unwrap();
        let data = read(&path, &Custom::default()).unwrap();
        assert!(data.tags.get(Location::Id3).is_none());
        assert_eq!(stored(&path, Location::Riff, "SBTR").as_deref(), Some(XML));
    }
}

#[test]
fn the_two_long_wave_formats_also_get_the_list_in_id3() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.wav");
    for kind in [*b"RF64", *b"BW64"] {
        fs::write(&path, testing::long_wav(kind)).unwrap();
        put(&path, Location::Riff, "SBTR", XML);
        let edit = Fields::from([(Album, vec!["Pier".to_owned()])]);
        tags::write(&path, &edit, &Custom::default()).unwrap();
        assert_eq!(stored(&path, Location::Id3, MIX).as_deref(), Some(XML));
    }
}
