## Encrypted

Every file here is encrypted with `age` to **one key**, the `recipient` in
`fjord.json`, except `fjord.json`, `.gitattributes`, `.gitignore` and **this
README, which anyone who can read the repository can read**.

Only the identity (secret key) that goes with the recipient opens the files, and
**nothing can recover them without it**. Keep a copy somewhere outside this
repository, and never commit it here.

To recover a file without Fjord:

```bash
age -d -i identity.txt path/to/report.md.age > report.md   # a file named as itself
age -d -i identity.txt path/to/FILE.age | tar -x            # a file named by its id
```

Anyone who can read the repository still sees folder names, file names unless
files are named by id, how many files there are and their sizes, and when each
changed.

`.gitignore` keeps decrypted copies out of commits: it ignores everything but
encrypted files and the four above. Do not remove its lines.

