"""Only for an isolated Supabase CLI stack on the hosted runner."""
import json
from pathlib import Path
import time
import tempfile
import os
import subprocess
import urllib.request

base = "http://127.0.0.1:54321"
values = json.loads(subprocess.check_output(["npx", "--yes", "supabase", "status", "-o", "json"]))
assert values["API_URL"] == base
key = values["SERVICE_ROLE_KEY"]
users = {}
for name in ("admin", "staff", "suspended", "unassigned", "missing", "inactive", "south", "manager", "clerk", "year"):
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
insert into user_profiles values
('{users["manager"]}','00000000-0000-4000-8000-000000000001','admin',true,'manager'),
('{users["clerk"]}','00000000-0000-4000-8000-000000000001','inventor',true,'clerk');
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
sql += Path("tests/cloud_publish.sql").read_text()
sql += f"""
insert into companies(id,name,status) values ('00000000-0000-4000-8000-000000000004','Year','active');
insert into user_profiles(id,company_id,role,is_active,username) values
 ('{users["year"]}','00000000-0000-4000-8000-000000000004','admin',true,'owner');
insert into pc_stage.destinations values ('00000000-0000-4000-8000-000000000004','{users["year"]}',20000000,1,true);
insert into pc_stage.destinations values ('00000000-0000-4000-8000-000000000001','{users["admin"]}',20000000,1,true);
insert into pc_stage.destinations values ('00000000-0000-4000-8000-000000000002','{users["south"]}',20000000,1,true);
notify pgrst,'reload schema';
"""
subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "-h","127.0.0.1","-p","54322","-U","postgres"],
               input=sql, text=True, check=True, env={**os.environ, "PGPASSWORD":"postgres"})
time.sleep(2)
with tempfile.TemporaryDirectory() as data:
    import sys
    import psycopg
    sys.path.insert(0, str(Path("sql").resolve()))
    from reconcile import reconcile
    from concurrent.futures import ThreadPoolExecutor
    from psycopg.types.json import Jsonb
    from uuid import uuid4

    connection = "host=127.0.0.1 port=54322 user=postgres password=postgres dbname=postgres"

    def contend(first, actor, statement, args):
        # Hold the first RPC open until PostgreSQL observes the other session
        # waiting on its lock. A timing delay alone cannot prove contention.
        with psycopg.connect(connection) as other, ThreadPoolExecutor(max_workers=1) as workers:
            other.execute("set local statement_timeout='15s'")
            other.execute("select set_config('request.jwt.claim.sub',%s,true)", (users[actor],))
            waiting = workers.submit(other.execute, statement, args)
            try:
                deadline = time.monotonic() + 10
                while not first.execute("select pg_backend_pid()=any(pg_blocking_pids(%s))",
                                        (other.info.backend_pid,)).fetchone()[0]:
                    assert not waiting.done() and time.monotonic() < deadline
                    time.sleep(.02)
            finally:
                first.commit()
            try:
                waiting.result()
            except psycopg.errors.RaiseException:
                other.rollback()
            else:
                raise AssertionError("A stale request committed")


    def exercise(phase):
        case = (["portable_year_restores_every_invoice_and_stock_entry"] if phase == "year-build"
                else ["cloud::disposable_supabase","--","--exact"])
        subprocess.run(["cargo","test","--locked",*case], check=True,
                       env={**os.environ,"SHOPPI_DISPOSABLE":"1","SHOPPI_SUPABASE_KEY":values["ANON_KEY"],
                            "XDG_DATA_HOME":data, "SHOPPI_PHASE":phase})

    exercise("stage")
    with psycopg.connect(connection) as db:
        db.execute("select set_config('request.jwt.claim.sub',%s,true)", (users["staff"],))
        company = "00000000-0000-4000-8000-000000000002"
        buyer, balance = db.execute("select id,current_balance from parties where company_id=%s limit 1",
                                    (company,)).fetchone()
        key_id = uuid4()
        submit = "select public.pc_submit(%s,%s,%s,%s)"
        assert db.execute(submit, (company, key_id, "resolve", Jsonb({}))).fetchone()[0] == {"saved": False}
        receipt = Jsonb(dict(party_id=str(buyer), receipt_date="2025-01-02", amount=10, payment_mode="Cash"))
        contend(db, "staff", submit, (company, key_id, "receipt", receipt))
        assert db.execute("select current_balance from parties where id=%s", (buyer,)).fetchone() == (balance,)
        assert not db.execute("select from vouchers where id=%s", (key_id,)).fetchall()
    subprocess.run(["cargo","build","--locked","--features","verifier"], check=True)
    with psycopg.connect("host=127.0.0.1 port=54322 user=postgres password=postgres dbname=postgres") as db:
        with db.transaction(force_rollback=True):
            db.execute("""insert into invoices(company_id,id,grand_total)
                          select company_id,gen_random_uuid(),123 from user_profiles where id=%s""", (users["admin"],))
            db.execute("insert into invoice_items select company_id,id,1 from invoices where grand_total=123")
            db.execute("set local role authenticated")
            for actor in ("admin", "clerk"):
                db.execute("select set_config('request.jwt.claim.sub',%s,true)", (users[actor],))
                for table, column in (("invoices", "grand_total"), ("invoice_items", "quantity")):
                    assert db.execute(f"select {column} from {table}").fetchone()
                    for statement in (f"update {table} set {column}=0", f"delete from {table}"):
                        try:
                            with db.transaction():
                                db.execute(statement)
                        except psycopg.errors.InsufficientPrivilege:
                            continue
                        raise AssertionError((actor, statement))
        transfer, = db.execute("select transfer from pc_stage.transfers").fetchone()
        report = reconcile(db, "target/debug/shoppi", transfer)
        assert report["invoices"][0]["total"] == 23600
        # Isolate each fault in its own rolled-back subtransaction. Exercise
        # the same authenticated RPC; only the test observer injects faults.
        rpc = """select public.pc_transfer(company, transfer, manifest-'users', %s)
                 from pc_stage.transfers where transfer=%s"""
        db.execute("select set_config('request.jwt.claim.sub',%s,true)", (users["admin"],))
        for fault in [
            "update user_profiles set role='admin' where username='clerk'",
            "update pc_stage.parts set payload=decode('00','hex') where part=0",
            "update pc_stage.reviews set report=jsonb_set(report,'{counts,invoices}','0')",
        ]:
            with db.transaction(force_rollback=True):
                db.execute(fault)
                try:
                    with db.transaction():
                        db.execute(rpc, ("activate",transfer)).fetchone()
                except psycopg.errors.RaiseException:
                    pass
                else:
                    raise AssertionError("Invalid transfer was not blocked")
        with db.transaction(force_rollback=True):
            assert db.execute(rpc, ("resolve",transfer)).fetchone()[0]["state"] == "rejected"
            assert db.execute(rpc, ("activate",transfer)).fetchone()[0]["state"] == "rejected"
        with db.transaction(force_rollback=True):
            db.execute("alter table vouchers add constraint stop_publication check(false) not valid")
            assert db.execute(rpc, ("activate",transfer)).fetchone()[0]["state"] == "rejected"
            assert not db.execute("select id from invoices where company_id=%s",
                                  ("00000000-0000-4000-8000-000000000001",)).fetchall()
        assert db.execute(rpc, ("resolve",transfer)).fetchone()[0]["state"] == "rejected"
    # Reconnect after committing the refusal. Only one retry can succeed.
    with psycopg.connect("host=127.0.0.1 port=54322 user=postgres password=postgres dbname=postgres") as db:
        db.execute("select set_config('request.jwt.claim.sub',%s,true)", (users["admin"],))
        destination, manifest = db.execute("select company,manifest from pc_stage.transfers where transfer=%s",(transfer,)).fetchone()
        retry = "select public.pc_transfer(%s,%s,%s,'retry')"
        args = (destination, transfer, Jsonb(manifest))
        successor = db.execute(retry,args).fetchone()[0]["attempt"]
        assert successor != str(transfer)
        contend(db, "admin", retry, args)
        db.execute("select set_config('request.jwt.claim.sub',%s,true)", (users["admin"],))
        for action in ("activate","resolve"):
            assert db.execute("select public.pc_transfer(%s,%s,%s,%s)", (*args,action)).fetchone()[0]["state"]=="rejected"
    exercise("resume")
    with psycopg.connect("host=127.0.0.1 port=54322 user=postgres password=postgres dbname=postgres") as db:
        report = reconcile(db,"target/debug/shoppi",successor)
        assert report["content"] == str(transfer) and report["transfer"] == successor
    exercise("activate")
    with psycopg.connect("host=127.0.0.1 port=54322 user=postgres password=postgres dbname=postgres") as db:
        assert db.execute("select outcome from pc_stage.reviews").fetchone() == ("active",)
        assert db.execute("select invoice_no,grand_total,balance_due from invoices where company_id=%s",
                          ("00000000-0000-4000-8000-000000000001",)).fetchall() == [("S/1",236,200)]
        assert db.execute("select current_balance from parties where company_id=%s",
                          ("00000000-0000-4000-8000-000000000001",)).fetchone() == (200,)

    exercise("year-build")
    exercise("year-stage")
    year = "00000000-0000-4000-8000-000000000004"
    with psycopg.connect("host=127.0.0.1 port=54322 user=postgres password=postgres dbname=postgres") as db:
        transfer, = db.execute("select transfer from pc_stage.transfers where company=%s", (year,)).fetchone()
        report = reconcile(db, "target/debug/shoppi", transfer)
        assert len(report["invoices"]) == 1096
        groups = report["groups"]
        assert not set(groups).intersection({"backup_info","alert_state","invoice_drafts","pending_receipts"})
        assert groups["purchase_suppliers"][0]["ledger"] == "ledger-mill"
        assert len(groups["item_lead_overrides"]) == 2
        assert sum(bool(m["sale_line"]) for m in groups["adjustments"]) == 1095
        before = db.execute("select * from invoices where company_id<>%s order by id", (year,)).fetchall()
    exercise("year-activate")
    with psycopg.connect("host=127.0.0.1 port=54322 user=postgres password=postgres dbname=postgres") as db:
        published = db.execute("select report from pc_stage.reviews where transfer=%s",(transfer,)).fetchone()[0]
        for table in ("item_lead_overrides","purchase_suppliers","adjustments","item_details"):
            assert published["groups"][table] == groups[table]
        assert before == db.execute("select * from invoices where company_id<>%s order by id", (year,)).fetchall()
        assert db.execute("select count(*),sum(grand_total) from invoices where company_id=%s", (year,)).fetchone() == (1098,22037.5)
        assert db.execute("select current_stock from stock_items where company_id=%s and name='Tracked'", (year,)).fetchone() == (105,)
        assert db.execute("select current_balance from parties where company_id=%s and name='Opening'", (year,)).fetchone() == (100,)
        assert db.execute("select count(*) from parties where company_id=%s and name='Mira'", (year,)).fetchone() == (2,)
        assert db.execute("select count(*) from purchase_orders where company_id=%s", (year,)).fetchone() == (2,)

# A separate privileged observer on this disposable runner reconstructs the
# actual staged stream. Do not print any records, even from synthetic books.
stream = subprocess.check_output([
    "psql", "-XAt", "-v", "ON_ERROR_STOP=1", "-h", "127.0.0.1", "-p", "54322", "-U", "postgres",
    "-c", """select manifest::text || chr(10) ||
             convert_from(string_agg(payload, ''::bytea order by part), 'UTF8')
             from pc_stage.transfers join pc_stage.parts using(transfer) where company='00000000-0000-4000-8000-000000000001' group by manifest"""
], env={**os.environ, "PGPASSWORD":"postgres"})
header, payload = stream[:-1].split(b"\n", 1)
manifest = json.loads(header)
assert len(payload) == manifest["bytes"]
assert b"synthetic year" not in payload and b"synthetic password" not in payload
records = {}
for line in payload.splitlines():
    row = json.loads(line)
    if isinstance(row, dict):
        table, fields = row["table"], row["fields"]
        assert table not in records
        records[table] = []
    else:
        records[table].append(dict(zip(fields, row, strict=True)))
assert {table: len(rows) for table, rows in records.items()} == manifest["counts"]
invoice, = records["invoices"]
assert invoice["grand_total"] == {"i": "23600"}
for table in ("invoice_items", "sales"):
    assert records[table] and all(row["invoice_id"] == invoice["id"] for row in records[table])
item, = records["invoice_items"]
issue, = records["stock_issues"]
assert issue["item_id"] == item["id"] and issue["units"] == {"i": "2"}
