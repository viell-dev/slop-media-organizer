//! Only the chosen release needs a cover. Keep the last one while going Back and Next,
//! including a download still in progress. A late reply cannot reach another release.

use std::{cell::OnceCell, rc::Rc, sync::Arc};

use gtk::{gio, glib};
use media_organizer::{
    folder::{
        Records,
        pictures::{self, Chosen, Found, Front},
    },
    grid::Grid,
    tags::pictures::Picture,
    tr,
};

use super::Window;
use crate::ui::picture::{self, Preview};

pub(super) struct Cover {
    id: String,
    live: Arc<()>,
    pub result: OnceCell<Result<Loaded, String>>,
}

pub(super) struct Loaded {
    picture: Picture,
    pub preview: Preview,
    chosen: Chosen,
    found: Vec<Result<Found, &'static str>>,
}

impl Loaded {
    pub fn plan(&self, grid: &Grid) -> Front {
        Front::new(grid, self.chosen.clone(), self.found.clone(), &self.picture)
    }

    pub fn facts(&self) -> String {
        self.picture.facts(Some(self.preview.size())).join(" · ")
    }
}

impl Window {
    pub(super) fn cover(self: &Rc<Self>, id: &str) -> Option<Rc<Cover>> {
        if let Some(last) = self.cover.borrow().as_ref().filter(|last| last.id == id) {
            return Some(last.clone());
        }
        let grid = self.cells.grid();
        let rows: Vec<_> = self
            .selection
            .files
            .iter()
            .map(|file| file.record)
            .collect();
        let chosen = Chosen::new(&grid, &rows).ok()?;
        let records = grid.source::<Records>()?;
        let paths: Vec<_> = chosen
            .files
            .iter()
            .map(|&file| records.path(file))
            .collect();
        let cover = Rc::new(Cover {
            id: id.to_owned(),
            live: Arc::new(()),
            result: OnceCell::new(),
        });
        self.cover.replace(Some(cover.clone()));
        let live = Arc::downgrade(&cover.live);
        let id = cover.id.clone();
        let client = self.client.clone();
        let load = move || {
            let (picture, preview) = picture::added(client.front(&id))?;
            let mut found = Vec::new();
            for path in paths {
                if live.strong_count() == 0 {
                    return Err(tr!("Stopped.").into());
                }
                found.push(pictures::read(&path, |_, _| {}));
            }
            Ok(Loaded {
                picture,
                preview,
                chosen,
                found,
            })
        };
        let window = Rc::downgrade(self);
        let current = Rc::downgrade(&cover);
        glib::spawn_future_local(async move {
            let answer = gio::spawn_blocking(load).await;
            if let (Some(window), Some(current)) = (window.upgrade(), current.upgrade()) {
                let _ = current
                    .result
                    .set(answer.unwrap_or_else(|_| Err(tr!("Could not read the cover.").into())));
                if let Some(compare) = window.compare.borrow().as_ref() {
                    compare.refresh();
                }
            }
        });
        Some(cover)
    }
}
