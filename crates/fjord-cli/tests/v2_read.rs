// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord ls`, `grep` and `status` in a version 2 repository: one `fjord.json` and no vaults.

mod common;

use common::*;
use fjord_core::scaffold::v2;

fn listed(json: &str) -> Vec<(String, String, bool)> {
    let rows: Vec<serde_json::Value> = serde_json::from_str(json).expect("json");
    rows.iter()
        .map(|row| {
            (
                row["path"].as_str().expect("path").to_string(),
                row["kind"].as_str().expect("kind").to_string(),
                row["encrypted"].as_bool().expect("encrypted"),
            )
        })
        .collect()
}

fn row(path: &str, kind: &str, encrypted: bool) -> (String, String, bool) {
    (path.to_string(), kind.to_string(), encrypted)
}

#[test]
fn a_plaintext_repository_is_listed_and_searched() {
    let person = person();
    let root = person.plaintext("drive");
    write(
        &root,
        "work/plan.md",
        document("Plan", "a needle here\n").as_bytes(),
    );
    write(&root, "work/budget.csv", b"needle,1\n");

    assert_eq!(
        listed(&person.ok(&root, &["--json", "ls", "work"])),
        [
            row("work/budget.csv", "file", false),
            row("work/plan.md", "doc", false),
        ]
    );
    // At the root without -R, a folder is one line.
    let top = listed(&person.ok(&root, &["--json", "ls"]));
    assert!(top.contains(&row("work", "directory", false)), "{top:?}");
    assert!(
        !top.iter().any(|(path, ..)| path == "fjord.json"),
        "{top:?}"
    );
    // A file named by itself is listed as itself.
    assert_eq!(
        listed(&person.ok(&root, &["--json", "ls", "work/plan.md"])),
        [row("work/plan.md", "doc", false)]
    );

    let found = person.ok(&root, &["grep", "needle"]);
    assert!(found.contains("work/plan.md:"), "{found}");
    assert!(found.contains("work/budget.csv:1:needle,1"), "{found}");
}

#[test]
fn a_site_is_listed_and_searched_by_its_content() {
    let person = person();
    let root = person.repository(
        "site",
        v2::NewKind::Site(fjord_core::scaffold::SiteEngine::Astro),
    );
    write(&root, "notes.md", b"a needle outside the content\n");

    let all = listed(&person.ok(&root, &["--json", "ls", "-R"]));
    assert_eq!(all, [row("content/posts/welcome.md", "doc", false)]);
    assert_eq!(person.ok(&root, &["grep", "needle"]), "");
}

#[test]
fn an_encrypted_repository_is_read_with_the_identity() {
    let person = person();
    let root = person.encrypted("private");
    let plan = document("Plan", "a needle here\n");
    person.seal(&root, "work/plan.md", plan.as_bytes());
    write(&root, "stray.md", b"a needle in the clear\n");

    let all = listed(&person.ok(&root, &["--json", "ls", "-R"]));
    assert_eq!(
        all,
        [
            row("stray.md", "file", false),
            row("work/plan.md", "doc", true),
        ]
    );

    let output = person.run(&root, &["grep", "needle"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let found = out(&output);
    assert!(found.starts_with("work/plan.md:"), "{found}");
    // A file in the clear is no document of an encrypted repository: it is not searched, and that is said.
    assert!(!found.contains("stray.md"), "{found}");
    assert!(
        err(&output).contains("stray.md (in the clear: E201)"),
        "{}",
        err(&output)
    );
}

#[test]
fn an_encrypted_repository_without_an_identity_lists_names_only() {
    let person = person();
    let root = person.encrypted("private");
    person.seal(&root, "plan.md", document("Plan", "needle\n").as_bytes());
    let nobody = common::person();
    std::fs::remove_file(nobody.identity()).expect("remove");

    assert_eq!(
        listed(&nobody.ok(&root, &["--json", "ls", "-R"])),
        [row("plan.md", "file", true)]
    );
    let output = nobody.run(&root, &["grep", "needle"]);
    assert_eq!(out(&output), "");
    assert!(err(&output).contains("the repository"), "{}", err(&output));
}

#[test]
fn status_sums_up_the_repository() {
    let person = person();
    let root = person.encrypted("private");
    person.seal(&root, "plan.md", b"x\n");

    let said = person.ok(&root, &["status"]);
    assert!(said.contains("repository  encrypted · 1 file"), "{said}");
    assert!(said.contains("the repository conforms"), "{said}");

    let report: serde_json::Value =
        serde_json::from_str(&person.ok(&root, &["--json", "status"])).expect("json");
    assert_eq!(report["repository"]["encrypted"], true);
    assert_eq!(report["repository"]["files"], 1);
    assert_eq!(report["vaults"], serde_json::json!([]));

    let site = person.repository(
        "site",
        v2::NewKind::Site(fjord_core::scaffold::SiteEngine::Jekyll),
    );
    let said = person.ok(&site, &["status"]);
    assert!(
        said.contains("plaintext · 1 doc · 0 files · content in content"),
        "{said}"
    );
}
