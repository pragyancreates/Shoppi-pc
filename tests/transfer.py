"""Compare PostgreSQL's canonical text with the reopened packaged book."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

exe = "shoppi.exe" if os.name == "nt" else "shoppi"
binary = Path(os.environ["RUNNER_TEMP"]) / "desktop-binaries" / exe
shop = json.loads(Path(__file__).with_name("shop.json").read_text())
total = shop["stock"]["price"] * shop["sale"]["quantity"]
paid = shop["sale"]["received"]
opening = shop["customers"][0]["opening_balance"]


def postgres(sql):
    return subprocess.run(
        ["psql", "-XqAt", "-v", "ON_ERROR_STOP=1", "-d", "postgres"],
        input=sql, text=True, stdout=subprocess.PIPE,
        check=True, timeout=30).stdout.strip()


def book(root, action, data="", expected=0):
    result = subprocess.run([binary, "--synthetic-book", action], cwd=root,
                            input=data, text=True, stdout=subprocess.PIPE, timeout=45)
    assert result.returncode == expected, (action, result.returncode)
    return result.stdout.splitlines()[1:]


schema = """
CREATE TEMP TABLE sale(
 company uuid, id uuid, buyer uuid NOT NULL, amount numeric NOT NULL,
 day date NOT NULL, created timestamptz NOT NULL, lines json NOT NULL,
 note text, PRIMARY KEY(company,id));
CREATE TEMP TABLE allocation(
 company uuid, id uuid, invoice uuid NOT NULL, paid numeric NOT NULL,
 PRIMARY KEY(company,id), FOREIGN KEY(company,invoice) REFERENCES sale);
"""
select = """
SELECT s.company,s.id,s.buyer,s.amount,s.day,s.created,s.lines,coalesce(s.note,'\\N'),
       a.company,a.id,a.invoice,a.paid
FROM sale s JOIN allocation a ON (s.company,s.id)=(a.company,a.invoice);
"""
settings = "SET timezone='UTC'; SET datestyle='ISO, YMD';\n"
source = postgres(settings + schema + f"""
INSERT INTO sale VALUES (gen_random_uuid(),gen_random_uuid(),gen_random_uuid(),
 '{total}.00','2026-01-01','2026-01-01 00:01:02.123456+05:30',
 '[{{"item":"P","qty":2,"tax":[{{"name":"SGST","value":18.00}},{{"name":"CGST","value":18.00}}]}}]',NULL);
INSERT INTO allocation SELECT company,gen_random_uuid(),id,'{paid}.00' FROM sale;
""" + select)

with tempfile.TemporaryDirectory() as live, tempfile.TemporaryDirectory() as backup:
    book(live, "init")
    mismatched = source.split("|")
    mismatched[8] = mismatched[2]
    book(live, "after-commit", "|".join(mismatched), 1)
    assert book(live, "export") == []
    for stage in ("after-sale", "before-commit"):
        book(live, stage, source, 42)
        assert book(live, "export") == [], stage
    book(live, "after-commit", source, 42)
    assert book(live, "export") == [source]
    snapshot = Path(backup) / "synthetic.db"
    shutil.copyfile(Path(live) / snapshot.name, snapshot)
    assert b"SQLite format" not in snapshot.read_bytes()[:16]
    book(backup, "wrong", expected=21)
    Path(live, snapshot.name).unlink()
    restored, = book(backup, "export")
    assert restored == source
    rows = restored.split("|")
    result = postgres(settings + schema + """
COPY sale FROM STDIN WITH (FORMAT csv, DELIMITER '|', QUOTE '~', NULL '\\N');
""" + "|".join(rows[:8]) + """
\\.
COPY allocation FROM STDIN WITH (FORMAT csv, DELIMITER '|', QUOTE '~');
""" + "|".join(rows[8:]) + """
\\.
""" + select + f"SELECT amount-paid,amount-paid+{opening} FROM sale,allocation;")
    assert result.splitlines() == [source, "200.00|300.00"], result
    print("Both directions and independent restore matched; invoice 200, buyer 300.")

with tempfile.TemporaryDirectory() as precision:
    book(precision, "init")
    edge = source.split("|")
    edge[3] = postgres("SELECT 9007199254740993.0123456789::numeric;")
    book(precision, "after-commit", "|".join(edge), 42)
    assert book(precision, "export") == ["|".join(edge)]
