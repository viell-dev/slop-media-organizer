//! Audio files of a folder: finding them, reading them in the background, and showing them as
//! grid records.
//!
//! [`scan`] lists the files, [`Records`] shows one row per file, and [`load`] reads their tags on
//! worker threads so the caller can fill in the rows as results arrive.

mod load;
pub mod names;
mod records;
mod scan;

pub use self::{
    load::{Loaded, Loading, load},
    records::{COLUMNS, Column, Columns, Progress, Records, SEPARATOR, cell_values},
    scan::{EXTENSIONS, Scan, scan, scan_until},
};

pub(crate) use self::{
    records::{duration, format_name, megabytes},
    scan::path_key,
};

#[cfg(test)]
mod tests;
