# Visual acceptance for desktop screens

Before closing a UI ticket, attach evidence for every changed screen to
the local issue. A green workflow alone cannot establish visual parity.

## Capture and compare

- [ ] For UI tickets from #118 onward, follow the [synthetic book guide](../tests/synthetic/README.md).
  Verify each changed screen with populated books on Windows and Linux.
  Include the profile, fixture version and paired PNG and tree paths in the issue.

- [ ] Record desktop SHA, web source and fixture SHAs, run links and both
  OS results. Use full hosted Desktop CI (release for distribution). Check
  the job steps for skips. Never upload owner screenshots, live data or keys.
- [ ] Open the same synthetic state side by side at actual size on each OS.
  Match **content** width and height in logical pixels, then compare the
  PNG dimensions. Use 420×680 and 1920×990 at 100%, 125% and 150% in light
  and dark where supported. Login stays light. Record any rounding.
- [ ] Compare canvas washes, panel opacity, shadows, dividers, radii, icon
  sizes and gaps. Check the rail, pinned controls, current label, search
  and content centering. Scroll to both ends and check keyboard reachability.
- [ ] Check Geist labels, Fraunces display text and Geist Mono figures.
  Compare normal, long, empty, denied, invalid and successful states.
  Verify focus survives validation and returns after closing a dialog.
  Check accessible names, roles, disabled state and reading order in the tree.
  Check normal text at 4.5:1, large text and essential control edges at 3:1
  against the rendered background. Convey errors and selection beyond color.
- [ ] For dense tables compare first, middle and last rows, header alignment,
  long names, badges and actions. Right-align amounts, align decimals,
  preserve signs, ₹ and grouping, and reconcile totals against the fixture.
  Include zero, credits and large values. Check focus while paging and editing.
- [ ] Replay shortcuts at typing speed, including rapid dismiss/reopen.
  Compare normal and reduced motion at 33 and 250 ms. Check the first frame
  after company switch for stale content. Record hardware scaling and spoken
  screen-reader output separately; simulated scale and trees cannot prove them.
- [ ] List differences by state and platform with expected/observed results,
  owner approval for exceptions, fixes and rerun links. Keep unexplained
  regressions open. Refresh expired artifacts from the pinned branches.

## Reference index

[Web run 51904409783](https://github.com/pragyancreates/shoppi/actions/runs/51904409783)
published `reference-Windows` and `reference-Linux` from private branch
`ci/pc-ticket-30e`, fixture `939fe2896205dff40c21fc10714b509470c121b3`
over web `2533a26c11167bf1182f448e7d65c46a3e982e55`. Re-run the capture
workflow there for fresh artifacts. Keep web images in the private repo.

Use the [visual system](desktop-visual-system.md) for font and color provenance.
In `startup-{OS}-{SHA}` follow `new-company`, `recovery`, `confirmed`,
`welcome`, `missing-name`, `review`, `finish`, `reopened`, `go-gp`,
`journey-catalog`, `palette-switch` and `logout`. These are checkpoint
replays against persisted synthetic books. Pair PNGs with `-tree.json`.
Use `ready-{theme}-{scale}` for the keyboard billing trial (₹354 line,
₹472 draft), separate from the future invoice screen.

| Web component PNG stem | Desktop PNG stem |
| --- | --- |
| `login-light-W-S` | `login-S-WxH` (omit `-S` at 100%) |
| `rail-T-W-S` | `rail-T-W-S` or `workspace-admin-T-WxH` at 100% |
| `palette-T-W-S` | `palette-T-W-S` |

`W` and `H` are logical dimensions, `T` is light or dark, `S` is 1,
1.25 or 1.5. The private web fixture isolates the rail and palette on the
app canvas. Compare only shared components; the compact rail is forced
visible for inspection. Use the five owner references privately:

| Pending workflow | Evidence required when implemented |
| --- | --- |
| Tally migration | 1024 px column, numbered rules, file guidance, disabled footer |
| Purchase orders | 1400 px column, four summaries, one filter row, paired empty actions |
| Supplier Directory | count, export/create, stacked filters, dense table and status pills |
| Create Invoice | refresh time, billing callout, recent search, multiline amounts and actions |
| Dashboard | four stock figures, restrained warnings, attention/activity split and movement icons |
