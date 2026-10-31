//! titanium-lint: the design-system lints Blackbird and Apex share.
//!
//! Two jobs, one binary (see docs/titanium.md, "Lints"):
//! - `gen-clippy` writes every tier's clippy.toml from the kit's tier sources and the app's titanium-lint.toml.
//! - `lint` runs the syn rules clippy can't express (copy, render, escape hatches, component docs).
//!
//! An app can run the binary, or depend on this crate from its xtask and call [`run`].

pub mod config;
pub mod docs;
pub mod finding;
pub mod gen_clippy;
pub mod rules;
pub mod workspace;

mod cli;

pub use cli::run;
