# System classifications

Reference: Shoppi web `2533a26c11167bf1182f448e7d65c46a3e982e55`,
`src/lib/presets/{index,shop-types,categories}.ts` and the seven preset arrays
imported by `index.ts`. Reading the registry gives 17 category definitions
including Uncategorized and **73 presets**, matching the estimate (difference: 0).

| Shop type | Group counts | Default presets |
| --- | --- | ---: |
| Electronics | Home Appliances 26, Mobile & Accessories 9, Electrical & Hardware 10, General & Commercial 3 | 45 |
| Grocery | Grocery / Kirana 10 | 10 |
| Pharmacy | Pharmacy 7 | 7 |
| Stationery | Stationery 8 | 8 |
| Mixed | No default groups | 0 |

Furniture, Commercial Equipment and Service belong to General & Commercial,
which starts disabled. The desktop registry carries keys, labels, group and
category links. Preset field definitions and item entry are separate work.

In Settings → Categories and presets, a group shows the available count.
Enable fills a partial group; Disable switches off a full group. Enabling a
preset also opens its category. Disabling a category hides its presets while
preserving individual choices. Enabling the category restores those choices.
Existing item lookups resolve the stored key even when hidden. The native
library uses paged buttons and immediate saves in place of the web dialog.

Replay with Desktop CI `full`: `tests/startup.py` (`commands` or `all`) uses
synthetic North offline. Check `group-enable`, `group-restart`, `group-disable`,
`category-list` and `preset-list` PNGs and accessibility trees. Expect 3/3
after Enter and restart, focus on the updated action, then 0/3 after Disable.
The encrypted book tests use synthetic Tea, a foreign row and an Inventor.
Expect the old label to survive restart, foreign rows to stay hidden and
staff writes to fail.
