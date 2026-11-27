#!/usr/bin/env python3
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
"""Rebuilds tests/fixtures/v2/, the format version 2 conformance fixtures, with real age payloads.

    python3 scripts/make-v2-fixtures.py        (run from the repository's root)

Needs the reference `age` and `age-keygen`, and `ssh-keygen`. It deletes tests/fixtures/v2/ and writes it again. The keys are
made in a temporary directory and thrown away: `fjord verify` never decrypts, so nothing needs them, and the payloads and
recipients differ on every run. Review the difference before committing it.
"""
import io, json, os, shutil, subprocess, tarfile, tempfile

ROOT = 'tests/fixtures/v2'
SCRATCH = tempfile.mkdtemp(prefix='fjord-fixture-keys-')


def keypair(name):
    path = os.path.join(SCRATCH, name + '.agekey')
    subprocess.run(['age-keygen', '-o', path], check=True, capture_output=True)
    line = [l for l in open(path) if l.startswith('# public key:')][0]
    return line.split(':', 1)[1].strip()


def ssh_public_key():
    path = os.path.join(SCRATCH, 'ssh')
    subprocess.run(['ssh-keygen', '-q', '-t', 'ed25519', '-N', '', '-C', 'fixture', '-f', path], check=True)
    return open(path + '.pub').read().strip()


OWNER, OTHER, SSH = keypair('owner'), keypair('other'), ssh_public_key()

def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'wb') as f:
        f.write(text if isinstance(text, bytes) else text.encode())

def seal(path, plaintext, recipients=(OWNER,), armor=False):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    args = ['age'] + (['-a'] if armor else [])
    for r in recipients:
        args += ['-r', r]
    subprocess.run(args + ['-o', path], input=plaintext if isinstance(plaintext, bytes) else plaintext.encode(), check=True)

def tar_of(name, text):
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode='w', format=tarfile.USTAR_FORMAT) as tar:
        data = text.encode()
        info = tarfile.TarInfo(name)
        info.size, info.mtime, info.mode = len(data), 0, 0o644
        tar.addfile(info, io.BytesIO(data))
    return buffer.getvalue()

GITATTRIBUTES = '''# Text is stored with one line ending, and ciphertext is never diffed or merged (spec §9).
*           text=auto eol=lf
*.age       binary -diff -merge
'''
PLAIN_IGNORE = '''.fjord/local/
.DS_Store
'''
GUARD = '''# Everything is ignored but what an encrypted repository may hold in the clear, and the payloads (spec §6.5).
*
!*/
!*.age
!/fjord.json
!/.gitignore
!/.gitattributes
!/README.md
'''

def doc(ident, title, body='Body.\n', date=None):
    dated = f'date: {date}\n' if date else ''
    return f'---\nid: {ident}\ntitle: {title}\ncreated: 2026-11-27T09:34:00Z\n{dated}---\n\n# {title}\n\n{body}'

def manifest(name, **extra):
    base = {"fjord": 2, "id": "01jagc4k7pqw2xn8rvty5zb3md", "name": name, "createdAt": "2026-11-27T09:34:00Z"}
    base.update(extra)
    return json.dumps(base, indent=2) + '\n'

def encryption(naming='plain', container='none', armor=False, **change):
    e = {"tool": "age", "recipient": OWNER, "suffix": ".age", "container": container, "armor": armor, "fileNaming": naming}
    e.update(change)
    return {k: v for k, v in e.items() if v is not None}

shutil.rmtree(ROOT, ignore_errors=True)

# --- conforming ------------------------------------------------------------
c = ROOT + '/conforming'
# A plaintext drive: a README that is a file, Docs at depth, a file that is not Markdown.
d = c + '/drive'
write(d + '/fjord.json', manifest('Drive', generator='fjord 0.6.0', futureField={"kept": True}))
write(d + '/.gitattributes', GITATTRIBUTES)
write(d + '/.gitignore', PLAIN_IGNORE)
write(d + '/README.md', '# Drive\n\nA plaintext version 2 repository.\n')
write(d + '/Notes/welcome.md', doc('01jagc4k7pt8y3wqnmzv5xrb7h', 'Welcome'))
write(d + '/Notes/Deeper/idea.md', doc('01jagc4k7pr9tbm3ykwx6zq2hv', 'Idea', date='2026-11-27'))
write(d + '/Notes/plain.md', 'No frontmatter: a file, not a Doc.\n')
write(d + '/Notes/data.csv', 'a,b\n1,2\n')

# A journal, encrypted, files named by id inside day folders, payloads that are tar containers.
j = c + '/journal'
write(j + '/fjord.json', manifest('Journal', kind='journal', encryption=encryption('id', 'tar')))
write(j + '/.gitattributes', GITATTRIBUTES)
write(j + '/.gitignore', GUARD)
write(j + '/README.md', '# A journal\n\nReadable by anyone who can read this repository.\n')
for ident, day, name in [('01jagc4k7pt8y3wqnmzv5xrb7h', '2026-11-26', '21-10.md'), ('01jagc4k7pr9tbm3ykwx6zq2hv', '2026-11-27', '08-14.md')]:
    seal(f'{j}/{day}/{ident}.age', tar_of(name, doc(ident, day, date=day)))

# An encrypted drive with plain names, ASCII armor.
e = c + '/encrypted-drive'
write(e + '/fjord.json', manifest('Private', encryption=encryption(armor=True)))
write(e + '/.gitattributes', GITATTRIBUTES)
write(e + '/.gitignore', GUARD)
seal(e + '/Legal/contract.md.age', doc('01jagc4k7pt8y3wqnmzv5xrb7h', 'Contract'), armor=True)
seal(e + '/scan.pdf.age', b'%PDF-1.4 not really\n', armor=True)

# A site: content below the root, the engine's files outside it.
s = c + '/site'
write(s + '/fjord.json', manifest('Site', kind='ssg', ssg={"engine": "astro"}, content='src/content'))
write(s + '/.gitattributes', GITATTRIBUTES)
write(s + '/.gitignore', 'node_modules/\ndist/\n.fjord/local/\n')
write(s + '/README.md', '# Site\n')
write(s + '/package.json', '{ "name": "site", "private": true }\n')
write(s + '/astro.config.mjs', 'export default {};\n')
# A file outside the content is never a Doc, even one with an id.
write(s + '/src/layouts/about.md', doc('01jagc4k7pt8y3wqnmzv5xrb7h', 'Layout notes'))
write(s + '/src/content/posts/hello.md', doc('01jagc4k7pr9tbm3ykwx6zq2hv', 'Hello', date='2026-11-27T08:14:00+01:00'))

# --- broken: one defect each ----------------------------------------------
def plain(code, **extra):
    r = f'{ROOT}/broken/{code}'
    write(r + '/fjord.json', manifest('Fixture', **extra))
    write(r + '/.gitattributes', GITATTRIBUTES)
    write(r + '/Notes/welcome.md', doc('01jagc4k7pt8y3wqnmzv5xrb7h', 'Welcome'))
    return r

def sealed(code, enc=None, guard=True, payload=True, **extra):
    r = f'{ROOT}/broken/{code}'
    write(r + '/fjord.json', manifest('Fixture', encryption=enc if enc is not None else encryption(), **extra))
    write(r + '/.gitattributes', GITATTRIBUTES)
    if guard:
        write(r + '/.gitignore', GUARD)
    if payload:
        seal(r + '/Notes/note.md.age', 'A note.\n')
    return r

sealed('E104', enc=encryption(recipient=None))
sealed('E110', enc=encryption(armor='yes'))
sealed('E112', kind='ssg', ssg={"engine": "astro"})
plain('E113', content='elsewhere')
r = sealed('E201'); write(r + '/Notes/plain.md', 'In the clear.\n'); write(r + '/.gitignore', GUARD + '!/Notes/plain.md\n')
sealed('E203', enc=encryption(tool='pgp'))
sealed('E206', enc=encryption(recipient='passphrase'))
sealed('E208', guard=False)
sealed('E209', enc=encryption(recipient='age1nonsense'))
r = sealed('E301'); write(r + '/Notes/broken.md.age', 'not an age file\n')
r = sealed('E308'); seal(r + '/Notes/ssh-only.md.age', 'A note.\n', recipients=(SSH,))
r = plain('E302'); seal(r + '/Notes/stray.md.age', 'A note.\n')
r = sealed('E304', enc=encryption('id', 'tar'), payload=False); seal(r + '/Notes/note.age', tar_of('note.md', 'A note.\n'))
r = sealed('E305', enc=encryption('id', 'none'), payload=False); seal(r + '/Notes/01jagc4k7pt8y3wqnmzv5xrb7h.age', 'A note.\n')
plain('E307', encryption=True)
plain('E507', content='../elsewhere')
r = sealed('W607'); seal(r + '/Notes/shared.md.age', 'A note.\n', recipients=(OWNER, OTHER))

shutil.rmtree(SCRATCH)
