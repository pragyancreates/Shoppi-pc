# Adopt Rune and SQLCipher for Windows and Linux

Use Rune for the native desktop UI and bundled SQLCipher for local company
books. Both passed the keyboard billing and encrypted storage trials on
both targets. Supabase PostgreSQL remains the cloud store.

## Scope of approval

Implementation may proceed with synthetic companies. Rune is pre-release:
keep the tested revision and obtain explicit owner approval before changing
frameworks. No framework change was needed. If either trial fails on either
platform, block production implementation and real records until the failure
is resolved and both targets pass again. Always refuse to open books when
encryption is unavailable; never fall back to plaintext.

This decision does not authorize real records. Production key management,
recovery and release checks remain open.

## Evidence and replay

[Desktop CI 51558691293](https://github.com/pragyancreates/Shoppi-pc/actions/runs/51558691293)
tested `60539647b960d2e2d3cb5467a299908bba03f3b8` (same tree as `5bfe7eb`).
Web reference: `2533a26c11167bf1182f448e7d65c46a3e982e55`.
Use [Desktop CI](../../.github/workflows/desktop.yml) on a branch at the
tested revision with its committed lockfile:

- Rune 0.0.1 at `fe9b5cfd5409a32d66958d3ecad4645197ae2c75`.
- rusqlite 0.37.0, libsqlite3-sys 0.35.0, SQLCipher 4.6.1,
  openssl-src `300.6.1+3.6.3`. Windows uses Strawberry Perl for OpenSSL.
- PostgreSQL 17 temporary tables and [synthetic shop](../../tests/shop.json).
  The runner images and toolchains can change. Compare `environment.txt`,
  PNGs and trees in `startup-<OS>-<SHA>` and the job logs.

| Expected result | Windows x64 | Linux x64 |
| --- | --- | --- |
| [Native startup](../rune-startup.md), visible window, PNG and element tree | Passed, Win32 | Passed, X11 under Xvfb |
| [200-line keyboard draft](../rune-billing.md): Zone B, Escape restores focus, line 21 ₹354, `नकद ₹472` at 1× and 2× | Passed | Passed with Noto fonts |
| [Packaged books](../../tests/books.py): invoice 81492 survives restart; wrong key exits 21; plain control exits 20 without creating a file; no marker in scanned files | Passed | Passed |
| [Transfer](../../tests/transfer.py): preserve UUIDs, company links, ordered JSON, nulls, decimals, dates and instants; ₹236 less ₹36 leaves ₹200 due, ₹300 with opening debt | Passed | Passed |
| Process termination before commit leaves no pair; after commit the linked pair and balances survive restart and independent encrypted restore | Passed | Passed |
| Native IME candidate selection, system clipboard, screen-reader speech, physical scaling and printer output | Pending, including NVDA | Pending, including Orca |

Linux initially lacked Devanagari glyphs. Keep suitable fallback fonts
available on target systems. The draft replay stops before posting; visual
parity and full web schema coverage remain open. The storage checks cover
DELETE journals and in-memory temporary tables. WAL, OS swap and physical
power loss remain unverified on both platforms.
