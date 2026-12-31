//! ID3v2 items and utilities
//!
//! ## Important notes
//!
//! See:
//!
//! * [`Id3v2Tag`]
//! * [`Frame`]

pub mod error;
mod frame;
pub(crate) mod header;
mod items;
pub(crate) mod read;
mod restrictions;
pub(crate) mod tag;
pub mod util;
pub(crate) mod write;

// Exports

pub use header::{Id3v2TagFlags, Id3v2Version};
pub use util::upgrade::{
	hour_and_minute, month_and_day, upgrade_v2, upgrade_v2_picture, upgrade_v3,
};

pub use tag::Id3v2Tag;

pub use items::*;

pub use frame::content::invalid_encoding;
pub use frame::header::{FrameHeader, FrameId};
pub use frame::list::FrameList;
#[cfg(feature = "id3v2_compression_support")]
pub use frame::read::decompress;
pub use frame::{Frame, FrameFlags};

pub use restrictions::{
	ImageSizeRestrictions, TagRestrictions, TagSizeRestrictions, TextSizeRestrictions,
};
