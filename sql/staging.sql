-- Apply only in a disposable Supabase database until cutover is reviewed.
-- Platform provisioning writes destinations. No store role can assign ownership.
begin;
create schema pc_stage;
revoke all on schema pc_stage from public, anon, authenticated;
create table pc_stage.destinations(
    company uuid primary key references public.companies(id),
    owner_id uuid not null references auth.users(id),
    capacity bigint not null check(capacity>0),
    version integer not null,
    enabled boolean not null default false
);
create table pc_stage.transfers(
    company uuid primary key references pc_stage.destinations,
    transfer uuid unique not null,
    manifest jsonb not null,
    content uuid
);
-- Existing transfers use their content ID as the first attempt ID.
create table pc_stage.rejections(
    transfer uuid primary key, company uuid not null, content uuid not null
);
create table pc_stage.parts(
    transfer uuid references pc_stage.transfers(transfer),
    part integer not null,
    payload bytea not null,
    primary key(transfer,part)
);

-- Written only by the trusted verifier. No client receives access to this schema.
create table pc_stage.reviews(
    transfer uuid primary key references pc_stage.transfers(transfer),
    manifest jsonb not null, report jsonb not null,
    outcome text check(outcome in ('active','rejected'))
);
-- A target-specific publisher must be installed separately after schema review.
create function pc_stage.publish(company uuid, report jsonb)
returns void language plpgsql set search_path='' as $$
begin
    raise exception 'Web publication contract unavailable';
end $$;

create function public.pc_transfer(destination uuid, transfer_id uuid, manifest jsonb,
                                   action text, part_no integer default null, data64 text default null, replaces uuid default null)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
    checked pc_stage.reviews;
    target pc_stage.destinations;
    saved pc_stage.transfers;
    replacing uuid;
    users jsonb;
    relation text;
    occupied boolean;
    part_bytes bytea;
    chunks integer;
    remaining integer;
    content_id uuid;
begin
    select * into strict target from pc_stage.destinations d
        where d.company=destination and d.owner_id=auth.uid() and d.enabled for update;
    if action in ('resolve','activate','status') and exists(
        select from pc_stage.rejections where company=destination and transfer=transfer_id) then
        select content into strict content_id from pc_stage.rejections
            where company=destination and transfer=transfer_id;
        return jsonb_build_object('transfer',transfer_id,'content',content_id,'state','rejected');
    end if;
    if action in ('resolve','activate','status') then
        select coalesce(t.content,t.transfer) into strict content_id from pc_stage.transfers t
            where t.company=destination and t.transfer=transfer_id;
        select r.* into strict checked from pc_stage.reviews r
          join pc_stage.transfers t using(transfer)
          where t.company=destination and t.transfer=transfer_id and t.manifest=r.manifest for update of r;
        if checked.outcome is not null then
            return jsonb_build_object('transfer',transfer_id,'content',content_id,'state',checked.outcome);
        end if;
        -- Serialize recovery with activation. A delayed request can never commit
        -- after the PC has been told it is safe to resume local writes.
        if action='resolve' then
            update pc_stage.reviews set outcome='rejected' where transfer=transfer_id;
            return jsonb_build_object('transfer',transfer_id,'content',content_id,'state','rejected');
        end if;
    end if;
    if target.version<>1 or (manifest->>'version')::int is distinct from 1
       or (manifest->>'destination')::uuid is distinct from destination
       or (manifest->>'bytes')::bigint not between 1 and target.capacity
       or manifest->>'bytes' is null or transfer_id is null
       or (public.get_app_access_status()->>'maintenance_mode')::boolean is distinct from false
       or not exists(select 1 from public.companies c join public.user_profiles p on p.company_id=c.id
                     where c.id=destination and c.status='active' and p.id=auth.uid() and p.role='admin')
       then raise exception 'Destination unavailable'; end if;
    chunks := jsonb_array_length(manifest->'parts');
    if chunks is distinct from ((manifest->>'bytes')::bigint+65535)/65536
       then raise exception 'Invalid batch count'; end if;
    foreach relation in array array['company_presets','company_custom_presets','categories','parties',
        'stock_items','stock_movements','invoices','invoice_items','invoice_item_serial_numbers',
        'vouchers','receipt_allocations','purchase_orders','purchase_order_items','purchase_order_receipts',
        'purchase_order_receipt_items','tally_import_batches','tally_import_staging'] loop
        if action='activate' then
            execute format('lock table public.%I in share row exclusive mode',relation);
        end if;
        execute format('select exists(select 1 from public.%I where company_id=$1)',relation)
            into occupied using destination;
        if occupied then raise exception 'Destination is not empty'; end if;
    end loop;
    if action='activate' then
        lock table public.user_profiles in share mode;
        perform 1 from auth.users u join public.user_profiles p on p.id=u.id
          where p.company_id=destination for share of u;
    end if;
    select jsonb_object_agg(p.username, jsonb_build_object('id',p.id,'role',p.role,'owner',p.id=target.owner_id))
        into users from public.user_profiles p join auth.users u on u.id=p.id
        where p.company_id=destination and coalesce((to_jsonb(p)->>'is_active')::boolean,true)
        and u.email_confirmed_at is not null
        and (u.banned_until is null or u.banned_until<now()) and u.deleted_at is null;
    if users is null or (select count(*) from public.user_profiles where company_id=destination)
            <> (select count(*) from jsonb_object_keys(users))
        or (select jsonb_object_agg(key,value-'id') from jsonb_each(users)) is distinct from manifest->'staff'
        then raise exception 'Verify staff assignments'; end if;
    select * into saved from pc_stage.transfers where company=destination;
    if action='review' and coalesce(saved.content,saved.transfer)=transfer_id
       and saved.manifest=(manifest || jsonb_build_object('users',users)) then
        transfer_id := saved.transfer;
    end if;
    if action='retry' then
        if saved.transfer is distinct from transfer_id or saved.manifest is distinct from manifest
           or manifest->'users' is distinct from users
           or not exists(select from pc_stage.reviews r where r.transfer=transfer_id and r.outcome='rejected' and r.manifest=saved.manifest)
           then raise exception 'Review the current rejection before retrying'; end if;
        insert into pc_stage.rejections values(transfer_id,destination,coalesce(saved.content,transfer_id));
        delete from pc_stage.reviews where transfer=transfer_id;
        delete from pc_stage.parts where transfer=transfer_id;
        update pc_stage.transfers set content=coalesce(content,transfer), transfer=gen_random_uuid()
            where company=destination returning transfer into transfer_id;
        return jsonb_build_object('attempt',transfer_id,'next',0,'complete',false);
    end if;
    if saved.transfer is not null and (saved.transfer<>transfer_id or saved.manifest<>(manifest || jsonb_build_object('users',users))) then
        if saved.transfer=transfer_id or action not in ('review','begin')
           or saved.manifest->>'source' is distinct from manifest->>'source'
           or exists(select from pc_stage.reviews where transfer=saved.transfer and outcome='active')
           then raise exception 'Different transfer already staged'; end if;
        replacing := saved.transfer;
    end if;
    if action in ('activate','status') then
        if checked.report->>'transfer' is distinct from transfer_id::text
           or coalesce(checked.report->>'content',checked.report->>'transfer') is distinct from coalesce(saved.content,saved.transfer)::text
           or checked.report->'counts' is distinct from manifest->'counts'
           or (select jsonb_agg(encode(sha256(payload),'hex') order by part)
               from pc_stage.parts where transfer=transfer_id) is distinct from manifest->'parts'
           then raise exception 'Transfer differs from reviewed stream'; end if;
        if action='status' then
            return jsonb_build_object('transfer',transfer_id,'content',content_id,'state','verified','counts',checked.report->'counts');
        end if;
        begin
            perform pc_stage.publish(destination,checked.report);
            update pc_stage.reviews set outcome='active' where transfer=transfer_id;
            return jsonb_build_object('transfer',transfer_id,'content',content_id,'state','active');
        exception when others then
            update pc_stage.reviews set outcome='rejected' where transfer=transfer_id;
            return jsonb_build_object('transfer',transfer_id,'content',content_id,'state','rejected','code',sqlstate);
        end;
    end if;
    if action='review' then
        return jsonb_build_object('users',users,'capacity',target.capacity,'destination',destination,
            'attempt',transfer_id,'rejected',exists(select from pc_stage.reviews r where r.transfer=transfer_id and r.outcome='rejected'),
            'replace',replacing,'verified',exists(select from pc_stage.reviews r where r.transfer=transfer_id and r.outcome is null));
    end if;
    if exists(select from pc_stage.rejections where transfer=transfer_id)
       or exists(select from pc_stage.reviews where transfer=transfer_id and outcome is not null)
       then raise exception 'Attempt closed'; end if;
    if action='begin' and manifest->'users' is distinct from users then
        raise exception 'Reviewed mapping changed';
    end if;
    if action='begin' then
        -- Supersede only the exact unactivated snapshot reviewed by the owner.
        if replacing is not null then
            if replaces is distinct from replacing then raise exception 'Review changed source'; end if;
            insert into pc_stage.rejections select replacing,destination,coalesce(saved.content,replacing)
                where exists(select from pc_stage.reviews where transfer=replacing and outcome='rejected');
            delete from pc_stage.reviews where transfer=replacing;
            delete from pc_stage.parts where transfer=replacing;
            delete from pc_stage.transfers where transfer=replacing;
        end if;
        insert into pc_stage.transfers values(destination,transfer_id,manifest || jsonb_build_object('users',users),transfer_id)
            on conflict(company) do nothing;
    elsif action='part' and saved.transfer=transfer_id and part_no between 0 and chunks-1 then
        part_bytes := decode(data64,'base64');
        if octet_length(part_bytes)<>least(65536,(manifest->>'bytes')::bigint-part_no::bigint*65536)
           or encode(sha256(part_bytes),'hex') is distinct from (manifest->'parts'->>part_no)
           then raise exception 'Batch differs from manifest'; end if;
        insert into pc_stage.parts values(transfer_id,part_no,part_bytes) on conflict do nothing;
        if not exists(select 1 from pc_stage.parts where transfer=transfer_id and part=part_no and payload=part_bytes)
           then raise exception 'Batch conflict'; end if;
    else raise exception 'Invalid transfer operation';
    end if;
    select min(n) into remaining from generate_series(0,chunks-1) n
        where not exists(select 1 from pc_stage.parts where transfer=transfer_id and part=n);
    return jsonb_build_object('next',coalesce(remaining,chunks),'complete',remaining is null);
end $$;
revoke execute on function public.pc_transfer from public,anon;
grant execute on function public.pc_transfer to authenticated;
commit;
-- Only attach an already verified, unassigned Supabase identity. Never move an
-- existing company profile, assign the platform owner, or delete an auth user.
begin;
create function public.pc_staff(destination uuid, action text, details jsonb)
returns jsonb language plpgsql security definer set search_path='' as $$
declare
  owner_id uuid;
  person uuid;
  account_name text := lower(trim(details->>'username'));
  staff_role text := lower(trim(details->>'role'));
begin
  select d.owner_id into strict owner_id from pc_stage.destinations d
    join public.companies c on c.id=d.company and c.status='active'
    join public.user_profiles p on p.company_id=d.company and p.id=auth.uid() and p.role='admin'
    where d.company=destination and coalesce((to_jsonb(p)->>'is_active')::boolean,true)
    for update of d;
  if (public.get_app_access_status()->>'maintenance_mode')::boolean is distinct from false then
    raise exception 'Unavailable';
  end if;
  if action='assign' and staff_role in ('admin','inventor') and length(account_name)>0 then
    select id into strict person from auth.users where lower(email)=lower(trim(details->>'email'))
       and deleted_at is null and email_confirmed_at is not null
       and (banned_until is null or banned_until<now()) for update;
    if person in (owner_id,auth.uid()) or exists(select from public.platform_admins where user_id=person)
       or exists(select from public.user_profiles where id=person)
       or exists(select from public.user_profiles where company_id=destination and lower(username)=account_name)
       then raise exception 'Protected account'; end if;
    insert into public.user_profiles(id,company_id,username,email,role)
       values(person,destination,account_name,lower(trim(details->>'email')),staff_role);
  elsif action='remove' then
    delete from public.user_profiles where company_id=destination and id=(details->>'staff')::uuid
      and id not in (owner_id,auth.uid()) returning id into strict person;
  else raise exception 'Unknown action'; end if;
  return jsonb_build_object('id',person);
end $$;
revoke execute on function public.pc_staff from public,anon;
grant execute on function public.pc_staff to authenticated;
commit;
