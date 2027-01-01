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
        manifest, content, payload = db.execute("""
            select t.manifest, coalesce(t.content,t.transfer), string_agg(p.payload, ''::bytea order by p.part)
            from pc_stage.transfers t join pc_stage.parts p using(transfer)
            where transfer=%s group by t.manifest,t.content,t.transfer
        """, (transfer,)).fetchone()
        result = subprocess.run([verifier, "--verify-staging"], check=True, timeout=180,
                                input=json.dumps(manifest).encode() + b"\n" + payload,
                                stdout=subprocess.PIPE)
        report = json.loads(result.stdout)
        if report["transfer"] != str(content) or report["counts"] != manifest["counts"]:
            raise ValueError("Unexpected transfer identity")
        report["content"] = str(content)
        report["transfer"] = str(transfer)
        report["groups"] = projections(payload)
        db.execute("""insert into pc_stage.reviews(transfer,manifest,report)
                      values(%s,%s,%s) on conflict do nothing""",
                   (transfer, Jsonb(manifest), Jsonb(report)))
        return report
