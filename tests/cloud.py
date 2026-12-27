"""Only for an isolated Supabase CLI stack on the hosted runner."""
import json
from pathlib import Path
import time
import os
import subprocess
import urllib.request

base = "http://127.0.0.1:54321"
values = json.loads(subprocess.check_output(["npx", "--yes", "supabase", "status", "-o", "json"]))
assert values["API_URL"] == base
key = values["SERVICE_ROLE_KEY"]
users = {}
for name in ("admin", "staff", "suspended", "unassigned", "missing", "inactive", "south"):
    req = urllib.request.Request(base + "/auth/v1/admin/users", json.dumps(dict(
        email=name+"@example.org", password="synthetic-only-987", email_confirm=True)).encode(),
        {"Content-Type":"application/json", "apikey":key, "Authorization":"Bearer "+key})
    with urllib.request.urlopen(req) as response:
        users[name] = json.load(response)["id"]

sql = f"""
create table platform_admins(user_id uuid primary key);
alter table platform_admins enable row level security;
create table companies(id uuid primary key, name text, status text,state_code text default '18');
create table user_profiles(id uuid primary key, company_id uuid references companies, role text, is_active boolean default true, username text);
insert into companies values ('00000000-0000-4000-8000-000000000001','North','active'), ('00000000-0000-4000-8000-000000000002','South','active'), ('00000000-0000-4000-8000-000000000003','Closed','suspended');
insert into user_profiles values
('{users["admin"]}','00000000-0000-4000-8000-000000000001','admin',true), ('{users["staff"]}','00000000-0000-4000-8000-000000000002','inventor',true),
('{users["suspended"]}','00000000-0000-4000-8000-000000000003','admin',true), ('{users["unassigned"]}',null,'admin',true),
('{users["inactive"]}','00000000-0000-4000-8000-000000000002','admin',false);
insert into user_profiles values ('{users["south"]}','00000000-0000-4000-8000-000000000002','admin',true,'south');
update user_profiles set username='owner' where id='{users["admin"]}';
update user_profiles set username='staff' where id='{users["staff"]}';
alter table companies enable row level security;
alter table user_profiles enable row level security;
grant select on companies,user_profiles to authenticated;
create policy self on user_profiles for select to authenticated using(id=auth.uid());
create policy member on companies for select to authenticated using(id in (select company_id from user_profiles));
create function get_app_access_status() returns json language sql as $$ select json_build_object('maintenance_mode',false) $$;
notify pgrst,'reload schema';
"""
for table in ("company_presets company_custom_presets categories parties stock_items stock_movements "
              "invoices invoice_items invoice_item_serial_numbers vouchers receipt_allocations purchase_orders "
              "purchase_order_items purchase_order_receipts purchase_order_receipt_items tally_import_batches "
              "tally_import_staging").split():
    sql += f"create table public.{table}(company_id uuid); alter table public.{table} enable row level security;\n"
sql += Path("sql/staging.sql").read_text()
sql += Path("tests/cloud_company.sql").read_text()
sql += Path("sql/company.sql").read_text()
sql += f"""
insert into pc_stage.destinations values ('00000000-0000-4000-8000-000000000001','{users["admin"]}',20000000,1,true);
notify pgrst,'reload schema';
"""
subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "-h","127.0.0.1","-p","54322","-U","postgres"],
               input=sql, text=True, check=True, env={**os.environ, "PGPASSWORD":"postgres"})
time.sleep(2)
subprocess.run(["cargo","test","--locked","cloud::disposable_supabase","--","--exact"], check=True,
               env={**os.environ,"SHOPPI_DISPOSABLE":"1","SHOPPI_SUPABASE_KEY":values["ANON_KEY"]})
