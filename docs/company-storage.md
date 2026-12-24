# Company storage and exports

New synthetic companies get independent 32-byte OS random keys. The caller
receives the key in memory. The disposable probe discards it on exit. Do not
use this flow for real books: password slots, recovery and durable key custody
are pending. The fixed version-upgrade and transfer fixtures are public test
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
