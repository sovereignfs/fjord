## Encrypted

Every entry is encrypted with `age` to **one key**, the `recipient` in
`fjord.json`. Entries are named by their ids inside the day folders, so the time
and everything else about an entry stays inside it. **Folder names are never
encrypted**: anyone who can read the repository sees which days have entries.
**This README is not encrypted either.**

Only the identity (secret key) that goes with the recipient opens the entries,
and **nothing can recover them without it**. Keep a copy somewhere outside this
repository, and never commit it here. Each encrypted file holds a tar archive of
one file, so this recovers an entry under its real name:

```bash
age -d -i identity.txt 2026-11-27/FILE.age | tar -x
```

`.gitignore` keeps decrypted copies out of commits. Do not remove its lines.
