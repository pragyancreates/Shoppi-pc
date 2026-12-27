"""Run on a trusted host with access to private staging, never on a shop PC."""
import json
import subprocess
from psycopg.types.json import Jsonb


def projections(payload):
    """Keep every original encoded field alongside typed, queryable projections."""
    groups = {}
    for line in payload.splitlines():
        record = json.loads(line)
        if isinstance(record, dict):
            fields = record["fields"]
            rows = groups[record["table"]] = []
        else:
            rows.append({key: int(value["i"]) if isinstance(value, dict) and "i" in value else value
                         for key, value in zip(fields, record, strict=True)})
    return groups


def reconcile(db, verifier, transfer):
    with db.transaction():
        manifest, payload = db.execute("""
            select t.manifest, string_agg(p.payload, ''::bytea order by p.part)
            from pc_stage.transfers t join pc_stage.parts p using(transfer)
            where transfer=%s group by t.manifest
        """, (transfer,)).fetchone()
        result = subprocess.run([verifier, "--verify-staging"], check=True, timeout=180,
                                input=json.dumps(manifest).encode() + b"\n" + payload,
                                stdout=subprocess.PIPE)
        report = json.loads(result.stdout)
        if report["transfer"] != str(transfer) or report["counts"] != manifest["counts"]:
            raise ValueError("Unexpected transfer identity")
        report["groups"] = projections(payload)
        db.execute("""insert into pc_stage.reviews(transfer,manifest,report)
                      values(%s,%s,%s) on conflict do nothing""",
                   (transfer, Jsonb(manifest), Jsonb(report)))
        return report
