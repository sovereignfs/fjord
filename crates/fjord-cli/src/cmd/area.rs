// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a checkout is of: a version 1 vault, or a version 2 repository as a whole. The checkout's rules (spec §6.6,
//! Appendix A.6) are the same for both, so [`crate::cmd::checkout`] is written once, against this.

use crate::cli::{ExitCode, GlobalArgs};
use crate::cmd::{load_identities, Sealer};
use anyhow::{Context, Result};
use fjord_core::crypto::{self, Identities, Recipients};
use fjord_core::listing::{REPOSITORY_MACHINERY, ROOT_README};
use fjord_core::repository::Repository;
use fjord_core::store::Layout;
use fjord_core::vault::{Content, Vault};
use std::path::Path;

#[derive(Debug)]
pub enum Area {
    Vault(Box<Vault>),
    Repository(Box<Repository>),
}

/// How the documents of an [`Area`] are encrypted.
#[derive(Debug)]
pub enum Seal {
    Vault(Layout, Recipients),
    Repository(Sealer),
}

impl Seal {
    /// The payload holding `plaintext`, named `name` (which a tar container carries).
    pub fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
        match self {
            Seal::Vault(layout, recipients) => layout
                .store(name, plaintext, Some(recipients))
                .with_context(|| format!("could not encrypt {name}")),
            Seal::Repository(sealer) => sealer.seal(name, plaintext),
        }
    }
}

impl Area {
    pub fn vault(vault: Vault) -> Self {
        Area::Vault(Box::new(vault))
    }

    /// The directory from the repository's root: a vault's, or `""` for the repository. A checkout is recorded by it.
    pub fn directory(&self) -> &str {
        match self {
            Area::Vault(vault) => &vault.directory,
            Area::Repository(_) => "",
        }
    }

    /// Where its files are.
    pub fn path(&self) -> &Path {
        match self {
            Area::Vault(vault) => &vault.path,
            Area::Repository(repository) => repository.root(),
        }
    }

    /// How a sentence names it: "the Private vault", or "the repository".
    pub fn name(&self) -> String {
        match self {
            Area::Vault(vault) => format!("the {} vault", vault.directory),
            Area::Repository(_) => "the repository".to_string(),
        }
    }

    /// How a list names it: the vault's directory, or "the repository".
    pub fn label(&self) -> &str {
        match self {
            Area::Vault(vault) => &vault.directory,
            Area::Repository(_) => "the repository",
        }
    }

    /// What names it on the command line: `fjord decrypt Private`, `fjord decrypt .`.
    pub fn argument(&self) -> &str {
        match self {
            Area::Vault(vault) => &vault.directory,
            Area::Repository(_) => ".",
        }
    }

    pub fn layout(&self) -> Layout {
        match self {
            Area::Vault(vault) => Layout::of_vault(vault),
            Area::Repository(repository) => repository.layout().clone(),
        }
    }

    pub fn is_encrypted(&self) -> bool {
        self.layout().is_encrypted()
    }

    /// Its files, those the format keeps for itself left out. Paths are from [`Area::path`].
    pub fn contents(&self) -> Result<Vec<Content>> {
        match self {
            Area::Vault(vault) => vault
                .contents()
                .with_context(|| format!("could not read the {} vault", vault.directory)),
            Area::Repository(repository) => repository
                .contents()
                .context("could not read the repository"),
        }
    }

    /// The names of the files the format keeps for itself, which no document may be decrypted over.
    pub fn machinery(&self) -> Vec<String> {
        match self {
            Area::Vault(vault) => vault.machinery(),
            Area::Repository(_) => REPOSITORY_MACHINERY
                .iter()
                .chain([&ROOT_README])
                .map(|name| name.to_string())
                .collect(),
        }
    }

    /// The identities to read it with and the way to write it, loaded once (an identity on stdin can be read only once),
    /// or the refusal. What cannot be written back to is not worth decrypting, so both are asked for before anything is.
    pub fn keys(
        &self,
        global: &GlobalArgs,
        loaded: Option<Identities>,
    ) -> Result<std::result::Result<(Identities, Seal), ExitCode>> {
        let identities = |loaded: Option<Identities>| match loaded {
            Some(identities) => Ok(identities),
            None => load_identities(global),
        };
        match self {
            Area::Vault(vault) => {
                let recipients = recipients_of(vault)?;
                let seal = Seal::Vault(self.layout(), recipients);
                Ok(Ok((identities(loaded)?, seal)))
            }
            Area::Repository(repository) => {
                let identities = identities(loaded)?;
                Ok(Sealer::of(repository, Some(&identities))
                    .map(|sealer| (identities, Seal::Repository(sealer))))
            }
        }
    }
}

fn recipients_of(vault: &Vault) -> Result<Recipients> {
    let recipients = crypto::parse_recipients(
        &vault
            .read_recipients()
            .context("could not read the recipients file")?,
    )
    .with_context(|| {
        format!(
            "the {} vault's recipients file is not usable",
            vault.directory
        )
    })?;
    if recipients.is_empty() {
        anyhow::bail!(
            "the {} vault has no recipients, so nothing could be written back to it. \
             Add one with `fjord key add`",
            vault.directory
        );
    }
    Ok(recipients)
}
