//! File names of one drive in memory: scanning, searching, keeping up with changes and saving.
//! Plain Rust without Windows calls apart from the standard library.

#![forbid(unsafe_code)]

mod exclude;
mod index;
mod query;
mod scan;

pub use exclude::Exclusions;
pub use index::Index;
pub use query::{FileQuery, Hit};
pub use scan::{Progress, Speed, refresh, scan};
