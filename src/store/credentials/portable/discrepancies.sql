-- One mismatch is enough. The header is rounded to whole rupees on native bills.
WITH imports AS (
    SELECT l.invoice, json_extract(v.value,'$.adjust') adjustment,
        json_extract(v.value,'$.total') total, json_extract(v.value,'$.number') number
    FROM tally_batches t, json_each(CAST(t.payload AS TEXT),'$.vouchers') v
    JOIN invoice_links l ON l.source=json_extract(v.value,'$.guid') AND l.kind='import'
    WHERE json_extract(v.value,'$.kind')='Sales'
)
SELECT 'Invoice rounding or Tally adjustment differs' FROM posted_invoices p
JOIN invoices i ON i.id=p.invoice LEFT JOIN imports m ON m.invoice=p.invoice
WHERE i.grand_total IS NOT (SELECT CASE WHEN m.invoice IS NOT NULL THEN sum(total)+m.adjustment
    ELSE (sum(total)+50)/100*100 END FROM billed_lines WHERE invoice=i.id)
    OR (m.invoice IS NOT NULL AND (m.total IS NOT i.grand_total OR m.number IS NOT p.number))
UNION ALL SELECT 'Line total mismatch' FROM billed_lines l JOIN invoice_items i ON i.id=l.line
WHERE i.invoice_id<>l.invoice OR l.total<>l.taxable+l.cgst+l.sgst+l.igst
UNION ALL SELECT 'Stock issue mismatch' FROM stock_issues s LEFT JOIN billed_lines l ON s.item_id=l.line
JOIN invoice_items i ON i.id=s.item_id
WHERE l.product IS NULL OR l.product<>s.product OR i.quantity<>CAST(s.units AS TEXT)
UNION ALL SELECT 'Allocation owner mismatch' FROM receipt_allocations a LEFT JOIN sales s ON s.invoice_id=a.invoice
WHERE a.invoice IS NOT NULL AND (s.buyer IS NULL OR a.buyer<>s.buyer)
   OR EXISTS(SELECT 1 FROM receipt_reversals WHERE receipt=a.receipt)
UNION ALL SELECT 'Overpaid invoice mismatch' FROM invoices i JOIN sales s ON s.invoice_id=i.id
WHERE i.grand_total-s.collected < (SELECT sum(amount) FROM receipt_allocations WHERE invoice=i.id)
UNION ALL SELECT 'Opening debt mismatch' FROM receipt_allocations a LEFT JOIN opening_debts d ON d.buyer=a.buyer
WHERE a.invoice IS NULL GROUP BY a.buyer HAVING sum(a.amount)>coalesce(d.amount,0)
UNION ALL SELECT 'Delivery mismatch' FROM deliveries d
WHERE json_extract(request,'$[0]')<>number OR NOT EXISTS(
    SELECT 1 FROM purchase_versions v WHERE v.number=d.number AND v.revision=json_extract(d.request,'$[1]'))
    OR amount IS NOT (SELECT sum(json_extract(value,'$.qty')*json_extract(value,'$.cost'))
        FROM json_each(request,'$[2]'))
UNION ALL SELECT 'Order version mismatch' FROM purchase_versions v
WHERE json_extract(snapshot,'$.number') IS NOT number OR json_extract(snapshot,'$.revision') IS NOT revision
UNION ALL SELECT 'Invoice number mismatch' FROM posted_invoices GROUP BY lower(number) HAVING count(*)>1
UNION ALL SELECT 'Deleted invoice mismatch' FROM posted_invoices p JOIN deleted_invoices d ON p.number=d.number OR p.invoice=d.invoice
UNION ALL SELECT 'Import provenance mismatch' FROM sales s WHERE length(s.request)=0 AND (NOT EXISTS(SELECT 1 FROM imports WHERE invoice=s.invoice_id) OR NOT EXISTS(
    SELECT 1 FROM invoice_links l JOIN tally_sources t ON t.guid=l.source AND t.record_id=l.invoice
    WHERE l.invoice=s.invoice_id AND l.kind='import'))
UNION ALL SELECT 'Buyer mismatch' FROM sales s WHERE buyer<>'' AND NOT EXISTS(SELECT 1 FROM buyer_profiles b WHERE b.id=s.buyer)
UNION ALL SELECT 'Receipt voucher mismatch' FROM customer_receipts r LEFT JOIN receipt_vouchers v ON v.receipt=r.id
WHERE v.receipt IS NULL OR v.sequence<1 OR v.number<>'RCPT/'||replace(v.business_date,'-','')||'/'||printf('%03d',v.sequence)
    OR v.amount IS NOT json_extract(CAST(r.request AS TEXT),'$.plan.amount')
    OR r.buyer IS NOT json_extract(CAST(r.request AS TEXT),'$.plan.buyer')
    OR v.method IS NOT json_extract(CAST(r.request AS TEXT),'$.method')
    OR v.note IS NOT json_extract(CAST(r.request AS TEXT),'$.note')
UNION ALL SELECT 'Allocation amount mismatch' FROM receipt_allocations a JOIN customer_receipts r ON r.id=a.receipt
WHERE a.amount IS NOT json_extract(CAST(r.request AS TEXT),'$.plan.parts['||a.position||'].amount')
    OR a.invoice IS NOT json_extract(CAST(r.request AS TEXT),'$.plan.parts['||a.position||'].invoice')
LIMIT 1
