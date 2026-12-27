-- This adapter exists only for the synthetic minimal sales contract.
-- No pricing, tax or historical dates are inferred from missing source data.
create or replace function pc_stage.publish(company uuid, report jsonb)
returns void language plpgsql set search_path='' as $$
declare sale jsonb;
begin
    if report->'counts' - array['invoices','invoice_items','sales','stock_issues'] <> '{}'::jsonb
      or jsonb_array_length(report->'invoices') <> (report->'counts'->>'invoices')::int
      then raise exception 'Unsupported projection'; end if;
    for sale in select value from jsonb_array_elements(report->'invoices') loop
        insert into public.invoices(company_id,id,invoice_no,grand_total,balance_due)
          values(company,(sale->>'id')::uuid,'S/'||(sale->>'number'),(sale->>'total')::numeric/100,
            ((sale->>'total')::numeric-(sale->>'paid')::numeric)/100);
        insert into public.parties(company_id,id,party_type,current_balance)
          values(company,(sale->>'buyer')::uuid,'customer',((sale->>'total')::numeric-(sale->>'paid')::numeric)/100)
          on conflict(id) do update set current_balance=public.parties.current_balance+excluded.current_balance
            where public.parties.company_id=company;
        if not found then raise exception 'Foreign buyer'; end if;
        insert into public.vouchers(company_id,id,voucher_number,party_id,total_amount)
          values(company,(sale->>'id')::uuid,'S/'||(sale->>'number'),(sale->>'buyer')::uuid,
                 (sale->>'total')::numeric/100);
    end loop;
end $$;
