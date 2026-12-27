# Guarded desktop workspace · Ticket 29

Reference: Shoppi web `2533a26c11167bf1182f448e7d65c46a3e982e55`,
`src/components/layout/{sidebar-data.ts,Sidebar.tsx,SidebarDrawer.tsx,Header.tsx}`
and `src/lib/roles.ts`. The owner approved Help for both roles, hidden
Admin-only Analytics and AI Insights, and removal of the dead Movements
shortcut. Apply the same authorizations to all ways of opening a page.

## Expected behavior and evidence

Desktop CI runs `tests/startup.py` against the built Rune application.
Use the `startup-<platform>-<SHA>` PNGs and corresponding trees:

- `active-company` and `staff-login`: synthetic North owner and clerk
  start at Dashboard. The owner sees Settings and Tally cards; the clerk
  sees neither the cards nor their group. Both see standalone Help.
- `collapse`, `narrow-menu`, `narrow-help`: Enter toggles Overview;
  a 420 × 680 window offers a navigation toggle and Ctrl+K search.
- `admin-help`, `inventor-help`, `legacy-parties`, `admin-analytics`,
  `inventor-analytics`: Ctrl+K focuses page search. Enter follows a label
  or `/app/…` path, redirecting Parties to Customers. Only the owner can
  open Analytics. Restricted or unknown paths give the same error.
- `refresh`, `notifications`: refresh rechecks the local company setup
  and timestamps success in UTC. The bell opens account-specific stock and delivery alerts.
- `staff-boundary`, `staff-handoff`, `timeout-lock` and the workspace
  route test cover South isolation, sign-out, idle lock and rejected
  settings writes. Only synthetic data is used.

## Differences

The native header exposes account actions directly and stacks controls
in narrow windows. An empty company has no sample notifications.
Desktop alerts reflect active tracked balances and submitted orders.
The three-day reminder includes today. A past due date generates an overdue alert.
Reading, dismissing and muting alerts affect only the current account. No physical device is
required for these checks.

## Command palette · Ticket 30

Same web revision as above: `src/hooks/{useKeyboardShortcuts.ts,usePermissions.tsx}`
and `src/components/command/{CommandPalette,palette-actions,palette-pages}.tsx`.
The executable shortcut definition wins over the duplicate N I hint in the
web palette: N V starts a tax invoice. Movements remains absent.

Desktop CI replays North's owner and Inventor offline (Linux network
namespace, Windows outbound firewall). Inspect `startup-<OS>-<SHA>`:

- `palette`, `typing`, `shortcut-help`, `return-focus`: Ctrl+K opens a
  dedicated search view. Enter chooses the first match, Tab reaches each
  named result. Typing `gc?` stays in search. Escape from both views
  returns to Change password when invoked there.
- `go-*`: G followed within 500 ms by D/C/V/B/S/P opens Dashboard,
  Stock Catalog, Create Invoice, Daybook, Suppliers or Purchase Orders.
- `create-*`, `New-Supplier`, `Export-Items-CSV`: N I/V/P and the two
  palette actions show the requested operation at its destination. Both
  roles may launch all five. No transaction or CSV is produced until
  the corresponding workspace exists.
- `routes_follow_the_active_company_and_role` checks hidden routes, restricted
  Settings, actions, wrong company and logout. `item_lookup_is_scoped_and_literal`
  uses synthetic Tea rows in encrypted books to check name, SKU and barcode
  lookup. The catalog screen and population of `stock_items` are pending;
  current empty books have no item matches. Search supports literal substrings
  (ASCII case folding), up to eight items, without web natural-language filters.
  Selecting an item requests its ID at Stock Catalog.

## Reports and historical imports

Admin can press Ctrl+K and enter `/app/analytics` or `/app/ai-insights`.
Stock reports use the complete catalog and strict below-point counts.
Dashboard counts only active tracked items and includes positive equality in
low stock. The date range affects movements and turnover. Category and
supplier selections constrain stock rows and their movements. The supplier
report is independent of those filters. It sums received costs even when
the remaining order is cancelled. Performance uses completed orders with
available dates. Legacy orders without a recorded submission date do not
contribute to average lead time. Both CSV exports store money in paise.

Insights use the last 90 days of outbound movements including negative
adjustments. Enter a supplier lead time of 0–365 days before applying
a suggestion. Dashboard uses the saved point and restock quantity.
Undo restores the previous item settings or the company defaults.

For a synthetic migration, open Tally XML Import as Admin. Enter absolute
local paths for one Master and one or more DayBooks in UTF-8 or BOM-marked
UTF-16. Correct blockers in the source and parse again. Review warnings
and amounts before staging. A staged review survives closing the app.
Abort discards it. Commit requires empty books and cannot be undone.
Historical sales are paid and do not change opening stock. Other vouchers
open as read-only references in Daybook. Choose the historical date range
before searching. Only virtual output was exercised.
