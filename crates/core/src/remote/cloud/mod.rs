//! Quiet's own hosted sync (docs/design/cloud-sync.md). A top-level folder
//! syncs with one library in the account; the library is content-addressed
//! objects ([`object`]) behind a head the service moves only by
//! compare-and-swap ([`api`]). [`QuietCloud`] is that library as a
//! [`SyncRemote`](super::SyncRemote), so [`engine::sync`](super::engine::sync)
//! merges and pushes exactly as it does with GitHub. [`FakeCloud`] is the
//! service in memory, for tests and for building on before it is deployed.
//!
//! The runtime and the interface meet at [`status::CloudStatus`]; conflicts
//! found here are kept as [`conflict`] records.

pub mod api;
mod client;
pub mod conflict;
mod fake;
pub mod object;
pub mod status;

pub use client::{QuietCloud, Session, now};
pub use fake::FakeCloud;
pub use object::Kind;

#[cfg(test)]
mod tests;
