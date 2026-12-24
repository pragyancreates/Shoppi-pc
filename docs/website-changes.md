# Website change review · phase 03

Repeat at **each phase start and before release**. At release, cover every
in-scope phase, grouping phases with the same last verified web commit.
For a phase without a pass, start from the [frozen audit](website-reference.md)
and mark it unverified. Never move the audit itself.

## Collect the differences

Run in the web clone. Replace the first hash with the phase's last pass.
Keep the four outputs separate, even when the same file appears twice.

```sh
git rev-parse HEAD
git diff --name-status -M 2533a26c11167bf1182f448e7d65c46a3e982e55 HEAD --
git diff --cached --name-status -M HEAD --
git diff --name-status -M --
git ls-files --others --exclude-standard
```

These show the candidate, committed changes, staged changes, unstaged changes
and untracked paths respectively. Stop if either commit is unavailable.
Inspect each tracked patch by dropping `--name-status` and adding its path
after `--`. Review untracked inputs locally. Keep private paths, data,
credentials and screenshots out of the record and CI.

Review the whole list, including deletions and both sides of renames:

| Web surface | Follow the change into |
| --- | --- |
| Routes, shell, navigation, guards | Entry points, roles, hidden and hosted workflows |
| Components, CSS, fonts, icons and public assets | Screen states, keyboard flow, print layouts |
| Hooks, shared rules and helpers | Callers, saved values, reports and retry behavior |
| Tests and fixtures | Changed expectations and missing desktop cases |
| SQL migrations and hosted functions | Schema, authorization, offline behavior and sync |

Trace other paths through their consumers too. Read web `docs/port-changelog.md`
if available; reconcile it with the diff and decide PC scope independently
of Android. Treat local changes as proposals until committed. A migration
file alone says nothing about the deployed database.

## Record and verify

Append one row per change and affected phase below. Link related rows for
shared rules. Record exclusions with a reason. For each affected phase,
reopen its parity review immediately, retaining the previous verified hash.
Run the impacted fixtures and cross-feature cases against the pinned candidate
and desktop revision. Record Windows and Linux CI links and any required
device evidence. Failures, skips and unresolved differences keep the phase
open. Recheck HEAD and local changes before signing off.

| Checkpoint / phase | Verified base → candidate | Source / workflow / decision | Synthetic input / expected | Actual / evidence | Differences / status |
| --- | --- | --- | --- | --- | --- |
| Initial review / 03 | Audit → `2533a26c11167bf1182f448e7d65c46a3e982e55` | Whole web tree; retain audit | Expect no committed drift | `git diff` empty; `git status -sb` shows no staged or unstaged changes; port changelog absent | Untracked tooling excluded; migration below. Static review only |
| Local proposal / 07 | Same audit → same HEAD | `docs/migrations/00058_two_way_sync_contract.sql`; review sync before adopting schema | Expect only committed schema in reference | Untracked in web status; excluded | Deployment and sync behavior unknown; schema verification pending |

Only after all required checks pass, append a **verified** row with the
candidate's full hash as the new base for that phase. Preserve previous rows.
For example, if phases 27 and 38 reopen from A for B and only 27 passes,
the next comparison for 27 starts at B; 38 still compares A to HEAD.
Neither a local patch nor a passing inventory check advances either phase.

## Worked review: GST summary on invoice paper

Historical rehearsal only; no desktop phase has passed from this example.
Compare `3f2b8a1e3e756e1543c73c72ba41fe36a01c0fa3` to
`93940d2c3788f2640c742200c1391933cb96010d`:

```sh
git diff 3f2b8a1 93940d2 -- src/lib/invoice-tax.ts
git grep -n buildRateSummary 93940d2 -- src
```

- **Reopen 27 (GST) and 38 (invoice paper).** The rate summary feeds
  `src/lib/invoice-tax-view.ts:77`. Preserve the existing rounding rule.
- **Expected:** no items give no rows. For taxable rows ₹100 and ₹200
  with invoice taxable ₹300.01, the larger row absorbs ₹0.01; the printed
  table should show ₹100 and ₹200.01.
- **Actual static review:** `src/lib/invoice-tax.ts:202–225` already exits
  for empty rows. The added first-row guard leaves the largest-row selection
  unchanged for these inputs. No rule difference found.
- **Outstanding:** calculation and A4/A5 output have not been exercised.
  Keep both reviews open and both baselines unchanged until verified.
