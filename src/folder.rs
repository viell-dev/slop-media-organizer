//! Audio files of a folder: finding them, reading them in the background, and showing them as
//! grid records.
//!
//! [`scan`] lists the files, [`Records`] shows one row per file, and [`load`] reads their tags on
//! worker threads so the caller can fill in the rows as results arrive.

mod album;
pub mod bpm;
mod columns;
mod computed;
pub mod credits;
mod gain;
mod load;
pub mod lookup;
pub mod names;
mod new_list;
pub mod pictures;
mod records;
pub mod release;
mod scan;
pub mod splitting;
pub mod values;

pub use self::{
    album::Album,
    columns::{COLUMNS, Column, Columns},
    computed::{Computed, ComputedId},
    gain::{Calculated, Calculation, Measured},
    load::{Loaded, Loading, load},
    new_list::Effects,
    records::{
        Blocked, Changed, FileEdits, Opened, Planned, Progress, Records, SEPARATOR, SongPlan,
        Unavailable, clock, printable_string,
    },
    scan::{EXTENSIONS, Scan, is_media, scan, scan_until},
};

pub(crate) use self::{
    columns::column_title,
    load::load_fed,
    new_list::{ListPlan, plan_list},
    records::{duration, megabytes, printable, resolution, root_name},
    scan::{Errors, Media, file_key, is_trash, path_key, walk},
};

#[cfg(test)]
mod tests;
