# Synthetic reference shop · phase 02

Use [shop.json](../tests/shop.json) with the [frozen website](website-reference.md)
at `2533a26c11167bf1182f448e7d65c46a3e982e55`. All prices are rupees.
Use a disposable, isolated company, no account identifiers or contact details.
Reset to empty between scenarios.

## Replay

1. Empty: state 27, no parties, inventory or transactions. Customers should show
   “No customers found matching your search.” even with a blank search.
2. Populate: add both Test Buyer rows. Identify A by Zone A and B by Zone B.
   Give A ₹100 opening debt and B zero. Add five Test Packs and the untracked
   ₹50 Test Fitting service. Leave the service off the sale.
3. Sell A two packs at ₹118 each including 18% GST, no discount, collect ₹36.
   Expect one ₹236 Sales voucher, ₹200 taxable, ₹18 each CGST and SGST,
   three packs left, invoice due ₹200, A due ₹300 and B zero. Repeat from
   reset with supply 29 for ₹36 IGST instead of the split.
4. Separate purchase run: start with five packs. Order five more from Test
   Supply at ₹80 each. Receive two then three. Expect seven then ten packs,
   Purchase vouchers ₹160 and ₹240. Service stock stays untracked.

## Capture protocol

The private `pragyancreates/shoppi` capture branch `ci/pc-ticket-2` mounts
the frozen Customers route and styles in isolation. It supplies the role
and cached reads from `shop.json`, with external browser requests blocked.
Compare that file with the desktop fixture before replay. Re-run the linked
Actions workflow on GitHub-hosted runners and download `reference-Windows`
and `reference-Linux` separately. No local build, login or live database.

For each role (Admin, Inventor), theme (light, dark) and CSS viewport
(1280×800 at 1×, 1440×900 at 1.25×), compare `width-role-theme-state.png`.
States are `empty`, `populated` and A's `detail`. Both roles should see
Receive payment and the ₹100 opening / ₹200 invoice split. Only Admin
should see Edit opening debt. Scaling is Chromium device scale, not OS zoom.

## Observations and limits

[Private web run 51512456394](https://github.com/pragyancreates/shoppi/actions/runs/51512456394)
at `eb5b1081c5ef32f4dbb56e8ebc4de9ae4c5e4ccf` passed on Windows and Linux.
Each produced 24 synthetic stills, saved locally under
`.scratch/shoppi-pc/stills/51512456394/`. Empty state, debt split, role
controls and the two-unit Test Pack line matched the checks. This run
supersedes 51512063241, whose voucher lacked item detail.

The directory showed A ₹300 Dr and B Nil. Both rows showed one order and
₹236 in purchases despite only A buying. The page looks up statistics by
normalized name and debt by party ID. Keep B's expected purchases at zero
for desktop comparisons. The detail header also said “GST Registered” while
the GSTIN field said “Unregistered Consumer” for a buyer without a GSTIN.

This is a component reference. The shell, sign-in, database writes, retry
behavior, catalog, service, procurement and interstate screens remain
unverified. Desktop CI checks fixture arithmetic against phase 01 and the
purchase example. No native application exists yet.
