# Synthetic retail books for Desktop CI

The fixture is a fictional appliance shop. Generation requires no network, cloud
project, AI service, external dictionary or data export. Keep names, identifiers
and transactions fictional. Never use production statistics files or customer
records as inputs. The generator is compiled only into encrypted Rust tests.

## UI tickets from #118 onward

1. Match the ticket to a scenario in [replay.py](replay.py). For #118, start
   with the established dashboard at 1920×1080 and 1366×768 in light mode
   at 100%. Keep dark, scaling, compact and keyboard checks from the ticket.
   For other screens use established for dense lists, typical for individual
   workflows and empty for onboarding or an additional empty state.
2. If the scenario is missing, add it to `capture` in replay.py. The startup
   harness runs workspace interactions and five independent capture jobs per
   platform in full CI. The visual jobs verify fixture digests and unite these
   captures in the usual workspace artifacts. Release runs all cases together.
   Check an actual populated value or action outcome. A successful login
   alone cannot verify the changed screen. Keep the same profile and record
   identifiers for before and after captures.
3. Run hosted Desktop CI as described below. Each runner generates its own
   encrypted books automatically. Do not export, import or fetch shop data.
4. Open the Windows workspace and Linux startup artifacts for the exact SHA.
   Find each scenario in `dataset-index.json`. Inspect the matching PNG,
   `-tree.json` and metrics for clipping, overlap, focus and responsiveness.
   Record the SHA, run URL, OS, profile, version, digest, viewport, theme,
   scale and evidence paths in the local issue. Mark missing evidence pending.
   For #119 and #140 follow the ticket's separate baseline approval requirements.

## Running on hosted Windows and Linux

Push the branch and check existing Desktop CI runs for its exact revision.
From the repo root use the hosted dispatcher once per candidate.

- `./scripts/dispatch-ci.ps1 -Suite full` covers the first three profiles.
- `./scripts/dispatch-ci.ps1 -Suite release` adds stress and uses the optimized
  desktop executable for replay. The generator itself uses the quick test profile.
- Quick, unit and books runs omit the populated replay. They cannot establish
  visual coverage.

Do not build or run these checks on the owner's computer. Check **Generate and
reopen synthetic books**, **Verify native startup** and **compare-fixtures**.
Each desktop worker creates its own books. The workspace group owns populated
Windows replays. Full Linux desktop runs setup, workspace and help together.
The second Linux job runs commands independently in the same network isolation.
Collect both startup-Linux-<SHA> and startup-Linux-<SHA>-commands. Each platform
must complete every group exactly once. Release runs all groups sequentially
on each installed package.
The original North/South isolation and onboarding scenarios run separately.

| Profile | Products | Categories | Customers | Suppliers | Sales | Purchase orders | Calendar window |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| empty | 0 | 0 | 0 | 0 | 0 | 0 | onboarding |
| typical | 1,200 | 24 | 1,000 | 45 | 2,000 | 300 | 365 days |
| established | 5,000 | 75 | 5,000 | 150 | 15,000 | 2,000 | 1,096 days |
| stress | 50,000 | 300 | 50,000 | 1,000 | 150,000 | 20,000 | 1,826 days |

## Reproducibility and integrity

[The Rust fixture](generator.rs)
uses SplitMix64 seed 42001 and a window ending on 2026-03-31. The desktop
clock remains real. Reports using the last 30 days have a separate `recent`
copy of typical anchored to the commit date. It is reproducible for that SHA.
Rerunning a commit older than 30 days can leave recent activity outside
the default report window. Use the fixed profiles for visual baselines.
The generator exclusively creates a fresh SHOPPI_FIXTURES
directory. SHOPPI_PROFILES is a comma-separated list of the names above,
configured in the workflow. Encrypted files live under runner temp and never
enter the evidence directory. Keep both the fixture and production key
generation independent of the synthetic seed.

Setup, opening encrypted storage, calculating tax, saving lines, updating
stock and allocating receipts use application code. The test-only transaction
bulk inserts catalog, order and posting rows. If a schema changes, update
these writes alongside the storage implementation. Cross-platform comparison
hashes ordered logical content including serialized sale and order snapshots.
Random company and line identifiers, encryption, wall-clock metadata and timings
are deliberately excluded. The empty digest denotes the verified setup state.
Change the fixture version for deliberate revisions to the generated data.
A matching digest does not constitute approval of an image baseline.

## Stable scenarios

| Search or action | Expected result |
| --- | --- |
| AV/000001 through AV/000006 | 100, 40, 15, 6, 3 and 1 lines respectively |
| Zelora Test House | Opening debt, partial payment and receipt split across debts |
| PO/1, PO/2, PO/3 | Partially received, submitted and cancelled orders |
| AV-01199 | Last typical SKU, also present in the larger catalogs |
| Dashboard | Positive, low, zero and negative stock, recent activity |
| Sales history | Walk-ins, returning buyers, discounts, serials and interstate tax |

Sales collections and later receipt allocations are separate. Submitted orders
can have partial deliveries. Supplier payments use read-only Daybook reference
entries. All money values use integer paise. The profile
targets exercise UI states and are not estimates of a specific business.

## Reading evidence

Collect all startup artifacts for the revision. Each contains datasets/*.json
with generation, reopen and storage measurements. The workspace or all run
adds dataset-index.json, PNGs, accessibility trees, replay scripts and metrics.
The index lists potential sibling intersections and horizontal overflow for
review. Scroll children, intentional overlays and wrapped labels can trigger
false positives. These checks do not replace approved pixel comparisons (#119).
Keep private reference images out of CI. Use the normal review process before
approving baselines.

Startup measures an empty launch to first visible window with 250 ms polling.
Replay duration includes process startup, scripted inputs, rendering and capture.
Customer and ledger captures use the `directory` variant with 125 customers
and 250 sales. The full directory scan on each rendered frame exceeded ten
minutes in the Linux development replay. Check `timings.customer_search_ms`
in `datasets/typical.json` for a single lookup across 1,000 customers.
Recheck the full directory UI when optimizing #126. The larger profiles exercise direct
ledger reads, catalog search and pagination without the large directory scan.
Peak RSS is sampled at 50 ms, including descendants of the Linux tracing process.
Compare like-for-like operating systems, profiles and build modes across repeated
runs before setting thresholds. These are diagnostics, not latency budgets.
Preview and roll layout are virtual. Paper handling and physical printer output
remain separate hardware checks. Screens still under development need their own
assertions when the corresponding tickets land.

## Visual review and comparison

The workspace group (release uses all) indexes references 01–44 and 50–61
in dataset-index.json. The five connected-service references 45–49 share
the external handoff required by D4. Keep that replay separate from the
56 native reference states. Never authenticate an external service in a replay.

For a private visual review before verification, dispatch Desktop CI with
suite `parity-preview` on the integration branch. The six jobs capture light
mode at 100% for each system at 1366×768, 1920×1080 and 1910×980. The last
size matches the content area of the private browser captures. Download
the startup artifacts and pair each parity PNG with the same stem followed
by `-tree.json`. Preview artifacts cannot be used as approval manifests.
The full and release suites retain the exact visual comparison.

Use [parity_cases.py](parity_cases.py) for the new routes. The imports
profile supplies imported vouchers without live purchase commitments,
seller details, a local staff account, preset usage and muted notifications.
Use typical for live orders, global search, populated alerts, migration,
category and reorder settings, the browser handoff and local database counts.

References 04–09 and 19–30 use typical for billing, customers, ledgers
and the catalog. Native Rune renders the entire offscreen client
at the requested logical size and scale. The PNG and accessibility root
must both match. References 01–03 and 31–34 use established. Daybook uses
directory v2, with the last six sales on 2026-04-01 after the March receipts,
deliveries and payments. Only scripted Daybook snapshots select that date.
The snapshot refresh clock is noon UTC. Settled frames use no moving pointer.
A second independent dashboard launch must match exactly. A two-pixel shift
of the first metric must produce nonzero differences on each host.

For bootstrap, manually dispatch full. Without a pin this produces review
evidence only. Never merge a review-only run. Pull requests, main and release
fail without the approved set. Compare the synthetic PNGs privately with the
numbered references and inspect their trees, focus and row values. Do not
publish the web references or put them in a baseline.

After explicit owner approval of both sets, preserve just dataset-index.json,
environment.txt, and the referenced synthetic PNGs and trees under
visual/Windows and visual/Linux in a separate immutable Git commit. Keep
both platforms in one version. Pin the complete 40-character commit SHA in
the GitHub repository variable VISUAL_BASELINE. Never set the pin from a
candidate workflow. Use a new candidate commit and rerun full after approval.
Both the pin and the capture source revision must differ from the candidate.
Changes need a new review, new approved commit and fresh comparison.

The comparator uses exact pixels with no tolerance or masks. Inspect
differences/counts.json and the per-stage expected, actual, diff and tree
files on mismatch. The coverage.json report lists missing baselines and
missing captures even when the shared images match. A size, fixture or index mismatch is a hard error.

### Approved comparison set

The original approval covered the Windows and Linux screenshots from
[release run 52285747561](https://github.com/pragyancreates/Shoppi-pc/actions/runs/52285747561)
at `bc00b105e01ada07eb3f234b44686cf31234a2c0`. The immutable baseline is
`586517fa252a9842e93e07f50f8a993b7dac0a4a`. It contains 46 synthetic
client images and paired trees per platform. No masks or tolerances apply.

The subsequent owner-approved set for tickets 123–130 is pinned at
`0741fcd2a14bbd919559acd2e9fdedab38cf43ec`. It preserves the previous
46 comparisons and adds 108 from `44bcad1dbc54ad4bfb1a7e0ec2c6c12fb1bc2260`
per platform. Preserve those 154 comparisons when reviewing new states.

The owner approved the [tickets 131–140 previews](https://github.com/pragyancreates/Shoppi-pc/actions/runs/52440546755)
at `3ddcfe252e4a4835140f45f27d174dc8222c088c`. The [hosted captures](https://github.com/pragyancreates/Shoppi-pc/actions/runs/52443087444)
from that revision supply references 35–44 and 50–61 in six variants per
platform. Capture completed before a later workspace accessibility assertion
failed. Baseline `d36fcbe794cb00b04c8cb6df0764d7143e317ebf` preserves the
154 earlier comparisons and adds 132 per platform for 286 exact comparisons
on each OS. References 45–49 use the external browser handoff.

For #142 the owner approved the integrated Windows header in
[Desktop CI 52475190885](https://github.com/pragyancreates/Shoppi-pc/actions/runs/52475190885)
at `357c8ba6e910ad14dc0c5bf2a12949284f414caf`. All six startup checks
passed. All 286 Windows images changed, including the space reserved above
drawers for the caption controls. Baseline `65d67872521572c3cd8184b5ccf78d25344ba6a8`
replaces those Windows images and trees and retains the Linux set unchanged.
The setup job also captures the real restored and maximized Windows client
in `native-restored.png` and `native-maximized.png`.

For #144 the owner approved the four System settings images showing the
Interactive animations switch in [Desktop CI 52492227644](https://github.com/pragyancreates/Shoppi-pc/actions/runs/52492227644)
at `f12d8c260333cc4c3d3dbbadaa7420cb53bb02be`. Baseline
`0b028689a79ac942014b1adebb1372e0119d5e38` updates reference 50 on
Windows and Linux at 1920×1080 (100%) and 1536×864 (125%). The remaining
568 comparisons retain their previous sources.
