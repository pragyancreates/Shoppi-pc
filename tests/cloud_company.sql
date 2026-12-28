-- Synthetic subset of business-v1. The web migration chain is incomplete.
-- No real project URLs, users, tokens or data belong in this fixture.
alter table companies add column state text, add column onboarding_completed_at timestamptz;
alter table user_profiles add column email text;
alter table parties add column id uuid primary key, add column name text, add column phone text,
  add column parent_group text, add column party_type text, add column current_balance numeric(15,2) default 0;
alter table categories add column id uuid primary key, add column name text, add column slug text, add column is_active boolean default true;
alter table stock_items add column id uuid primary key, add column name text, add column sku text,
  add column category_id uuid, add column selling_price numeric(15,2), add column gst_rate numeric(5,2),
  add column current_stock numeric default 0, add column status text default 'active',
  add column is_stock_tracked boolean default true, add column unit text default 'Nos', add column hsn_sac text;
alter table stock_movements add column id uuid primary key, add column item_id uuid, add column quantity_delta numeric;
alter table invoices add column id uuid primary key, add column invoice_no text, add column invoice_date date,
  add column grand_total numeric(15,2), add column balance_due numeric(15,2), add column taxable_subtotal numeric(15,2),
  add column cgst_total numeric(15,2), add column sgst_total numeric(15,2), add unique(company_id,invoice_no);
alter table invoice_items add column invoice_id uuid references invoices(id), add column quantity numeric;
alter table vouchers add column id uuid primary key, add column voucher_number text, add column voucher_date date,
  add column party_id uuid, add column party_name text, add column total_amount numeric(15,2), add column voucher_type text;
alter table purchase_orders add column id uuid primary key, add column po_number text, add column supplier_name text,
  add column total_cost numeric,add column status text;
alter table purchase_order_items add column id uuid primary key,add column purchase_order_id uuid,
  add column item_id uuid,add column item_name text,add column quantity_ordered numeric,add column quantity_received numeric default 0;

create function public.get_auth_company_id() returns uuid language sql stable as $$
  select company_id from public.user_profiles where id=auth.uid() and is_active
$$;
do $$
declare t text;
begin
  foreach t in array array['parties','stock_items','stock_movements','categories','invoices','invoice_items','vouchers','purchase_orders','purchase_order_items'] loop
    execute format('grant select,insert,update,delete on public.%I to authenticated',t);
    execute format('create policy tenant on public.%I to authenticated using(company_id=public.get_auth_company_id()) with check(company_id=public.get_auth_company_id())',t);
  end loop;
end $$;
grant update on companies to authenticated;
create policy company_admin on companies for update to authenticated using(id=public.get_auth_company_id()
    and exists(select from user_profiles where id=auth.uid() and role='admin'));
insert into categories(company_id,id,name,slug) values('00000000-0000-4000-8000-000000000002',gen_random_uuid(),'General','general');
insert into parties(company_id,id,name,party_type,current_balance) values('00000000-0000-4000-8000-000000000002',gen_random_uuid(),'Mira','customer',100);

create function record_stock_movement_v2(item uuid,kind text,delta numeric,notes text,ref uuid,movement uuid)
returns numeric language plpgsql set search_path=public,pg_temp as $$
declare units numeric;
begin
  update public.stock_items set current_stock=current_stock+delta where id=item and current_stock+delta>=0 returning current_stock into strict units;
  insert into public.stock_movements values(public.get_auth_company_id(),movement,item,delta);
  return units;
end $$;

create function create_sales_invoice_v2(header jsonb, lines jsonb, ref uuid, invoice uuid) returns jsonb language plpgsql set search_path=public,pg_temp as $$
declare line jsonb:=lines->0; due numeric:=(header->>'grand_total')::numeric-(header->>'amount_paid')::numeric;
begin
  if due<0 then raise exception 'Excess payment'; end if;
  if due>0 then
    update parties set current_balance=current_balance+due where id=(header->>'party_id')::uuid and party_type='customer';
    if not found then raise exception 'Unknown buyer'; end if;
  end if;
  insert into public.invoices values(public.get_auth_company_id(),invoice,header->>'invoice_no',(header->>'invoice_date')::date,
    (header->>'grand_total')::numeric,due,(header->>'taxable_subtotal')::numeric,(header->>'cgst_total')::numeric,(header->>'sgst_total')::numeric);
  insert into public.invoice_items select public.get_auth_company_id(),invoice,(value->>'quantity')::numeric
    from jsonb_array_elements(lines);
  perform public.record_stock_movement_v2((line->>'item_id')::uuid,'shipped',-(line->>'quantity')::numeric,'Sale',ref,invoice);
  return jsonb_build_object('invoice_id',invoice);
end $$;

create function create_receipt_voucher_v2(body jsonb,ref uuid,voucher uuid) returns jsonb language plpgsql set search_path=public,pg_temp as $$
declare customer public.parties;
begin
  update public.parties set current_balance=current_balance-(body->>'amount')::numeric
    where id=(body->>'party_id')::uuid returning * into strict customer;
  insert into public.vouchers values(customer.company_id,voucher,'R1',(body->>'receipt_date')::date,customer.id,customer.name,(body->>'amount')::numeric,'Receipt');
  return jsonb_build_object('voucher_id',voucher);
end $$;

create function delete_receipt_voucher(voucher uuid) returns jsonb language plpgsql set search_path=public,pg_temp as $$
declare receipt public.vouchers;
begin
  if not exists(select from user_profiles where id=auth.uid() and role='admin') then raise exception 'admin only'; end if;
  delete from public.vouchers where id=voucher returning * into strict receipt;
  update public.parties set current_balance=current_balance+receipt.total_amount where id=receipt.party_id;
  return jsonb_build_object('success',true);
end $$;

create function create_purchase_order_v2(header jsonb, lines jsonb, ref uuid, po uuid) returns jsonb language plpgsql set search_path=public,pg_temp as $$
declare line jsonb:=lines->0; qty numeric:=(line->>'quantity_ordered')::numeric; supplier text; product public.stock_items;
begin
  select name into strict supplier from parties where id=(header->>'supplier_id')::uuid;
  select * into strict product from stock_items where id=(line->>'item_id')::uuid;
  insert into purchase_orders values(product.company_id,po,'PO1',supplier,qty*(line->>'unit_cost')::numeric,'submitted');
  insert into purchase_order_items values(product.company_id,gen_random_uuid(),po,product.id,product.name,qty,0);
  return jsonb_build_object('id',po);
end $$;
create function receive_purchase_order_v2(po uuid, lines jsonb, ref uuid,notes text, receipt uuid) returns jsonb language plpgsql set search_path=public,pg_temp as $$
declare line jsonb:=lines->0; qty numeric:=(line->>'quantity')::numeric; product uuid;
begin
  update purchase_order_items set quantity_received=quantity_received+qty where purchase_order_id=po
    and id=(line->>'purchase_order_item_id')::uuid and qty+quantity_received<=quantity_ordered returning item_id into strict product;
  perform public.record_stock_movement_v2(product,'received',qty,notes,ref,receipt);
  return jsonb_build_object('id',receipt);
end $$;

create function fixture_admin_company() returns uuid language sql security definer stable set search_path='' as $$
    select company_id from public.user_profiles where id=auth.uid() and role='admin' and is_active
$$;
create policy staff_directory on user_profiles for select to authenticated using(company_id=public.fixture_admin_company());

-- Stand-in for the hosted email RPC, limited to the throwaway fixture.
create function public.update_store_user_email(p_user_id uuid,p_new_email text)
returns jsonb language plpgsql security definer set search_path='' as $$
begin
  update public.user_profiles set email=p_new_email where id=p_user_id and company_id=public.fixture_admin_company()
    and not exists(select from pc_stage.destinations d where d.owner_id=p_user_id);
  if not found then raise exception 'Protected profile'; end if;
  update auth.users set email=p_new_email where id=p_user_id;
  return jsonb_build_object('success',true);
end $$;
revoke all on function public.update_store_user_email from public,anon;
grant execute on function public.update_store_user_email to authenticated;

-- Keep the submitted groups so the client can compare them to the local XML fixture.
alter table tally_import_batches add column id uuid primary key default gen_random_uuid(),
  add column digest text, add column groups jsonb default '{}', add column completed boolean default false,
  add unique(company_id,digest);
grant select,insert,update on tally_import_batches to authenticated;
create policy batch_admin on tally_import_batches to authenticated
  using(company_id=public.fixture_admin_company()) with check(company_id=public.fixture_admin_company());
create function start_tally_import(key_hash text, sources jsonb) returns jsonb language plpgsql as $$
declare record_batch public.tally_import_batches;
begin
  insert into public.tally_import_batches(company_id,digest) values(public.get_auth_company_id(),key_hash)
    on conflict(company_id,digest) do update set digest=excluded.digest returning * into strict record_batch;
  return jsonb_build_object('batch_id',record_batch.id,'status',case when record_batch.completed then 'completed' else 'new' end);
end $$;
create function stage_tally_import_rows(batch_id uuid, entity text, part jsonb) returns void language sql as $$
  update public.tally_import_batches set groups=jsonb_set(groups,array[entity],coalesce(groups->entity,'[]') || part)
    where id=batch_id and not completed
$$;
create function commit_tally_import(batch_id uuid) returns jsonb language sql as $$
  update public.tally_import_batches set completed=true where id=batch_id returning jsonb_build_object('success',true)
$$;
