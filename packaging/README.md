# Hosted package and transfer rehearsal

This branch targets disposable companies under the local desktop baseline decision (ADR 0001).
An artifact named test-only contains an installer or AppImage with a
temporary identity. Do not distribute it to shops. The hosted run creates
two package revisions around the same optimized binary to isolate packaging
behavior. This does not demonstrate compatibility with an older released app.

## Packages

Use the release suite on GitHub-hosted Windows and Ubuntu x64. Preserve
startup and documents artifacts with the corresponding SHA. Check the job
log for the exact runner image, desktop libraries and signature checks.

* Windows uses the per-user Inno Setup installer under LocalAppData Programs.
  CI installs into a disposable directory and verifies the executable hash.
  Only the disposable runner trusts the temporary certificate during signature
  verification. The certificate does not establish a production publisher.
* Linux packages the optimized executable in an AppDir with desktop metadata
  and a pinned [type 2 runtime](https://github.com/AppImage/type2-runtime/releases/tag/20251108).
  Make the downloaded AppImage executable. Run it with
  `--appimage-extract-and-run` without FUSE, or use `--appimage-extract`
  and launch `squashfs-root/AppRun`. The latter route does not retain an
  AppImage path for automatic replacement. The host must provide the shared
  libraries listed by the build's ldd step, X11 or compatible display,
  graphics drivers, fonts including Devanagari, and curl for online features.
  The full replay uses Xvfb. A separate Weston smoke test checks native Wayland startup and session lock.
* Company storage is outside the package under the user data directory.
  Save independent encrypted backups and recovery keys separately.
  The offline lifecycle replay reopens North and South and exercises two
  additional synthetic stores with distinct invoice amounts and recovery keys.
  Virtual output only. No job selects a physical queue.

## Update protocol

The build takes a base64 raw Ed25519 public key in `SHOPPI_UPDATE_KEY`.
A build without a verification key does not check for updates. The hosted
release build pins a disposable public key and discards the private key after
signing. Real distribution needs a stable publisher key and signing service.
No release is published by this workflow.

On startup and retry the client requests only the platform notice from
the project's GitHub Releases latest download path. Metadata contains the
platform, three-component version, byte length and lowercase SHA-256 separated
by single spaces, followed by a space and the base64 signature of those
four fields. The file is named windows-x64.txt or linux-x64.txt.
Only a signed, newer notice offers Install and Later. Later suppresses the
offer for this launch. Install fetches Shoppi-VERSION.exe or
Shoppi-VERSION.AppImage under tag vVERSION and validates length and digest
before handing off to Inno Setup or replacing a writable AppImage. The
previous AppImage is retained beside the replacement. Windows users should
keep the previous trusted installer for rollback. A failed download leaves
the running application in place. Offline authentication tests set
`SHOPPI_OFFLINE` to suppress the independent update poll.

## Trusted verification

Only a disposable Supabase host should load the staging migration today.
The private verifier runs outside the desktop, with a separate host database
connection. The environment used by the desktop receives an anonymous key
and the authenticated user's own access token. Never provision a service
key in a desktop binary. On a trusted host, sql/reconcile.py accepts a
psycopg connection, the verifier executable built with the verifier feature
and the transfer UUID. The worker passes the manifest and ordered stream
over stdin and records the verified projections inside the private schema.
Keep the worker input, output and databases out of logs and artifacts.

The owner stages, reviews again when verification is complete and explicitly
activates. Activation rechecks ownership, users, destination, hashes and
the locked review in one transaction. A lost response leaves a durable
local write lock. Sign into the same cloud company, choose Review upgrade
for the same local company and authenticate as its owner. The server either
confirms acceptance or marks an uncommitted attempt rejected before the
desktop permits local writes. Accepted archives remain encrypted. Never
restore the pre-cutover backup as a second trading copy.

The default publisher refuses activation. The adapter in tests/cloud_publish.sql
is exclusively for the synthetic subset in tests/cloud_company.sql.
The private report retains the source groups. The subset exposes selected
projections through website tables. It cannot stand in for the complete
web schema and trigger review in the local business contract. Full production mapping,
trusted deployment, live sign-in and real-world rollback remain release gates.
