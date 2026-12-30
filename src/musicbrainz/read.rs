//! The search index and the release service use slightly different shapes, in particular
//! for numbers and artist credits. Missing text is never an instruction to erase a tag.

use serde_json::Value;

use super::{
    Answer, Edition, Release, Request, Track, Values,
    client::{Kind, valid_id},
};
use crate::{
    tags::{Field, Split, musician_text},
    tr,
};

fn invalid() -> &'static str {
    tr!("Could not read the answer from MusicBrainz.")
}

fn items<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .filter(|s| !s.contains('\0'))
        .unwrap_or_default()
}

fn number(value: &Value, key: &str) -> Option<usize> {
    value[key]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .or_else(|| text(value, key).parse().ok())
}

fn add(tags: &mut Values, field: Field, value: &str) {
    if value.trim().is_empty() || value.contains('\0') || Split::divides(value) {
        return;
    }
    let all = tags.entry(field).or_default();
    if !all.iter().any(|v| v == value) {
        all.push(value.to_owned());
    }
}

fn add_id(tags: &mut Values, field: Field, source: &Value) {
    let id = text(source, "id");
    if valid_id(id) {
        add(tags, field, id);
    }
}

fn artists(tags: &mut Values, source: &Value, album: bool) {
    let (artist, sort, split) = if album {
        (
            Field::AlbumArtist,
            Field::AlbumArtistSort,
            Field::AlbumArtistSplit,
        )
    } else {
        (Field::Artist, Field::ArtistSort, Field::ArtistSplit)
    };
    let mut parts = vec![""];
    let mut sorted = String::new();
    let mut various = false;
    for credit in items(source, "artist-credit") {
        let person = &credit["artist"];
        let mut name = text(credit, "name");
        if name.is_empty() {
            name = text(person, "name");
        }
        if name.is_empty() {
            return;
        }
        let join = text(credit, "joinphrase");
        parts.extend([name, join]);
        let key = text(person, "sort-name");
        sorted.push_str(if key.is_empty() { name } else { key });
        sorted.push_str(join);
        various |= text(person, "id") == "89ad4ac3-39f7-470e-963a-56509c546377";
    }
    if parts.len() == 1 {
        return;
    }
    add(tags, artist, &parts.concat());
    add(tags, sort, &sorted);
    let ids = if album {
        Field::MbReleaseArtistId
    } else {
        Field::MbArtistId
    };
    for credit in items(source, "artist-credit") {
        add_id(tags, ids, &credit["artist"]);
    }
    if parts.len() > 3 && !parts.iter().any(|p| Split::divides(p)) {
        tags.insert(split, vec![Split::stored(parts)]);
    }
    if album && various {
        add(tags, Field::Compilation, "1");
    }
}

fn edition(data: &Value) -> Result<Edition, String> {
    let id = text(data, "id");
    if !valid_id(id) || text(data, "title").trim().is_empty() {
        return Err(invalid().into());
    }
    let mut tags = Values::new();
    add(&mut tags, Field::MbReleaseId, id);
    artists(&mut tags, data, true);
    for (field, key) in [
        (Field::Album, "title"),
        (Field::ReleaseDate, "date"),
        (Field::ReleaseCountry, "country"),
        (Field::Barcode, "barcode"),
    ] {
        add(&mut tags, field, text(data, key));
    }
    add(
        &mut tags,
        Field::ReleaseStatus,
        &text(data, "status").to_lowercase(),
    );
    let group = &data["release-group"];
    add_id(&mut tags, Field::MbReleaseGroupId, group);
    add(
        &mut tags,
        Field::OriginalDate,
        text(group, "first-release-date"),
    );
    add(
        &mut tags,
        Field::ReleaseType,
        &text(group, "primary-type").to_lowercase(),
    );
    for kind in items(group, "secondary-types").filter_map(Value::as_str) {
        add(&mut tags, Field::ReleaseType, &kind.to_lowercase());
    }
    for label in items(data, "label-info") {
        add(&mut tags, Field::Label, text(&label["label"], "name"));
        add(
            &mut tags,
            Field::CatalogNumber,
            text(label, "catalog-number"),
        );
    }
    let media: Vec<_> = items(data, "media")
        .map(|m| (text(m, "format").to_owned(), count(m)))
        .collect();
    let count = number(data, "track-count")
        .unwrap_or_else(|| media.iter().map(|(_, n)| *n).fold(0, usize::saturating_add));
    Ok(Edition {
        id: id.into(),
        tags,
        note: text(data, "disambiguation").into(),
        media,
        count,
        score: number(data, "score").unwrap_or_default(),
    })
}

fn count(medium: &Value) -> usize {
    number(medium, "track-count").unwrap_or_else(|| items(medium, "tracks").count())
}

fn performer(rel: &Value, kind: &str) -> String {
    let mut attributes: Vec<_> = items(rel, "attributes").filter_map(Value::as_str).collect();
    match kind {
        "vocal" => attributes.push("vocals"),
        "performing orchestra" => attributes.push("orchestra"),
        "instrument" if attributes.is_empty() => attributes.push("instruments"),
        "instrument" | "performer" => (),
        _ => attributes.push(kind),
    }
    attributes.join(" ")
}

#[derive(Clone, Copy)]
enum Scope {
    Disc(usize),
    Recording,
    Work { instrumental: bool },
}

fn credits(tags: &mut Values, source: &Value, scope: Scope) {
    for rel in items(source, "relations") {
        let kind = text(rel, "type");
        let mut attributes = items(rel, "attributes").filter_map(Value::as_str);
        // A release relationship can name a specific medium, for instance the DJ of disc 2.
        // Unqualified release credits need not apply to any particular recording.
        if let Scope::Disc(disc) = scope
            && !attributes
                .any(|a| a.strip_prefix("medium ").and_then(|n| n.parse().ok()) == Some(disc))
        {
            continue;
        }
        if matches!(scope, Scope::Recording) && kind == "performance" && rel["work"].is_object() {
            let work = &rel["work"];
            add_id(tags, Field::MbWorkId, work);
            add(tags, Field::Work, text(work, "title"));
            let instrumental = attributes.any(|a| a == "instrumental");
            credits(tags, work, Scope::Work { instrumental });
            continue;
        }
        let mut name = text(rel, "target-credit");
        if name.is_empty() {
            name = text(&rel["artist"], "name");
        }
        if name.is_empty() || !rel["artist"].is_object() {
            continue;
        }
        let field = match kind {
            "composer" => {
                add_id(tags, Field::MbComposerId, &rel["artist"]);
                Field::Composer
            }
            "lyricist" | "librettist" if matches!(scope, Scope::Work { instrumental: true }) => {
                continue;
            }
            "lyricist" | "librettist" => Field::Lyricist,
            "writer" => Field::Writer,
            "arranger" | "instrument arranger" | "vocal arranger" | "orchestrator" => {
                Field::Arranger
            }
            "conductor" => Field::Conductor,
            "producer" => Field::Producer,
            "audio" | "engineer" | "live sound" | "sound" => Field::Engineer,
            "mix" => Field::Mixer,
            "mix-DJ" => Field::DjMixer,
            "remixer" => Field::Remixer,
            "instrument"
            | "vocal"
            | "performer"
            | "performing orchestra"
            | "chorus master"
            | "concertmaster" => {
                add(
                    tags,
                    Field::Performer,
                    &musician_text(name, &performer(rel, kind)),
                );
                continue;
            }
            _ => continue,
        };
        add(tags, field, name);
    }
}

fn track(data: &Value, medium: &Value, discs: usize, disc: usize, position: usize) -> Track {
    let recording = &data["recording"];
    let mut tags = Values::new();
    add_id(&mut tags, Field::MbReleaseTrackId, data);
    add_id(&mut tags, Field::MbRecordingId, recording);
    let source = if data["artist-credit"].is_array() {
        data
    } else {
        recording
    };
    artists(&mut tags, source, false);
    let title = text(data, "title");
    add(
        &mut tags,
        Field::Title,
        if title.is_empty() {
            text(recording, "title")
        } else {
            title
        },
    );
    for (field, n) in [
        (Field::DiscNumber, disc),
        (Field::DiscTotal, discs),
        (Field::TrackNumber, position),
        (Field::TrackTotal, count(medium)),
    ] {
        add(&mut tags, field, &n.to_string());
    }
    add(&mut tags, Field::DiscSubtitle, text(medium, "title"));
    add(&mut tags, Field::Medium, text(medium, "format"));
    for code in items(recording, "isrcs").filter_map(Value::as_str) {
        add(&mut tags, Field::Isrc, code);
    }
    credits(&mut tags, recording, Scope::Recording);
    Track {
        id: text(data, "id").into(),
        recording: text(recording, "id").into(),
        disc,
        position,
        number: text(data, "number").into(),
        length: data["length"]
            .as_u64()
            .or_else(|| recording["length"].as_u64())
            .filter(|n| *n > 0),
        tags,
    }
}

fn release(data: &Value) -> Result<Release, String> {
    let edition = edition(data)?;
    let discs = edition.media.len();
    let mut tracks = Vec::new();
    let mut incomplete = edition.count
        > items(data, "media")
            .map(|m| items(m, "tracks").count())
            .sum();
    for (i, medium) in items(data, "media").enumerate() {
        let disc = number(medium, "position").unwrap_or(i + 1);
        let first = tracks.len();
        incomplete |= count(medium) > items(medium, "tracks").count();
        if medium["pregap"].is_object() {
            tracks.push(track(&medium["pregap"], medium, discs, disc, 0));
        }
        for (i, t) in items(medium, "tracks").enumerate() {
            tracks.push(track(
                t,
                medium,
                discs,
                disc,
                number(t, "position").unwrap_or(i + 1),
            ));
        }
        for (i, t) in items(medium, "data-tracks").enumerate() {
            let position =
                number(t, "position").unwrap_or_else(|| count(medium).saturating_add(i + 1));
            tracks.push(track(t, medium, discs, disc, position));
        }
        let mut shared = Values::new();
        credits(&mut shared, data, Scope::Disc(disc));
        for track in &mut tracks[first..] {
            for (&field, values) in &shared {
                for value in values {
                    add(&mut track.tags, field, value);
                }
            }
        }
    }
    if tracks.is_empty() {
        return Err(tr!("This release has no tracks to match.").into());
    }
    Ok(Release {
        edition,
        tracks,
        incomplete,
    })
}

pub(super) fn answer(request: &Request, bytes: &[u8]) -> Result<Answer, String> {
    let data: Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if let Kind::Release(id) = &request.0 {
        let album = release(&data)?;
        if !album.edition.id.eq_ignore_ascii_case(id) {
            return Err(invalid().into());
        }
        return Ok(Answer::Release(album));
    }
    let results = data["releases"].as_array().ok_or_else(invalid)?;
    let rows = results.iter().map(edition).collect::<Result<Vec<_>, _>>()?;
    let next = request.next(rows.len(), number(&data, "count").unwrap_or_default());
    Ok(Answer::Page(rows, next))
}
