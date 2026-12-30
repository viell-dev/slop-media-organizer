//! One cache per window, one request rate for the whole application.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use ureq::{Agent, Error};

use super::{Answer, read};
use crate::{
    PROGRAM, VERSION,
    tags::pictures::{LIMIT as PICTURE_LIMIT, Picture},
    tr, update,
};

const SERVICE: &str = "https://musicbrainz.org/ws/2";
const LIMIT: usize = 25;
const PATIENCE: Duration = Duration::from_secs(30);
/// A computer without a network fails faster than this.
const SLOW: Duration = Duration::from_secs(1);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// A validated request. No server address or path comes from the files or the search fields.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Request(pub(super) Kind);

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Kind {
    Search(String, usize),
    Disc(String),
    Release(String),
}

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn quote(term: &str) -> String {
    format!("\"{}\"", term.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The title of an album, and what is left of it without each part in brackets at the end. In files, that
/// is often the edition, the disc or the title in another language, which the service has elsewhere.
fn titles(album: &str) -> Vec<&str> {
    let mut titles = Vec::new();
    let mut left = album;
    while !left.is_empty() {
        titles.push(left);
        let start = left
            .ends_with([')', ']', '）'])
            .then(|| left.rfind(['(', '[', '（']));
        left = start.flatten().map_or("", |start| left[..start].trim_end());
    }
    titles
}

impl Request {
    /// Search for the given terms, or go straight to a release link or ID.
    ///
    /// # Errors
    /// Empty search or a link that does not name a release.
    pub fn search(album: &str, artist: &str, code: &str) -> Result<Self, String> {
        let code = code.trim();
        if valid_id(code) {
            return Ok(Self(Kind::Release(code.to_ascii_lowercase())));
        }
        if code.contains("://") || code.starts_with("musicbrainz.org/") {
            let path = code
                .strip_prefix("https://")
                .or_else(|| code.strip_prefix("http://"))
                .unwrap_or(code);
            let id = path
                .strip_prefix("musicbrainz.org/release/")
                .unwrap_or_default()
                .split(['/', '?', '#'])
                .next()
                .unwrap_or_default();
            return Self::release(id);
        }
        let mut terms = Vec::new();
        let titles: Vec<_> = titles(album.trim()).into_iter().map(quote).collect();
        if !titles.is_empty() {
            terms.push(format!("release:({})", titles.join(" OR ")));
        }
        if !artist.trim().is_empty() {
            terms.push(format!("artist:{}", quote(artist.trim())));
        }
        if !code.is_empty() {
            let code = quote(code);
            terms.push(format!("(barcode:{code} OR catno:{code})"));
        }
        if terms.is_empty() {
            return Err(
                tr!("Enter an album, artist, barcode, catalog number or release link.").into(),
            );
        }
        Ok(Self(Kind::Search(terms.join(" AND "), 0)))
    }

    /// Look up the selected release.
    ///
    /// # Errors
    /// The ID is missing or malformed.
    pub fn release(id: &str) -> Result<Self, String> {
        if !valid_id(id) {
            return Err(tr!("Use a link to a MusicBrainz release or its ID.").into());
        }
        Ok(Self(Kind::Release(id.to_ascii_lowercase())))
    }

    /// Approximate a CD table of contents from the lengths in milliseconds, in file order.
    #[must_use]
    pub fn disc(lengths: impl Iterator<Item = Option<u64>>) -> Option<Self> {
        let mut starts = Vec::new();
        let mut sector = 150;
        for ms in lengths {
            starts.push(sector.to_string());
            let frames = (ms?.checked_mul(75)?.checked_add(500)? / 1000).max(1);
            sector += frames;
            if sector > 450_000 || starts.len() > 99 {
                return None;
            }
        }
        (!starts.is_empty()).then(|| {
            Self(Kind::Disc(format!(
                "1+{}+{sector}+{}",
                starts.len(),
                starts.join("+")
            )))
        })
    }

    pub(super) fn next(&self, n: usize, count: usize) -> Option<Self> {
        if let Kind::Search(query, offset) = &self.0
            && n > 0
            && offset + n < count
        {
            return Some(Self(Kind::Search(query.clone(), offset + n)));
        }
        None
    }

    fn send(&self, base: &str, timeout: Duration) -> Result<Vec<u8>, Error> {
        let agent = agent(base, timeout, 0);
        let request = match &self.0 {
            Kind::Search(q, offset) => agent
                .get(format!(
                    "{base}/release?fmt=json&limit={LIMIT}&offset={offset}"
                ))
                .query("query", q),
            // The answer lists the media anyway. MusicBrainz refuses the request if it asks for them.
            Kind::Disc(toc) => agent.get(format!(
                "{base}/discid/-?fmt=json&toc={toc}&media-format=all\
                 &inc=artist-credits+labels+release-groups"
            )),
            Kind::Release(id) => agent.get(format!(
                "{base}/release/{id}?fmt=json&inc=recordings+artist-credits+labels+release-groups\
                 +isrcs+artist-rels+work-rels+recording-level-rels+work-level-rels"
            )),
        };
        request
            .call()?
            .body_mut()
            .with_config()
            .limit(32 * 1024 * 1024)
            .read_to_vec()
    }
}

fn agent(base: &str, timeout: Duration, redirects: u32) -> Agent {
    Agent::config_builder()
        .https_only(base.starts_with("https:"))
        .user_agent(format!(
            "{PROGRAM}/{VERSION} ( {} )",
            env!("CARGO_PKG_REPOSITORY")
        ))
        .timeout_global(Some(timeout))
        .max_redirects(redirects)
        .tls_config(update::tls())
        .build()
        .into()
}

/// Keep successful answers until the window closes. Clone the handle for the worker thread.
#[derive(Clone, Default)]
pub struct Client {
    cache: Arc<Mutex<HashMap<Request, Arc<Answer>>>>,
    local: Option<String>,
}

impl Client {
    /// Use a fixture server on this machine for window tests.
    #[must_use]
    pub fn loopback(port: u16) -> Self {
        Self {
            local: Some(format!("http://127.0.0.1:{port}")),
            ..Self::default()
        }
    }

    /// Ask the Cover Art Archive for the front of this edition. The archive redirects to
    /// the host of the picture. Only the local fixture server uses plain HTTP.
    ///
    /// # Errors
    /// No such cover, the request failed or the answer is not a picture that the editor accepts.
    pub fn front(&self, id: &str) -> Result<Picture, String> {
        if !valid_id(id) {
            return Err(tr!("Missing release ID.").into());
        }
        let base = self
            .local
            .as_deref()
            .unwrap_or("https://coverartarchive.org");
        let archive = agent(base, Duration::from_secs(12), 5);
        let url = format!("{base}/release/{id}/front-1200");
        let response = archive.get(url).call().and_then(|mut response| {
            response
                .body_mut()
                .with_config()
                .limit(PICTURE_LIMIT as u64)
                .read_to_vec()
        });
        match response {
            Ok(bytes) => Picture::with(&bytes),
            Err(Error::StatusCode(404)) => Err(tr!("No front cover for this release.").into()),
            Err(Error::BodyExceedsLimit(_)) => Err(tr!("The cover has more than 12 MB.").into()),
            Err(Error::Timeout(_)) => {
                Err(tr!("The Cover Art Archive did not respond in time.").into())
            }
            Err(_) => Err(tr!("Could not load the cover from the Cover Art Archive.").into()),
        }
    }

    /// Run off the UI thread. Call `retrying` when the service is busy. Cancellation stops
    /// further requests and discards the result of an outstanding one.
    ///
    /// # Errors
    /// The search was stopped, the service could not answer or its reply was unreadable.
    pub fn get(
        &self,
        request: &Request,
        stop: &AtomicBool,
        retrying: impl Fn(),
    ) -> Result<Arc<Answer>, String> {
        self.fetch(
            request,
            stop,
            retrying,
            self.local.as_deref().unwrap_or(SERVICE),
            PATIENCE,
        )
    }

    pub(super) fn fetch(
        &self,
        request: &Request,
        stop: &AtomicBool,
        retrying: impl Fn(),
        base: &str,
        patience: Duration,
    ) -> Result<Arc<Answer>, String> {
        if let Some(answer) = self.cache.lock().unwrap().get(request) {
            return Ok(answer.clone());
        }
        let end = Instant::now() + patience;
        let mut wait = Duration::from_secs(1);
        let mut earliest = Instant::now();
        loop {
            let remaining = reserve(earliest, end, stop)?;
            let start = Instant::now();
            let result = request.send(base, remaining.min(Duration::from_secs(12)));
            if stop.load(Ordering::Relaxed) {
                return Err(tr!("Search stopped.").into());
            }
            // Without a route for IPv6, a service that does not respond over IPv4 ends with the error for
            // the missing route, but not as fast as without any network.
            let is_slow = start.elapsed() >= SLOW;
            let answer = match result {
                Ok(bytes) => read::answer(request, &bytes)?,
                Err(Error::StatusCode(404)) if matches!(request.0, Kind::Disc(_)) => {
                    Answer::Page(Vec::new(), None)
                }
                Err(Error::StatusCode(404)) => {
                    return Err(tr!("MusicBrainz could not find this release.").into());
                }
                Err(error) if is_busy(&error, is_slow) => {
                    retrying();
                    earliest = Instant::now() + wait;
                    wait = (wait * 2).min(Duration::from_secs(5));
                    continue;
                }
                Err(error) => return Err(tr!("Could not reach MusicBrainz. {error}", error)),
            };
            let answer = Arc::new(answer);
            self.cache
                .lock()
                .unwrap()
                .insert(request.clone(), answer.clone());
            return Ok(answer);
        }
    }
}

/// Whether to try again after this error, as the service has too much to do.
fn is_busy(error: &Error, is_slow: bool) -> bool {
    match error {
        Error::StatusCode(429 | 502..=504) | Error::Timeout(_) => true,
        Error::Io(_) => is_slow,
        _ => false,
    }
}

fn reserve(earliest: Instant, end: Instant, stop: &AtomicBool) -> Result<Duration, String> {
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(tr!("Search stopped.").into());
        }
        {
            let mut last = LAST.lock().unwrap();
            let now = Instant::now();
            let start = last.map_or(earliest, |t| earliest.max(t + Duration::from_millis(1050)));
            if now.max(start) >= end {
                return Err(tr!("MusicBrainz did not respond in time. Try again later.").into());
            }
            if now >= start {
                *last = Some(now);
                return Ok(end - now);
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
}
