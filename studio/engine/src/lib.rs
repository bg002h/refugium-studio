//! The Studio operation engine. Every edit Studio can make is a function here;
//! the Studio window and the `mr-studio` command line only call it.
//!
//! The source is the state: an operation rewrites the project's `.slint` (or
//! Rust text) source, checks that the result compiles, writes it, and records
//! the bytes before and after so that undo is exact.

pub mod art;
pub mod build;
pub mod check;
mod constructs;
pub mod copy;
pub mod drawn;
pub mod export;
pub mod flags;
pub mod handover;

pub mod hand;
pub mod journal;
pub mod live;
pub mod look;
pub mod made;
pub mod may;
pub mod ops;
pub mod overrides;
pub mod own;
pub mod page;
pub mod project;
pub mod projects;
mod promotion;
pub mod reach;
pub mod reasons;
pub mod rust_text;
pub mod screens;
pub mod secrets;
pub mod seen;
pub mod shots;
pub mod slint_tree;
pub mod texts;
mod unseen;
pub mod variants;
pub mod versions;
pub mod who;
pub mod wishes;
pub mod yours;
pub mod zones;

pub use project::{Project, Result, StudioError, err};
