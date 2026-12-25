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
  and timestamps success in UTC. Notifications show the empty state.
- `staff-boundary`, `staff-handoff`, `timeout-lock` and the workspace
  route test cover South isolation, sign-out, idle lock and rejected
  settings writes. Only synthetic data is used.

## Differences

The native header exposes account actions directly and stacks controls
in narrow windows. Search covers pages; record search and notification
delivery depend on later features. Destinations without a business
screen show an explicit unavailable message. No physical device is
required for these checks.
