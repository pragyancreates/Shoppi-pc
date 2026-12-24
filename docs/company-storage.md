# Company storage and exports

New synthetic companies get independent 32-byte OS random keys. The caller
receives the key in memory in the disposable probe only. Use `Store::setup`
for credential-backed synthetic books. The fixed upgrade and transfer fixtures are public test
inputs only.

Keep `books.db`, rollback journals and upgrade copies encrypted. Use memory
for SQLite temporary tables. Never send records, SQL, credentials, keys or
raw database errors to diagnostics. The synthetic transfer probe's explicit
`export` action may emit its test invoice and allocation to the comparison
harness. No other plaintext export is authorized here. A future user-requested
report must check company and permissions and identify its destination;
backups must remain encrypted.

Desktop CI runs `tests/books.py` with isolated data and temp directories.
It checks captured output and exercises two stores with swapped keys,
memory temp tables and live journals. The scan covers visible files at
those checkpoints. It cannot establish absence of transient deleted files,
OS paging, crash dumps or access by a compromised account.

## Offline staff access (synthetic use only)

`books.slots` is a separate local SQLite file. Names, owner flags, generation
flags, salts and nonces are visible. Keep it private and out of profiles and
exports. Each exact username has its own wrapping key derived by RustCrypto
Argon2id v19 (64 MiB, three passes, one lane, random 16-byte salt). RustCrypto
XChaCha20-Poly1305 authenticates the 32-byte company key with a fresh 24-byte
nonce and binds the format, company number, owner flag and username. This
allows offline verification; weak passwords expose the whole company to
offline guessing. Use distinct long passwords. No server can reset them.

Close sessions before changing access. Only the initial owner can enroll
or rotate. Changing a password rewraps one slot; an old copy of that slot
still works against the unchanged key. For removal or suspected disclosure,
rotate with the owner and every remaining staff member entering their own
current password. Missing or duplicate participants abort before rekeying.
The slots transaction stages both generations before SQLCipher rekeys the
books. After interruption, unlock tests the generations against the books;
the next authenticated mutation keeps the working generation. Verify removal
after any error: an uncommitted rekey leaves the previous roster active.
Preserve the entire closed directory for recovery, including any journals.
Never mix files from different snapshots.

Rotation cannot retract prior copies, upgrade snapshots, exports or knowledge
of a key. A key holder can read copied books outside application roles.
Anyone controlling the directory can replace or roll back files. The lock
coordinates cooperating credential sessions only. Memory wiping is partial;
the caller owns password buffers and SQLCipher may retain internal copies.

Before real records, verify on Windows that `%LOCALAPPDATA%\Shoppi` has
NTFS permissions restricted to the intended account and trusted system
administrators. On Linux use a private `$XDG_DATA_HOME/Shoppi` (default
`~/.local/share/Shoppi`), directories 0700, files 0600, umask 077. Test
denial from a second ordinary account on each OS. Use separate OS accounts,
screen locks and disk encryption. Per-user roots do not automatically share
books across accounts; a shared OS login gives staff the same filesystem
rights. Administrator/root access and compromised sessions remain trusted.
Independent security approval, account checks, recovery, crash testing and
login UI integration remain pending. Real records are not authorized.
