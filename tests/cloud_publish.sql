-- Disposable web schema only. Keep full verified rows in the private report.
-- The public projections cover the fields available on this test stack.
create or replace function pc_stage.publish(company uuid, report jsonb)
returns void language plpgsql set search_path='' as $$
declare g jsonb := report->'groups';
begin
    insert into public.stock_items(company_id,id,name,sku,selling_price,gst_rate,current_stock,
                                  status,is_stock_tracked,hsn_sac)
        select company,i.id,i.name,i.sku,i.price/100,i.gst/100,coalesce(b.units,i.opening),
            case when i.archived=1 then 'archived' else 'active' end,i.kind='Tracked',i.code
        from jsonb_to_recordset(g->'stock_items') i(id uuid,name text,sku text,price numeric,
            gst numeric,opening numeric,archived int,kind text,code text)
        left join jsonb_to_recordset(g->'balances') b(item uuid,units numeric) on b.item=i.id;

    insert into public.invoices(company_id,id,invoice_no,invoice_date,grand_total,balance_due,
                                taxable_subtotal,cgst_total,sgst_total)
        select company,i.id,coalesce(p.number,'S/'||i.number),p.business_date,i.total/100,
            (i.total-i.paid-coalesce(a.amount,0))/100,p.taxable/100,p.cgst/100,p.sgst/100
        from jsonb_to_recordset(report->'invoices') i(id uuid,number bigint,total numeric,paid numeric)
        left join jsonb_to_recordset(g->'posted_invoices') p(invoice uuid,number text,business_date date,
            taxable numeric,cgst numeric,sgst numeric) on p.invoice=i.id
        left join (select invoice,sum(amount) amount from jsonb_to_recordset(g->'receipt_allocations')
            x(invoice uuid,amount numeric) group by invoice) a on a.invoice=i.id;
    if (select count(*) from public.invoices where company_id=company)<>(report->'counts'->>'invoices')::int
        or exists(select from public.invoices where company_id=company and balance_due<0)
        then raise exception 'Invoice mismatch'; end if;

    insert into public.vouchers(company_id,id,voucher_number,voucher_date,party_id,total_amount)
        select company,i.id,i.invoice_no,i.invoice_date,nullif(s.buyer,'')::uuid,i.grand_total
        from public.invoices i join jsonb_to_recordset(report->'invoices') s(id uuid,buyer text) using(id)
        where i.company_id=company;
    insert into public.parties(company_id,id,name,phone,party_type,current_balance)
        with buyers as (select * from jsonb_to_recordset(g->'buyer_profiles') b(id uuid,name text,phone text)),
        dues as (select nullif(s.buyer,'')::uuid id,sum(i.balance_due) due
            from public.invoices i join jsonb_to_recordset(report->'invoices') s(id uuid,buyer text) using(id)
            where i.company_id=company and s.buyer<>'' group by 1),
        opening as (select buyer id,amount/100 debt from jsonb_to_recordset(g->'opening_debts')
            o(buyer uuid,amount numeric)),
        paid as (select buyer id,sum(amount)/100 credit from jsonb_to_recordset(g->'receipt_allocations')
            a(invoice uuid,buyer uuid,amount numeric) where invoice is null group by buyer)
        select company,id,name,phone,'customer',coalesce(due,0)+coalesce(debt,0)-coalesce(credit,0)
            from buyers full join dues using(id) left join opening using(id) left join paid using(id);
    insert into public.parties(company_id,id,name,party_type)
        select company,id,name,'supplier' from jsonb_to_recordset(g->'suppliers') s(id uuid,name text);
    insert into public.vouchers(company_id,id,voucher_number,voucher_date,party_id,party_name,total_amount)
        select company,v.id,v.number,v.business_date,p.supplier,v.party,greatest(v.debit,v.credit)/100
        from jsonb_to_recordset(g->'reference_vouchers') v(id uuid,number text,business_date date,party text,kind text,debit numeric,credit numeric)
        left join jsonb_to_recordset(g->'purchase_suppliers') p(voucher uuid,supplier uuid) on p.voucher=v.id
        where v.kind='Purchase';
    insert into public.purchase_orders(company_id,id,po_number,supplier_name,status,total_cost)
        select company,md5(company::text||o.number)::uuid,o.number,doc->>'party',doc->>'status',
            (select sum((l->>'qty')::numeric*(l->>'cost')::numeric)/100 from jsonb_array_elements(doc->'lines') l)
        from (select distinct on (number) number,snapshot::jsonb doc
              from jsonb_to_recordset(g->'purchase_versions') p(number text,revision int,snapshot text)
              order by number,revision desc) o;
    insert into public.vouchers(company_id,id,voucher_number,voucher_date,party_name,total_amount)
        select company,md5(company::text||voucher)::uuid,voucher,day,supplier,amount/100
        from jsonb_to_recordset(g->'deliveries') d(voucher text,day date,supplier text,amount numeric);
end $$;
