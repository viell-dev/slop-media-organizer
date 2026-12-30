//! One template per file. Only the names of the custom tags it uses travel with it.

mod chooser;

#[cfg(test)]
pub(super) use chooser::choose_next;
pub(super) use chooser::{buttons, export, import};

use std::collections::{BTreeMap, BTreeSet};

use media_organizer::{
    tags::{Custom, CustomId, Field},
    tr,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

const VERSION: u32 = 1;
const LIMIT: usize = 1024 * 1024;

fn too_large() -> &'static str {
    tr!("The template file is larger than 1 MB.")
}

fn invalid() -> &'static str {
    tr!("This is not a Media Organizer template file.")
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<T> {
    version: u32,
    kind: String,
    name: String,
    custom_tags: BTreeMap<u32, String>,
    template: T,
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Rename,
    Wizard,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::Rename => "rename",
            Self::Wizard => "wizard",
        }
    }

    pub(super) fn write(
        self,
        name: &str,
        template: impl Serialize,
        fields: impl Iterator<Item = Field>,
        custom: &Custom,
    ) -> Result<String, String> {
        let mut custom_tags = BTreeMap::new();
        for field in fields {
            if let Field::Custom(id) = field {
                let tag = custom.get(id).ok_or_else(|| {
                    tr!("The template uses a removed custom tag. Edit the template first.")
                })?;
                custom_tags.insert(id.0, tag.name.clone());
            }
        }
        let doc = Document {
            version: VERSION,
            kind: self.key().into(),
            name: name.into(),
            custom_tags,
            template,
        };
        let text = serde_json::to_string_pretty(&doc).map_err(|error| error.to_string())?;
        if text.len() > LIMIT {
            return Err(too_large().into());
        }
        Ok(text)
    }

    pub(super) fn read<T: DeserializeOwned>(
        self,
        text: &str,
        custom: &Custom,
    ) -> Result<(String, T, Tags), String> {
        // Check the header first, even if a newer build writes a different template.
        let json: serde_json::Value = serde_json::from_str(text).map_err(|_| invalid())?;
        let kind = json["kind"].as_str().ok_or_else(invalid)?;
        if kind != self.key() {
            return Err(match kind {
                // Translators: Rename Files is the name of a window.
                "rename" => tr!("This template is for Rename Files."),
                "wizard" => tr!("This template is for the tag wizard."),
                _ => invalid(),
            }
            .into());
        }
        match json["version"].as_u64().ok_or_else(invalid)? {
            version if version > u64::from(VERSION) => {
                return Err(tr!("This template needs a newer version of Media Organizer.").into());
            }
            0 => return Err(invalid().into()),
            _ => {}
        }
        if !json["template"].is_object() || has_nul(&json) {
            return Err(invalid().into());
        }
        let doc: Document<T> = serde_json::from_str(text)
            .map_err(|error| tr!("The template cannot be read. {error}", error))?;
        let name = doc.name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(tr!("The template needs a valid name.").to_owned());
        }
        let tags = Tags::new(doc.custom_tags, custom)?;
        Ok((name.into(), doc.template, tags))
    }
}

// GTK and the settings files use strings that end at the first zero byte.
fn has_nul(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::String(s) => s.contains('\0'),
        Value::Array(items) => items.iter().any(has_nul),
        Value::Object(map) => map
            .iter()
            .any(|(key, value)| key.contains('\0') || has_nul(value)),
        _ => false,
    }
}

/// A number in a template file can belong to a different tag on this computer.
pub(super) struct Tags {
    names: BTreeMap<u32, String>,
    matched: BTreeMap<u32, CustomId>,
    missing: BTreeSet<u32>,
}

impl Tags {
    fn new(names: BTreeMap<u32, String>, custom: &Custom) -> Result<Self, String> {
        let local: BTreeMap<_, _> = custom
            .iter()
            .map(|tag| (tag.name.to_lowercase(), tag.id))
            .collect();
        let mut matched = BTreeMap::new();
        for (id, name) in &names {
            if name.trim().is_empty() || name.chars().any(char::is_control) {
                return Err(tr!("The template has an invalid custom tag name.").into());
            }
            if let Some(local_id) = local.get(&name.to_lowercase()) {
                matched.insert(*id, *local_id);
            }
        }
        Ok(Self {
            names,
            matched,
            missing: BTreeSet::new(),
        })
    }

    /// A missing reference is a broken file, while a tag that this library does not have
    /// can be left out.
    pub(super) fn resolve(&mut self, field: &mut Field) -> Result<bool, String> {
        let Field::Custom(CustomId(id)) = *field else {
            return Ok(true);
        };
        if let Some(&local) = self.matched.get(&id) {
            *field = Field::Custom(local);
            return Ok(true);
        }
        if !self.names.contains_key(&id) {
            return Err(tr!("The file does not name a custom tag it uses.").into());
        }
        self.missing.insert(id);
        Ok(false)
    }

    fn missing(self) -> Option<String> {
        if self.missing.is_empty() {
            return None;
        }
        let names = self.missing.iter().map(|id| self.names[id].as_str());
        Some(names.collect::<Vec<_>>().join(", "))
    }

    pub(super) fn empty(self, message: &str) -> String {
        match self.missing() {
            Some(names) => tr!(
                // Translators: {message} is a whole sentence: why a template cannot be used.
                "{message} Missing custom tags: {names}.",
                message,
                names
            ),
            None => message.to_owned(),
        }
    }

    pub(super) fn warning(self) -> Option<String> {
        self.missing().map(|names| {
            tr!(
                // Translators: Parts of a template.
                "Parts that use these missing custom tags were left out: {names}.",
                names
            )
        })
    }
}
