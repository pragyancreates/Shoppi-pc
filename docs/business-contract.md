# Business schema v1 — observed 2026-12-24

[Field manifest](business-v1.fields) for web `2533a26c11167bf1182f448e7d65c46a3e982e55`.
This version describes the connected Shoppi public schema. Freeze of the transfer
format remains conditional on the differences below. Reject unsupported versions,
unmapped fields, ambiguous identities and lossy conversions before writing.

## Reading the map

Each line gives disposition, table and fields in PostgreSQL ordinal order.
Keep names unchanged in SQLCipher. `name[:type][!][=default]` means nullable
unless `!`; absent default means no expression. `%20` denotes space. Apply
defaults only to omitted fields on new records. Preserve explicit nulls,
empty strings, zero, false, case and historical values on restore.

|Code|PostgreSQL|SQLCipher representation|
|---|---|---|
|omitted, u|text, uuid|TEXT unchanged; UUID canonical lowercase, validate before accepting|
|d, t|date, timestamp with time zone|TEXT ISO calendar date without zone shift; UTC instant with six fractional digits|
|i, l, b|integer, bigint, boolean|INTEGER signed 32/64 bits or checked 0/1|
|m, q, s, g, r|numeric(15,2), (15,3), (12,2), (5,2), (8,2)|INTEGER scaled by 100 except q by 1000; enforce precision before conversion|
|n|unconstrained numeric|TEXT exact decimal including scale; decimal arithmetic, never binary floats|
|j, a|jsonb, text[]|TEXT lossless JSON numbers and ordered arrays; preserve JSON null separately from SQL NULL; reject unsupported array bounds/dimensions|

`v4` = uuid_generate_v4(), `gen` = gen_random_uuid(), `auth` = auth.uid(),
`now` = transaction timestamp, `sequence` = sync_change_log_seq_seq.
Other defaults are typed literals (`{}` on text[] is empty). Generated `@`
fields are recomputed and compared, omitted from destination inserts:

- phone: strip non-ASCII digits, last ten if available, otherwise NULL.
- search: lowercase name, brand, model_no, sku joined by single spaces,
  substituting empty strings for nulls. Match PostgreSQL case rules.
- serial: upper(btrim(serial_number)); trim spaces as in PostgreSQL.
- balance: max(grand_total − amount_paid, 0); payment: Paid if paid ≥ total,
  else Partial if positive, else Unpaid. Preserve independent `status`.

## Ownership and constraints

Transfer allowlist: company, catalog, accounts, purchases and import. Scope
companies by id and children by company_id. Preserve UUIDs; where a server
assigns replacements, persist a typed old/new map and rewrite every reference
including actors, polymorphic movement references and embedded IDs. Stop on
unknown payload shapes. Preserve ordered invoice JSON alongside normalized rows;
no line ordinal can be inferred from UUIDs. Never replay historical commands.

Within these groups and history, PK is id except company_presets
(company_id,preset_key). Company deletion cascades except profile company_id
becomes NULL. Below, **paired** means include company_id on both ends of the
FK to (id,company_id); enforce company equality even on simple links. Unique
keys scoped to company include company_id first. Nullable unique keys admit
multiple nulls. Preserve soft states, removed lines and cancellation times.

- Companies: active/suspended/archived; globally unique upper(gstin) for
  nonblank values. Profiles: auth.users.id cascades on user removal; username
  globally unique, lower(email) globally unique for nonblank email. Map authenticated
  owners explicitly; no owner column. Never attach unassigned profiles by email.
- Enabled presets: `^[a-z0-9_]+$`, source system/custom. Custom key
  `^custom_[a-z0-9_]+$` unique per company, fields JSON array. Resolve custom
  and base keys in context. Category deletion clears custom category and child
  category parent links. Category slug unique per company.
- Parties: unique per company by (party_type,lower(btrim(name))); lead days
  0–365, minimum quantity ≥0. Preserve opening date, debt direction and consent.
  Stock: unique per company by SKU and separately lower(btrim(barcode)) when
  nonblank. Status active/discontinued/archived. Paired supplier → parties,
  clear supplier only on delete. Parties, stock, invoices and vouchers each
  have per-company unique non-null tally_guid.
- Movements: opening/sale/purchase/return/adjustment/invoice_reversal;
  per-company unique non-null client_ref. Stock deletion clears movement
  item_id while retaining history (00021). Stock category has SET NULL despite
  being required: block category deletion until reassigned. Never silently
  round movements to stock scale.
- Invoices and vouchers: source app/tally, paired import_batch_id → batches
  (NO ACTION). Each has per-company unique non-null idempotency_key, as do
  orders and PO receipts. Preserve payload fingerprints. Invoice number unique
  per company, `^[A-Za-z0-9/_-]{1,64}$` on insert/change. Paid amount between
  zero and grand total. Party deletion restricted by invoices, clears voucher
  party. Voucher deletion clears invoice and PO receipt voucher links and
  cascades receipt allocations. Allocation amount positive; invoice kind requires
  invoice link (restrict delete), opening requires NULL.
- Invoice delete cascades lines; stock deletion clears line item_id. Trimmed
  service note length 1–500 if present. Serial links to invoice and line both
  paired cascade; verify same invoice. Nonblank, ≤120 characters, normalized
  unique per invoice_item_id.
- PO: submitted/received/cancelled, company-unique po_number, paired supplier
  restrict. Paired order deletion cascades lines and receipts; receipt_number
  unique per order. Paired stock link restrict. Paired receipt deletion cascades
  receipt items, paired PO line restricts deletion. Check same order. Ordered
  and incoming quantities positive, received from zero to ordered inclusive.
  Costs, line and document totals nonnegative. Order creator, receiver and
  import creator reference auth.users with NO ACTION.
- Batches: unique company bundle_hash, staging/committing/completed/failed.
  Staging paired batch cascade, unique (batch_id,entity,row_no), row_no ≥0,
  entity company/categories/items/parties/invoices/vouchers. Block snapshots
  during unfinished imports; keep terminal batch provenance, exclude staging.
- History: retain hosted delivery evidence separately; invoice cascade (simple
  and paired), party and auth sender clear on delete. Globally unique non-null
  whatsapp_message_id and separately idempotency_key. Status pending/sent/
  delivered/read/failed, provider mock/meta or NULL. No resend or automatic
  export of provider responses, errors or storage paths.

Exclude platform, relay, secret, provider and sync rows entirely, including
webhook bodies and token hashes. Keep local verifiers, key material, OAuth
sessions, device/printer preferences, notification UI, drafts and caches outside
company exports. Require a reviewed payload allowlist before transferring JSON.

## Access and atomic operations

Derive actor, company, role and active status on every command, query and
export, including child lookups. Deny inactive, missing and foreign contexts.
Use get_app_access_status and get_auth_company_id/status and get_auth_user_role
semantics. Keep platform overrides, provisioning, last-superadmin guard,
console metrics, auth provider and username lookup outside company sessions.
The following summarizes hosted policy scope; grants, restrictive policies
and RPC checks can narrow it. Give local callers only named operations.

|Resource|Company access within scope|
|---|---|
|Company, profiles, categories, both presets|Read; admin changes, no company creation/deletion through store session. Protect owner, prevent self-removal, reassignment or escalation. Profile integrity trigger limits role to admin/inventor.|
|Parties, stock|Read, insert, update; admin deletes subject to references.|
|Invoices, lines, vouchers|Read and post; admin edits/deletes with import guards. Serial rows and movements read/append through posting. Allocations read, mutate through receipt commands.|
|Orders and lines|Read/create/update, validate parent; receipts and receipt lines read/append.|
|Import|Company reads; admin stages and commits, staging writes only for matching staging batch; batch deletion limited to staging/failed.|
|Connected services|Scoped connection, delivery, scan session and change-log reads only. No direct access to webhook or secret tables.|

Hosted-only `update_store_user_email(uuid,text)` is SECURITY DEFINER.
Authenticated self, same-company admin or active platform admin; trim/lower,
validate format, check auth uniqueness, update auth.users (including missing
confirmation time) and profile together. Never infer hosted success from local
edits. Require active access separately. Keep provider linking online.

Use one SQLCipher write transaction per operation, including retry lookup,
validation, effects and saved result. Return the original result for identical
retries; reject mismatched payloads. Roll back every effect on failure.

- create_sales_invoice: validate number, totals and serials, persist snapshots,
  lines, serials, sales voucher, tracked stock deltas and receivable together.
  delete_sales_invoice: check allocations, reverse stock with history, reconcile
  voucher and party. Resolve legacy voucher fallback only when unambiguous.
- set_customer_opening_debt, create_receipt_voucher and delete_receipt_voucher:
  reconcile opening and invoice allocations, amount paid and party balance;
  reverse surviving allocations before removing receipt.
- create/update/cancel purchase order: retain received and removed lines;
  receive_purchase_order checks outstanding quantities and commits receipt,
  lines, stock movements, voucher and completion together. record_stock_movement
  commits delta and stock once.
- start/stage/commit/abort Tally: guard transition into committing, publish
  atomically, clean staging on completion. Preserve imported vouchers, invoices
  and lines against ordinary changes; allow guarded payment accounting only.
- Keep submit_serial_scan, expiry cleanup and delivery status processing
  service-side. Promote only validated serials into final invoice rows.
  Never rebuild credentials or send messages while restoring.

Rebuild invoice_list from invoice summaries, customer_invoice_stats from
invoice aggregates and customer_ledger_summary/totals from party openings,
invoices and receipts. get_invoice_balance_context returns payment at creation,
initial due, previous/current balance and creation instant using surviving
history; foreign/missing target returns no row. Deleted history and earlier
opening edits cannot be recovered. Compare complete scoped results across
pagination (>1,000 rows) before release; never transfer cached views.

## Evidence and outstanding differences

Read-only schema review: Supabase migration ledger, pg_class/pg_attribute,
pg_attrdef, pg_constraint, pg_indexes, pg_trigger, pg_proc, pg_policies and
pg_views. No shop rows. Expected the audited groups through 00057; found
29 public tables, 394 fields, four views and the balance RPC. Actions compares
the manifest to the catalog checksum below on Windows and Linux; defaults,
constraints and behavior are manual review inputs. No device dependency.

```sql
select md5(string_agg(c.relname||'.'||a.attname||':'||
  format_type(a.atttypid,a.atttypmod)||case when a.attnotnull then '!' else '' end,
  ',' order by c.relname::text collate "C",a.attnum))
from pg_class c join pg_attribute a on a.attrelid=c.oid
where c.relnamespace='public'::regnamespace and c.relkind='r'
  and a.attnum>0 and not a.attisdropped;
```

- `supabase/schema.sql` and 00001–11 describe earlier inventories. Hosted
  history begins with init_shoppi_schema; 00012–14 tenancy, platform and
  WhatsApp objects exist without a one-to-one migration chain. Do not replay
  this baseline. 00015–24 catalog, normalized posting, status, legacy deletion
  and nullable movement history are represented. 00025–35 delivery, scans,
  serials, receivables, numbering and notes are present.
- 00036–44 console, presets (split hosted migrations), onboarding, suppliers,
  fingerprints and barcode are present. 00040 indexes profile email; the
  hosted email RPC is absent from tracked migrations. 00045–54 orders, Tally
  guards and movement posting exist. 00055–57 views and balance helper exist
  through ledger version 20261211070922. Object presence does not prove
  identical function bodies or effective permissions.
- Separate untracked 00058 proposal: deployed as **20261217083404**.
  Found v2 create sale, create receipt, create PO, receive PO and record
  movement RPCs supporting client IDs. Seven row_version masters are the four
  company tables plus parties, categories and stock. Timestamp triggers cover
  companies, parties, categories, stock, invoices, vouchers, enabled presets,
  orders and order lines; custom presets have their own timestamp trigger.
  Change triggers cover all 17 company/catalog/accounts/purchases tables.
  INSERT/UPDATE/DELETE use company and id (preset_key for enabled presets),
  OLD on delete. No import batches or delivery history. Owner purge defaults
  to 90 days. Sequence allocation alone cannot establish commit order.
  Use a consistent full snapshot and reconcile gaps; v2 posting has side
  effects and cannot restore historical books.

**Release gates:** resolve category deletion, owner identity, payload and
delivery portability, nullable profile scope under sync and unbounded decimal
limits. Recheck effective grants and trigger/RPC parity with synthetic tenants
on disposable Supabase, verify projections and lossless restore before enabling
transfer. No deployed schema change or runtime compatibility claim here.
