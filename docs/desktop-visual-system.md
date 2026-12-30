# Desktop visual system · Ticket 26

Web reference: `2533a26c11167bf1182f448e7d65c46a3e982e55`, unchanged from
the [audit](website-reference.md). No staged or unstaged tracked web changes.
Only committed assets and styles were used. The reference is source-based;
there is no approved screenshot baseline for the native storage screens.

## Reproducing the reference

Run `python docs/scripts/desktop_colors.py <web-checkout>` at the repository
root to refresh `src/desktop/colors.rs`. Inspect the diff before accepting a
new web revision. The source is `src/styles.css` (`:root` and `.dark`).
The dark bar mixes 72% primary and 28% card in OKLCH with identical hues.
Rune maps colors to linear sRGB using CSS Color 4 chroma reduction. The
12-point base radius assumes 16 logical pixels per rem; medium controls use
10 points. Login always uses the light palette.

`assets/fonts` contains the four variable fonts from `public/fonts` with the
WOFF2 container removed (FontTools `TTFont`, `flavor = None`, save as TTF).
The internal family for the web's Geist Sans alias is Geist. Geist Mono
sets figures, and Fraunces regular and italic set the two lines from
`src/components/auth/LoginBrandPanel.tsx` when the window has room.
The search glyph comes from [Lucide](https://github.com/lucide-icons/lucide/blob/main/icons/search.svg).
Font and icon licenses accompany the assets.

## Hosted comparison

Use the [visual acceptance checklist](visual-acceptance.md) before closing
any ticket that changes a screen.

Run Desktop CI with `-Suite release` for both platforms. Use the `startup-`
artifacts for that SHA. `tests/startup.py` uses temporary synthetic companies,
Linux network isolation and tracing or the Windows outbound block and audit.
Check that login stays light at 100%, 125% and 150%, the password stays
private, a clerk cannot manage staff or settings, and North credentials
cannot open South. On local sign-in, Show password reveals only the current
field. Hide password restores masking. Both actions return focus to the editor.
Use a blank field for recordings. Verify selection and accessibility redaction
with the in-memory Rune test.

### Interaction recordings

Use the paired Windows and Linux startup artifacts from the same revision.
Every timed stage has a PNG, an accessibility tree and a timing file. Use
the silent MP4s at original speed to check pacing and interruptions.

- In setup, compare `eye-*` with motion on, off and reduced. Check
  `motion-journey` for immediate navigation from setup through a new login
  and invoice entry.
- In workspace, inspect `rail-key-*` and `rail-exit-*`. Change password
  closes the session before showing the key on the incoming form. Sign out
  removes the entire rail immediately. Check both Refresh buttons using
  `tools-refresh-*` and `tools-list`.
- In commands, compare `copy-*`, `saved-*` and `empty-box-return`.
  Copy invoice number uses the displayed invoice number only. The native
  replay simulates accepted and denied clipboard writes. The Rune runtime
  test separately checks the outgoing payload and delivers host results.
  Failed save, refresh and catalog captures use scripted failures. They
  do not simulate disk damage or exercise physical devices.

For `tests/billing.py`, inspect `item` and `ready` in each appearance at
900×600, 1125×750 and 1350×900. Compare the dialog, buyer search icon,
quantity focus, payment field, row amounts and draft badge with their trees.
Expect the selected buyer, line 21 subtotal ₹354 and total ₹472 after Escape,
editing, F8 and Enter. The synthetic bill uses `tests/shop.json` and the
existing [keyboard trial](rune-billing.md). Native screens use opaque
surfaces; browser blur, animated gradients and print styling are outside
this comparison. Physical monitor scaling and screen-reader checks require
hardware and remain pending.
