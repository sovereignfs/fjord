// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Version 1 repositories, for the tests of the commands that still work in them: made with the library's version 1
//! planners, as `fjord init`, `fjord vault add` and `fjord key add` made them while the command-line tool did.

use std::path::Path;

use fjord_core::scaffold::{self, KindChoice, KindSettings, SiteEngine, VaultSetup};
use fjord_core::scalar;

/// A drive, `Public` and `Private`, with `Private` encrypted and no recipient yet, committed.
pub fn drive(root: &Path) {
    repository(
        root,
        KindChoice::Drive {
            encrypt_private: true,
        },
    );
}

/// A drive whose vaults are both plaintext, committed.
pub fn plaintext_drive(root: &Path) {
    repository(
        root,
        KindChoice::Drive {
            encrypt_private: false,
        },
    );
}

/// A site, committed.
pub fn site(root: &Path, engine: SiteEngine) {
    repository(root, KindChoice::Ssg { engine });
}

fn repository(root: &Path, kind: KindChoice) {
    let name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let plan = scaffold::plan_kind(&KindSettings {
        name,
        generator: "fjord test".to_string(),
        kind,
    });
    scaffold::write(root, &plan).expect("write the repository");
    super::git(root, &["init", "-q", "-b", "main"]);
    super::commit_all(root, "Initial Fjord repository");
}

/// A line in a vault's recipients file.
pub fn add_recipient(root: &Path, vault: &str, recipient: &str) {
    let path = root.join(vault).join("recipients.txt");
    let mut text = std::fs::read_to_string(&path).expect("the recipients file");
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(recipient);
    text.push('\n');
    std::fs::write(path, text).expect("write the recipients file");
}

/// A vault added to a repository, its `fjord.json` and merge guard updated; not committed.
pub fn add_vault(root: &Path, name: &str, encrypted: bool, id_naming: bool, recipients: &[&str]) {
    let manifest = std::fs::read(root.join("fjord.json")).expect("fjord.json");
    let existing: Vec<String> = std::fs::read_dir(root)
        .expect("the repository")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    let gitattributes = std::fs::read_to_string(root.join(".gitattributes")).ok();
    let plan = scaffold::plan_vault(
        &VaultSetup {
            name: name.to_string(),
            encrypted,
            id_naming,
            recipients: recipients.iter().map(|key| key.to_string()).collect(),
        },
        &manifest,
        &existing,
        gitattributes.as_deref(),
        &scalar::new_ulid(),
        &scalar::now_rfc3339_utc(),
    )
    .expect("a vault plan");
    for file in &plan.files {
        let path = root.join(&file.path);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        std::fs::write(path, &file.contents).expect("write the vault");
    }
}
