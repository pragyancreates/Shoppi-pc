-- One mismatch is enough. The header is rounded to whole rupees on native bills.
SELECT 1 FROM posted_invoices p JOIN invoices i ON i.id=p.invoice
WHERE i.grand_total <> (SELECT CASE WHEN p.cashier='Tally' THEN sum(total)
    ELSE (sum(total)+50)/100*100 END FROM billed_lines WHERE invoice=i.id)
UNION ALL SELECT 1 FROM billed_lines l JOIN invoice_items i ON i.id=l.line
WHERE i.invoice_id<>l.invoice OR l.total<>l.taxable+l.cgst+l.sgst+l.igst
UNION ALL SELECT 1 FROM stock_issues s LEFT JOIN billed_lines l ON s.item_id=l.line
JOIN invoice_items i ON i.id=s.item_id
WHERE l.product IS NULL OR l.product<>s.product OR i.quantity<>CAST(s.units AS TEXT)
UNION ALL SELECT 1 FROM receipt_allocations a LEFT JOIN sales s ON s.invoice_id=a.invoice
WHERE a.invoice IS NOT NULL AND (s.buyer IS NULL OR a.buyer<>s.buyer)
   OR EXISTS(SELECT 1 FROM receipt_reversals WHERE receipt=a.receipt)
UNION ALL SELECT 1 FROM invoices i JOIN sales s ON s.invoice_id=i.id
WHERE i.grand_total-s.collected < (SELECT sum(amount) FROM receipt_allocations WHERE invoice=i.id)
UNION ALL SELECT 1 FROM receipt_allocations a LEFT JOIN opening_debts d ON d.buyer=a.buyer
WHERE a.invoice IS NULL GROUP BY a.buyer HAVING sum(a.amount)>coalesce(d.amount,0)
UNION ALL SELECT 1 FROM deliveries d
WHERE json_extract(request,'$[0]')<>number OR NOT EXISTS(
    SELECT 1 FROM purchase_versions v WHERE v.number=d.number AND v.revision=json_extract(d.request,'$[1]'))
    OR amount IS NOT (SELECT sum(json_extract(value,'$.qty')*json_extract(value,'$.cost'))
        FROM json_each(request,'$[2]'))
UNION ALL SELECT 1 FROM purchase_versions v
WHERE json_extract(snapshot,'$.number') IS NOT number OR json_extract(snapshot,'$.revision') IS NOT revision
UNION ALL SELECT 1 FROM posted_invoices GROUP BY lower(number) HAVING count(*)>1
LIMIT 1
