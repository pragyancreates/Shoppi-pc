# Customer accounts and documents

In Customers, search by name, phone or village. The purchase count and value describe purchases. Due includes unpaid opening debt and unpaid invoices. Expand the ledger beside Receive payment to inspect saved allocations. Admin can confirm a reversal there. This removes the receipt from active activity, releases invoice links and preserves the original request and a reversal record. An imported reference entry cannot reverse a local payment.

Daybook opens on the PC's local business date. Custom includes both endpoints. Search filters party, number or particulars in addition to the selected type. Debit and credit cover every matching row. Sales use the entire posted amount, even for a partial payment. A subsequent receipt is a separate credit. The statement preview and CSV include all pages. Use a new absolute local path outside Shoppi with a .csv or .pdf extension. Existing files are protected.

## Preview and print

Save & Print posts once and opens the committed invoice. Reopen it from Invoice history to print again. From a customer ledger, preview a receipt or outstanding statement. Use Paper preferences on this PC to choose invoice, receipt, statement and purchase order defaults independently. Open a saved purchase order and choose Preview purchase order to print the original quantities and quoted unit costs. Daybook always uses A4.

The app previews the document content. For paginated PDF or system print, install Chrome or Edge in a standard Windows program directory, or google-chrome or Chromium under /usr/bin on Linux. The renderer uses a separate temporary profile and local HTML with system fonts. Install fonts for the languages on the bill. Temporary render files contain document data until the browser exits. Close the print window after use. A crash can leave temporary files behind. Use synthetic books under [ADR 0001](adr/0001-desktop-baseline.md).

The sheet layouts target A4 and scaled A5. Rolls use 55 or 80 mm widths with 200 mm page segments. Match the driver paper, margins and scale in the system dialog. Check the destination and queue before retrying. Opening the dialog does not prove that anything printed. Cancel or close without recording a second sale. For direct thermal printing follow the setup below.

A reprint uses the original collected amount and invoice due. A new customer invoice records the prior balance from surviving sales, opening debt and allocated payments at posting time. The roll shows that balance and its sum with this invoice's original due. Walk-ins and older records without that context omit the pair. Stored tax totals take precedence over derived rates. Historical marks tax that cannot be assigned with confidence.

## Thermal printing on this PC

Open a saved invoice preview. Choose 55 mm or 80 mm, enter the exact installed queue name and choose Remember printer. Check the named destination on Print directly before sending. Changing width or queue requires another explicit selection. No print action posts an invoice. If the result is uncertain, inspect the queue and output before requesting another copy. A disconnected device can retain a queued job.

Direct output uses the same roll PDF as Save PDF. Linux needs CUPS lp and a queue supporting custom 55 × 200 or 80 × 200 mm media. Windows needs SumatraPDF installed under Program Files and a dedicated queue with the matching roll size configured in driver preferences. Print at actual size. System print remains available separately. A successful submission does not confirm physical output.

## Receipts and statements

From Preview payment choose Record payment, Save & Print receipt or Save & Print statement. The print actions open the committed result. Reopen receipt copies from the expanded customer ledger. They use the saved allocation and remaining amounts at collection. A statement shows only current unpaid amounts. Daybook marks imported receipt copies as references. They carry no live allocations.

## Purchases and Dashboard

Use N then P for a new order. Choose a supplier, optionally enter an expected date, and scan a barcode, SKU or model followed by Enter. Each repeat adds one. Pick among multiple matches. Use New item for an unknown code. Enter whole units and unit costs in rupees. Submit to assign a PO number. Use G then P to search by number or supplier and cycle status filters. Imported purchases are read only.

Open a submitted order to edit before the first delivery. To receive a shipment, replace the outstanding quantities with the units delivered, using zero for omitted rows. Enter actual unit costs. Each delivery records a Purchase credit and updates tracked units. Other items receive the cost only. Reopen after interruption and check outstanding quantities and Daybook before starting a new delivery. Cancellation retains receipts and stock.

Dashboard counts active tracked items using the company reorder point. Positive units through that point are low. Negative units have a separate alert. Select a metric for its items, an overdue order for its details or Restock to start a supplier order. Check the suggested quantity from company settings before submitting.
