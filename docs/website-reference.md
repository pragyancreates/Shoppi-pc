# Shoppi website reference · phase 01

At phase start and release, follow the [change review](website-changes.md).

## Source and scope

- Audited commit: `2533a26c11167bf1182f448e7d65c46a3e982e55` (Cleaning Up).
- Observed local `Shoppi v-1.01` HEAD: `2533a26c11167bf1182f448e7d65c46a3e982e55` on `main`, one commit ahead of local `origin/main`. No committed difference from the audit.
- Working tree: no staged or unstaged tracked changes. Untracked `.agents/skills/impeccable/`, `.codex/` and `docs/migrations/00058_two_way_sync_contract.sql` excluded. Do not assume the migration was applied.

To repeat the review in a web clone containing the commit, record `git rev-parse HEAD`,
`git status --short --branch` and `git diff --stat 2533a26c11167bf1182f448e7d65c46a3e982e55 HEAD`
separately. Use `git show <commit>:<path>` for source evidence. No account or database is needed.

## Route inventory

Observed `src/routes` tree `bf1c997811645ccc6205f3021d5c0d99b8d8ce99`:
44 files expected, 44 found, no missing or extra files against the audit.
Compare with `git ls-tree -r --name-only 2533a26c11167bf1182f448e7d65c46a3e982e55 src/routes`.
Paths below omit `src/routes/`. Dots separate URL segments, `index` is the
parent default and `$` marks a parameter. `sw[.]js.ts` serves `/sw.js`.

### Entry and setup

Keep providers, errors, theme, sign-in and onboarding. Review public landing
placement; browser installation and service worker updates need native equivalents.

```routes
__root.tsx
index.tsx
login.tsx
auth.callback.tsx
onboarding.tsx
sw[.]js.ts
```

### Company shell

Dashboard is the default; Parties redirects to Customers. Preserve billing,
accounts, catalog and procurement. Settings and Tally require Admin.

```routes
app.tsx
app.index.tsx
app.parties.tsx
app.dashboard.tsx
app.catalog.tsx
app.suppliers.tsx
app.purchase-orders.tsx
app.invoices.tsx
app.customers.tsx
app.daybook.tsx
app.ledgers.tsx
app.settings.tsx
app.tally-import.tsx
```

### Hidden and restricted pages

Analytics and AI Insights are absent from the sidebar. Help is listed, but
all three fall under the Admin default. Confirm Inventor access to Help.
The palette mentions `/app/movements` without a route. See
`src/components/layout/sidebar-data.ts:31–71` and `src/lib/roles.ts:35–57`.

```routes
app.analytics.tsx
app.ai-insights.tsx
app.help.tsx
```

### Hosted platform administration

Separate platform session and privileges. Browser handoff versus native console remains open.

```routes
admin.tsx
admin.index.tsx
admin.login.tsx
admin.overview.tsx
admin.companies.tsx
admin.onboarding.tsx
admin.administrators.tsx
admin.settings.tsx
admin.activity.tsx
```

### Connected phone capture

Preserve session creation, token capture, submission, linking, cancellation and expiry.
Offline placement remains open.

```routes
scan.$token.tsx
api/scan/cleanup.ts
api/scan/link.ts
api/scan/sessions.$sessionId.cancel.ts
api/scan/sessions.$sessionId.ts
api/scan/sessions.ts
api/scan/token.$token.cancel.ts
api/scan/token.$token.submit.ts
api/scan/token.$token.ts
```

### Parked WhatsApp integration

Retain status and parked controls. No production sends.

```routes
api/webhooks/whatsapp.ts
api/whatsapp/health.ts
api/whatsapp/mock/simulate.ts
api/whatsapp/send-invoice.ts
```

## Synthetic sale

Reset between rows. Use one tracked item (stock 5), one customer with ₹100
unpaid opening debt and no other activity. Sell two units at ₹118 each
inclusive of 18% GST, no discount. Take ₹36 on the invoice at save time.
Use store state 27 and explicit place of supply 27 or 29. Amounts in rupees.

| Supply | Taxable | CGST | SGST | IGST | Sales vouchers | Voucher value | Stock left | Invoice due | Customer due |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 27 | 200 | 18 | 18 | 0 | 1 | 236 | 3 | 200 | 300 |
| 29 | 200 | 0 | 0 | 36 | 1 | 236 | 3 | 200 | 300 |

**Static result:** Both rows reconcile by hand. ₹236 ÷ 1.18 = ₹200;
₹36 tax splits equally within the state and goes entirely to IGST interstate.
The ₹36 payment reduces invoice due to ₹200, leaving ₹300 including opening debt.
Stock falls by two. Source evidence: `src/lib/invoice-tax.ts:250–256`
selects tax heads; `src/lib/invoice-totals.ts:47–77` checks totals;
`docs/migrations/00043_invoice_fingerprint_stability.sql:331,456` posts Sales
and decrements stock; `src/lib/customer-ledger.ts:39–43` exposes opening debt.

**Runtime results pending:** No web or PC transaction, hosted schema, UI or
device was exercised. Compare saved invoice, Daybook, catalog and customer
ledger to each row. Force exit after commit, reopen and retry the identical
submission with the same identity. Expect unchanged rows and no second voucher
or stock movement. Runtime differences remain unknown. Desktop CI checks only
inventory consistency and fixture arithmetic; repeat the source comparison
when updating the web revision.
