# Rune keyboard billing proof (05)

Website reference: `2533a26c11167bf1182f448e7d65c46a3e982e55`. The web
checkout had no committed, staged or unstaged differences. Untracked
tooling and a sync migration are outside this interaction. Use the pinned
Rune revision and hosted environments described in [startup](rune-startup.md).
The billing window replaces the startup label at 900 × 600 logical pixels.

## Replay

Use the two buyers and ₹118 Test Pack from [the synthetic shop](../tests/shop.json).
This exercise deliberately uses Zone B and repeats the product across
200 initially empty quantity cells. It ends at draft review. Stock, tax,
payment posting, persistence and website visual parity are outside this proof.

1. Tab to buyer search, type `Test`, paste ` Buyer`, then Down and Enter.
   Expect Test Buyer · Zone B. Enter `1` and press Page Down to reach line 21.
2. Paste `2`, press Enter and expect item details over the ₹236 line.
   Escape should discard item edits and return to the same quantity.
   Backspace and type `3`. Expect ₹354 on line 21 and ₹472 total.
3. F8 moves to the payment note. Compose `नकद`, paste ` ₹472`, then Enter.
   Expect the note, buyer and “Draft ready · ₹472” together.

Desktop CI runs the release executable through Rune input scripts and
captures trees and PNGs in `startup-<OS>-<SHA>`. Compare `ready-1` and
`ready-2` for clipping, glyphs and scroll position. CI checks the final
values and doubled image dimensions. The Rust test checks accessible names
in Rune's accessibility tree. Record platform outcomes and run links in
the local ticket.

The Linux runner needs `fonts-noto-core` for Devanagari fallback. An
unprovisioned runner displayed missing glyphs despite a correct tree.
Check font availability separately when packaging for Linux.

Native IME candidate selection, OS clipboard integration, spoken output
with NVDA/Orca and physical display scaling require separate confirmation.
Use only a trusted matching artifact with synthetic inputs. See the
[framework decision](adr/0001-desktop-baseline.md) for the scope of approval.
