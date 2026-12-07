#![forbid(unsafe_code)]
//! earnest-db : base embarquee hybride Document + Graphe + FTS + Vecteurs.
//! Static probe witness (C14) : cargo clippy --all-targets -- -D warnings
//!
//! C2-P1 query: #![forbid(unsafe_code)]

pub mod db;
pub mod doc;
pub mod graph;
pub mod search;
pub mod server;
pub mod value;

pub use db::{DbError, EarnestDb, TableHandle};
pub use doc::{DocError, Document, Filter, Query};
pub use graph::Edge;
pub use search::{FtsHit, VecHit};
pub use value::{obj, RecordId, Value, ValueError};