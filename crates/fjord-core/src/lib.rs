// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Fjord repository format.
//!
//! This crate implements the format described in `docs/specs/Fjord.spec.md`: manifests,
//! documents, path rules, `age` encryption, and the conformance checks that
//! back `fjord verify`.
//!
//! # Portability
//!
//! This crate is compiled into the CLI, the Tauri desktop app, the mobile
//! clients via FFI, and the web client via WASM. The WASM build is the
//! **pure subset**: without the default `native` feature there is no
//! filesystem, no `age`, no `tar`, and no clock or random source of its own
//! (see [`scalar::new_ulid_from`]). It therefore must never
//! depend on:
//!
//! - a subprocess — no `std::process::Command`, for anything, ever;
//! - a terminal — no printing, no colour, no progress reporting; return data
//!   and let the caller render it;
//! - git — that belongs to the binary.
//!
//! Filesystem access is confined to the few functions that genuinely need
//! it, so a virtual filesystem can be substituted for WASM later.
//!
//! # Invariants
//!
//! See `CLAUDE.md` for the full list. The two that shape most of this crate:
//! plaintext never enters an encrypted vault, and unknown fields survive a
//! round trip.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod adopt;
pub mod conformance;
pub mod diagnostics;
pub mod doc;
pub mod journal;
pub mod listing;
pub mod manifest;
pub mod merge;
pub mod migrate;
pub mod naming;
pub mod path;
pub mod scaffold;
pub mod scalar;
pub mod site;
pub mod tags;
pub mod yaml;

// What needs a real machine (a disk) is `native`; `age` and `tar` over bytes in memory are `crypto`, which the pure subset
// can take too (see this crate's `Cargo.toml`).
#[cfg(feature = "crypto")]
pub mod container;
#[cfg(feature = "crypto")]
pub mod crypto;
#[cfg(feature = "native")]
pub mod repair;
#[cfg(feature = "native")]
pub mod repository;
#[cfg(feature = "native")]
pub mod store;
#[cfg(feature = "native")]
pub mod vault;
#[cfg(feature = "native")]
pub mod verify;

/// The format version this library's version 1 writers stamp, and the newest the WebAssembly module writes.
///
/// The version 2 planners ([`scaffold::v2`], [`adopt::v2`]) and [`store::Writer`] stamp and write 2 on their own. The
/// command-line tool works in version 2 repositories with them, and takes [`verify::Report::read_only`] to mean a version
/// newer than [`NEWEST_READABLE_VERSION`]; `verify` itself sets it for any version above this one. A repository newer than a
/// client writes is read-only to it (spec §10.1, invariant 4). This rises to 2 when `init` and the module write version 2
/// (ROADMAP P24, P26).
pub const FORMAT_VERSION: u32 = 1;

/// The newest format version this build can **read** and check. A repository declaring more is
/// [`diagnostics::Code::UnsupportedVersion`].
pub const NEWEST_READABLE_VERSION: u32 = 2;

/// The repository manifest, at the root. Spec §3.
pub const REPOSITORY_MANIFEST: &str = "fjord.json";

/// The vault manifest. A directory is a vault if and only if it contains
/// one. Spec §2.1.
pub const VAULT_MANIFEST: &str = "fjord.vault.json";

/// Reserved for client machinery at the repository root. Its contents MUST
/// be ignored and preserved. Spec §2.2, §12.
pub const RESERVED_DIRECTORY: &str = ".fjord";

/// Files and directories reserved by the format. Spec §2.2.
pub const RESERVED_NAMES: &[&str] = &[REPOSITORY_MANIFEST, VAULT_MANIFEST, RESERVED_DIRECTORY];

/// Size above which a file earns [`diagnostics::Code::FileTooLarge`].
///
/// Advisory only. Fjord warns; it never refuses. Spec §1.1.
pub const LARGE_FILE_WARN_BYTES: u64 = 25 * 1024 * 1024;

/// Path length above which Windows checkout may fail. Spec §5.
pub const LONG_PATH_WARN_BYTES: usize = 240;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_build_reads_the_version_of_the_spec_and_writes_the_one_before_it() {
        // The spec is version 2; this library reads it, and its version 1 writers and the module write 1 (ROADMAP P24, P26).
        assert_eq!(NEWEST_READABLE_VERSION, 2);
        assert_eq!(FORMAT_VERSION, 1);
    }

    #[test]
    fn reserved_names_are_the_ones_the_spec_reserves() {
        assert!(RESERVED_NAMES.contains(&REPOSITORY_MANIFEST));
        assert!(RESERVED_NAMES.contains(&VAULT_MANIFEST));
        assert!(RESERVED_NAMES.contains(&RESERVED_DIRECTORY));
    }
}
