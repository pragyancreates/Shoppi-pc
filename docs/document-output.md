# Customer accounts and documents

In Customers, search by name, phone or village. The purchase count and value describe purchases. Due includes unpaid opening debt and unpaid invoices. Expand the ledger beside Receive payment to inspect saved allocations. Admin can confirm a reversal there. This removes the receipt from active activity, releases invoice links and preserves the original request and a reversal record. An imported reference entry cannot reverse a local payment.

Daybook opens on the PC's local business date. Custom includes both endpoints. Search filters party, number or particulars in addition to the selected type. Debit and credit cover every matching row. Sales use the entire posted amount, even for a partial payment. A subsequent receipt is a separate credit. The statement preview and CSV include all pages. Use a new absolute local path outside Shoppi with a .csv or .pdf extension. Existing files are protected.

## Preview and print

Save & Print posts once and opens the committed invoice. Reopen it from Invoice history to print again. From a customer ledger, preview a receipt or outstanding statement. Use Paper preferences on this PC to choose invoice, receipt, statement and purchase order defaults independently. The order preference is available ahead of purchase order entry. Daybook always uses A4.

The app previews the document content. For paginated PDF or system print, install Chrome or Edge in a standard Windows program directory, or google-chrome or Chromium under /usr/bin on Linux. The renderer uses a separate temporary profile and local HTML with system fonts. Install fonts for the languages on the bill. Temporary render files contain document data until the browser exits. Close the print window after use. A crash can leave temporary files behind. Use synthetic books under [ADR 0001](adr/0001-desktop-baseline.md).

The sheet layouts target A4 and scaled A5. Rolls use 55 or 80 mm widths with 200 mm page segments. Match the driver paper, margins and scale in the system dialog. Check the destination and queue before retrying. Opening the dialog does not prove that anything printed. Cancel or close without recording a second sale. No direct printer submission is configured here.

A reprint uses the original collected amount and invoice due. A new customer invoice records the prior balance from surviving sales, opening debt and allocated payments at posting time. The roll shows that balance and its sum with this invoice's original due. Walk-ins and older records without that context omit the pair. Stored tax totals take precedence over derived rates. Historical marks tax that cannot be assigned with confidence.
