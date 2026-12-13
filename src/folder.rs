//! Audio files of a folder: finding them, reading them in the background, and showing them as
//! grid records.
//!
//! [`scan`] lists the files, [`Records`] shows one row per file, and [`load`] reads their tags on
//! worker threads so the caller can fill in the rows as results arrive.

mod load;
mod records;
pub mod rename;
mod scan;

pub(crate) use records::forbidden;

pub use self::{
    load::{Loaded, Loading, load},
    records::{COLUMNS, Column, Progress, Records, SEPARATOR, cell_values},
    scan::{EXTENSIONS, Scan, scan},
};

#[cfg(test)]
mod tests;
