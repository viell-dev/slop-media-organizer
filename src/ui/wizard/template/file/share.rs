//! One tag wizard template, with its tabs and their entries in order.

use media_organizer::{tags::Custom, tr};
use serde::{Deserialize, Serialize};

use super::{Entry, HashSet, Tab, TabTitle, Template, Templates};
use crate::ui::template_file::Kind;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    tabs: Vec<Page>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    title: String,
    /// Whether the user typed this title, although it is also that of a tab that comes with the app.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    typed: bool,
    tags: Vec<String>,
}

impl Templates {
    pub(in crate::ui::wizard) fn export(&self, custom: &Custom) -> Result<String, String> {
        let tabs = &self.chosen().tabs;
        let entries = tabs.iter().flat_map(|tab| &tab.entries);
        let fields = entries.filter_map(|entry| match entry {
            Entry::Tag(field) => Some(*field),
            Entry::OtherCustom => None,
        });
        let pages = tabs.iter().map(|tab| {
            let (title, typed) = tab.title.stored();
            let keys = tab.entries.iter().map(|entry| entry.key().into_owned());
            Page {
                title: title.to_owned(),
                typed,
                tags: keys.collect(),
            }
        });
        Kind::Wizard.write(
            self.stored_name(),
            Layout {
                tabs: pages.collect(),
            },
            fields,
            custom,
        )
    }

    pub(in crate::ui::wizard) fn import(
        &mut self,
        data: &str,
        custom: &Custom,
    ) -> Result<Option<String>, String> {
        let (mut name, layout, mut names) = Kind::Wizard.read::<Layout>(data, custom)?;
        let mut tabs = Vec::new();
        let mut placed = HashSet::new();
        for page in layout.tabs {
            if page.title.trim().is_empty() || page.title.chars().any(char::is_control) {
                return Err(tr!("Each tab needs a valid name.").into());
            }
            let mut entries = Vec::new();
            for key in page.tags {
                let mut entry =
                    Entry::from_key(&key).ok_or_else(|| tr!("The template has an unknown tag."))?;
                if let Entry::Tag(field) = &mut entry
                    && !names.resolve(field)?
                {
                    continue;
                }
                if !placed.insert(entry) {
                    return Err(tr!("A tag occurs more than once in the template.").into());
                }
                entries.push(entry);
            }
            tabs.push(Tab {
                title: TabTitle::read(&page.title, page.typed),
                entries,
            });
        }
        if placed.is_empty() {
            return Err(names.empty(tr!("The template has no usable tags.")));
        }
        if self.is_taken(&name) {
            name = self.numbered(&name);
        }
        self.save(&name, Template { tabs }, false)?;
        Ok(names.warning())
    }
}
