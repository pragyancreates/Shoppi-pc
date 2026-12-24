"""Check the published reference without accessing the website."""
import json
import re
import unittest
from pathlib import Path

REFERENCE = (Path(__file__).resolve().parents[1] / "docs/website-reference.md").read_text(
    encoding="utf-8"
)


SHOP = json.loads(Path(__file__).with_name("shop.json").read_text(encoding="utf-8"))


class WebsiteReference(unittest.TestCase):
    def test_inventory(self):
        groups = re.findall(r"```routes\n(.*?)\n```", REFERENCE, re.S)
        routes = [group.splitlines() for group in groups]
        self.assertEqual([len(group) for group in routes], [6, 13, 3, 9, 9, 4])
        self.assertEqual(len({path for group in routes for path in group}), 44)

    def test_sale(self):
        rows = re.findall(r"^\| (\d+) \| (.+) \|$", REFERENCE, re.M)
        self.assertEqual([state for state, _ in rows], ["27", "29"])
        sale, stock = SHOP["sale"], SHOP["stock"]
        self.assertEqual(sale["item"], stock["id"])
        self.assertEqual(sale["supply"], SHOP["state"])
        buyers = {c["id"]: c for c in SHOP["customers"]}
        self.assertEqual(len(buyers), 2)
        self.assertEqual(len({c["name"] for c in buyers.values()}), 1)
        self.assertEqual(len({c["address"] for c in buyers.values()}), 2)
        opening = buyers[sale["customer"]]["opening_balance"]
        self.assertEqual(sum(c["opening_balance"] for c in buyers.values()), 100)
        total = sale["quantity"] * stock["price"]
        taxable, remainder = divmod(total * 100, 100 + stock["inclusiveGST"])
        self.assertEqual(remainder, 0)
        tax = total - taxable
        due = total - sale["received"]
        for state, values in rows:
            with self.subTest(supply=state):
                heads = [tax // 2, tax // 2, 0] if state == SHOP["state"] else [0, 0, tax]
                self.assertEqual(
                    list(map(int, values.split(" | "))),
                    [taxable, *heads, 1, total, stock["initial"] - sale["quantity"], due, opening + due],
                )

    def test_purchase_and_service(self):
        order = SHOP["purchase"]
        self.assertEqual(order["item"], SHOP["stock"]["id"])
        self.assertNotEqual(order["item"], SHOP["service"]["id"])
        self.assertIs(SHOP["service"]["tracked"], False)
        self.assertEqual(sum(order["deliveries"]), order["quantity"])
        self.assertEqual(order["quantity"], 5)
        self.assertEqual([n * order["rate"] for n in order["deliveries"]], [160, 240])


if __name__ == "__main__":
    unittest.main()
