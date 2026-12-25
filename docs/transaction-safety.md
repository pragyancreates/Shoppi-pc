# Phase 11: atomic business writes

Web comparison: `2533a26c11167bf1182f448e7d65c46a3e982e55`
([field contract](business-contract.md)). Review inputs: the synthetic
two-unit sale in the release examples, the authenticated company store at
`b9100a7`, and the packaged encrypted-book probes. No hosted data used.

Create a submission UUID once and retain it through uncertain outcomes.
`Session::post` uses that UUID as the invoice ID. It checks company access,
reserves the SQLite writer before reading prior submissions or assigning
a number, and commits the invoice, item UUIDs, stock issues, collection
and ordered request together. An exact retry returns the original number.
Changing any request bytes requires a new submission. Amounts are paise;
the synthetic fixture uses whole units and supplied line totals.

## Replay on GitHub-hosted Desktop CI

- [Test first](https://github.com/pragyancreates/Shoppi-pc/actions/runs/51722064555)
  (`dd7fadc`): Windows and Linux both rejected `store-sale-setup` with
  exit 1 before the posting path existed.
- `racing_sales_share_only_identical_submissions` starts two independently
  authenticated connections together. Expect numbers 1 and 1, one linked
  sale, rejection of a changed quantity at equal total, rejection of the
  wrong company, then numbers 2 and 3 for distinct submissions.
- `tests/books.py` uses fresh directories, separate packaged processes and
  a new login on each reopen. Exit 42 before commit and SQLite `FULL`
  under a page limit must leave zero rows in all four tables. Exit 43
  after commit must leave one linked set. After retry every case must
  have invoice 1, ₹236 total, ₹36 collected, ₹200 due, and two units
  issued from five, with integrity and foreign keys intact.

## Results

[Desktop CI at 3b07d8f](https://github.com/pragyancreates/Shoppi-pc/actions/runs/51725609939):
Windows passed the race, rejection and reopen assertions above. Linux
passed the same assertions. Neither platform required a local exception.

## Scope

The fixture exercises the local sale boundary. The keyboard draft remains
separate. Production tax calculation, voucher and other workflow posting,
draft recovery, cloud transfer, and full web schema parity remain open.
The page limit simulates allocation failure. Physical disk exhaustion,
power loss and device checks remain pending on both platforms.
