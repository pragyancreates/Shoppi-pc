-- Disposable installation. Use the caller's grants and web RLS for all business operations.
begin;
-- Posting uses INSERT. Direct edits and deletes bypass accounting cleanup.
revoke update, delete, truncate on public.invoices, public.invoice_items
  from public, anon, authenticated;
create table public.pc_submissions (
  company_id uuid not null references public.companies,
  actor uuid not null default auth.uid(),
  submission uuid not null,
  command text not null,
  fingerprint bytea not null,
  result jsonb,
  primary key(company_id, actor, submission)
);
alter table public.pc_submissions enable row level security;
revoke all on public.pc_submissions from anon,authenticated;
grant select,insert,update(result) on public.pc_submissions to authenticated;
create policy own_submission on public.pc_submissions to authenticated
 using(actor=auth.uid() and company_id in (select company_id from public.user_profiles where id=auth.uid()))
 with check(actor=auth.uid() and company_id in (select company_id from public.user_profiles where id=auth.uid()));

create function public.pc_submit(destination uuid, submission_id uuid, operation text, body jsonb)
returns jsonb language plpgsql security invoker set search_path='' as $$
declare
  profile public.user_profiles;
  prior public.pc_submissions;
  fingerprint_bytes bytea := sha256(convert_to(body::text,'UTF8'));
  outcome jsonb;
  batch uuid;
  entity text;
  part jsonb;
begin
  select * into strict profile from public.user_profiles where id=auth.uid() and company_id=destination;
  if not exists(select from public.companies where id=destination and status='active')
    or (public.get_app_access_status()->>'maintenance_mode')::boolean is distinct from false
    or coalesce((to_jsonb(profile)->>'is_active')::boolean,true) is false
    or profile.role not in ('admin','inventor')
    or (operation in ('email','reverse','settings','tally','assign','remove') and profile.role<>'admin')
    then raise exception 'Company access denied'; end if;
  -- Compete on the same unique key as a late request. Either its transaction
  -- wins, or this tombstone prevents it committing after a negative answer.
  if operation='resolve' then
    insert into public.pc_submissions(company_id,submission,command,fingerprint,result)
      values(destination,submission_id,operation,fingerprint_bytes,'false') on conflict do nothing;
    select * into strict prior from public.pc_submissions
      where company_id=destination and actor=auth.uid() and submission=submission_id;
    return jsonb_build_object('saved',prior.command<>'resolve' and prior.result is not null);
  end if;
  insert into public.pc_submissions(company_id,submission,command,fingerprint)
    values(destination,submission_id,operation,fingerprint_bytes) on conflict do nothing;
  if not found then
    select * into strict prior from public.pc_submissions
      where company_id=destination and actor=auth.uid() and submission=submission_id;
    if prior.command<>operation or prior.fingerprint<>fingerprint_bytes or prior.result is null then raise exception 'Changed submission'; end if;
    return prior.result;
  end if;
  case operation
    when 'tally' then
      outcome := public.start_tally_import(body->>'hash','[]'::jsonb);
      batch := (outcome->>'batch_id')::uuid;
      if outcome->>'status'<>'completed' then
        if (outcome->>'resumed')::boolean then raise exception 'Unfinished import'; end if;
        foreach entity in array array['company','categories','items','parties','invoices','vouchers'] loop
          for part in select jsonb_agg(value order by ord) from jsonb_array_elements(body->'groups'->entity)
            with ordinality e(value,ord) group by (ord-1)/250 order by (ord-1)/250 loop
            perform public.stage_tally_import_rows(batch,entity,part);
          end loop;
        end loop;
      end if;
      outcome := public.commit_tally_import(batch);
    when 'movement' then
      outcome := to_jsonb(public.record_stock_movement_v2((body->>'item')::uuid,'adjusted',
        (body->>'delta')::numeric,body->>'reason',submission_id,submission_id));
    when 'sale' then
      outcome := public.create_sales_invoice_v2(body->'invoice',body->'lines',submission_id,submission_id);
    when 'receipt' then
      outcome := public.create_receipt_voucher_v2(body,submission_id,submission_id);
    when 'reverse' then
      outcome := public.delete_receipt_voucher((body->>'voucher')::uuid);
    when 'purchase' then
      outcome := public.create_purchase_order_v2(body->'order',body->'lines',submission_id,submission_id);
    when 'receive' then
      outcome := public.receive_purchase_order_v2((body->>'order')::uuid,body->'lines',submission_id,null,submission_id);
    when 'assign','remove' then
      outcome := public.pc_staff(destination,operation,body);
    when 'email' then
      if not exists(select from public.user_profiles where id=(body->>'staff')::uuid and company_id=destination)
        then raise exception 'Unknown staff'; end if;
      outcome := public.update_store_user_email((body->>'staff')::uuid,body->>'email');
    when 'settings' then
      update public.companies set name=body->>'name', state=body->>'state',state_code=body->>'code',
        onboarding_completed_at=coalesce(onboarding_completed_at,now()) where id=destination returning to_jsonb(id) into strict outcome;
    when 'supplier' then
      insert into public.parties(id,company_id,name,parent_group,party_type,phone)
        values(submission_id,destination,body->>'name','Sundry Creditors','supplier',body->>'phone')
        returning to_jsonb(id) into strict outcome;
    when 'item' then
      insert into public.stock_items(id,company_id,name,sku,category_id,selling_price,gst_rate)
        select submission_id,destination,body->>'name',body->>'sku',c.id,(body->>'price')::numeric,(body->>'gst')::numeric
        from public.categories c where c.company_id=destination and c.id=(body->>'category')::uuid and c.is_active
        returning to_jsonb(id) into strict outcome;
    else raise exception 'Unsupported company action';
  end case;
  if outcome is null or outcome->>'success'='false' then raise exception 'Rejected'; end if;
  update public.pc_submissions set result=outcome where company_id=destination and actor=auth.uid() and submission=submission_id;
  return outcome;
end $$;
revoke execute on function public.pc_submit from public,anon;
grant execute on function public.pc_submit to authenticated;
commit;
