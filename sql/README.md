# Cloud verification

Use only synthetic accounts on a disposable project. The desktop never provisions a platform operator, hosts a privileged Supabase key, or activates a transfer. The SQL files are review inputs for the disposable database. They are not applied to a shared project by the app or CI.

## Hosted replay

Run Desktop CI with the unit or full suite. The Linux test job starts a disposable Supabase CLI stack with Auth, PostgreSQL and PostgREST. The test harness seeds two active companies plus a suspended company, creates temporary users, installs [staging](staging.sql) and [company operations](company.sql), then calls the Rust client. The synthetic implementations in [cloud_company.sql](../tests/cloud_company.sql) stand in for web business functions missing from the desktop repository. They have simplified rules and grants. Never install the fixtures on a shared database.

For an isolated packaged trial, set SHOPPI_SUPABASE_PROJECT to the project reference and SHOPPI_SUPABASE_KEY to its publishable or legacy anon key. The client uses the system curl executable at /usr/bin/curl or C:\Windows\System32\curl.exe. Set SHOPPI_WEB_HOST to the companion website hostname without a protocol or path. Browser handoffs always use HTTPS and carry no app credentials. Google needs a linked identity, enabled provider and an approved loopback redirect on 127.0.0.1 with a random port and /auth/ followed by a single random path segment. The authorization window expires in three minutes. Closing the storage choice clears the session.

## Company writes

The company RPC uses invoker permissions, company membership and maintenance checks. The web service remains responsible for business validation and RLS. New writes require explicit review. Until the server confirms a mutation the PC retains a single submission UUID under the local Shoppi pending directory. The filename scopes it to the project, user and company. A fresh login resolves uncertainty by claiming the same key in PostgreSQL. A late request cannot post after a negative resolution.

An Admin can assign an unassigned verified account or remove a staff profile in a provisioned company. The platform owner and acting Admin are protected. Auth identities survive removal. Email changes require the hosted update_store_user_email function. Passwords and provider identities are never assigned by a transfer.

## Upgrade boundary

A platform administrator provisions the owner and empty company, including its pc_stage.destinations policy, format version 1 and capacity in bytes. A company Admin provisions the other users. Usernames and roles must match. Disabled and missing accounts block transfer. The owner compares IDs and counts, then confirms with local credentials. The desktop holds the company file lock during staging, verifies the encrypted safety copy under Shoppi/before-upgrade-<transfer>.shoppi, and sends numbered 64 KiB batches. Reopen the same company and repeat review to resume. A changed manifest cannot silently replace a prior staging session.

The portable stream uses UTF-8 JSON lines. A table header names the columns in order. Each data line is a positional array. Nulls and strings are literal. Integers use decimal strings under i, real values use their exact bit strings under f, and binary uses base64 under b. The manifest preserves source identity, destination, counts and SHA-256 hashes. No local key slots, recovery values, provider credentials or hardware scan state are part of this stream.

Staging does not grant cloud write authority over the original company. The local lock ends when the staging worker exits. A later activation must reacquire the lock and compare the live source with the staged version before switching authority. Tickets 93 and 94 cover reconciliation and activation. Only the cloud may accept writes after cutover.
