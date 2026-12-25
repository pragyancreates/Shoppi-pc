# Independent local backups

Web reference: `2533a26c11167bf1182f448e7d65c46a3e982e55`. This is a
desktop storage operation. The packaged probe uses synthetic company 10
and the two-unit, 23,600 paise sale from [transaction safety](transaction-safety.md).

`Session::backup` requires the selected company's owner session and current
owner login. Save to a new filename on a filesystem supporting hard links.
Keep the owner name, password at backup time and company number separately.
Changing the live password cannot revoke an existing offline copy.

The export reads one SQLite transaction. Only the books cross into the new
SQLCipher file. Format 1 uses SQLCipher 4 defaults, a domain-prefixed owner
passphrase, authenticated pages, schema version 2 and an encrypted company
and owner manifest. The independent reader checks credentials, versions,
integrity and foreign keys before returning invoice totals. No slot database,
recovery key or live database key is required. Restore and balance validation
belong to ticket 16.

The writer closes, independently verifies and syncs the staged file before
creating the final link. A crash may leave an encrypted `.partial` file.
If directory sync fails after publication, check the destination before
retrying with a new name. Filesystems without hard links fail closed.

Hosted checks: read after deleting the installation, reject staff, wrong
company and corruption, omit a pending sale, force SQLite allocation failure,
exit before publication and refuse an existing name. Reopen both the live
sale and the previous copy after each failure. Physical power loss, drive
exhaustion and removable media remain untested on Windows and Linux.
