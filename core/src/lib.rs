//! Markdown model behind the Mrkdwn editor. The file's own text is the single
//! source of truth: parsing finds rows and formatting in it, edits change it.
pub mod buffer;
pub mod copy;
pub mod inline;
pub mod rows;

pub use buffer::Buffer;
pub use inline::{Inline, Style};
pub use rows::{Align, Doc, GroupKind, Kind, Marker, Row};
pub mod store;
