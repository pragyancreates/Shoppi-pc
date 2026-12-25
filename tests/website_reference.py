"""Check the synthetic shop independently of local reference documents."""
import json
import unittest
from pathlib import Path

SHOP = json.loads(Path(__file__).with_name("shop.json").read_text(encoding="utf-8"))


class WebsiteReference(unittest.TestCase):
    def test_sale(self):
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
        self.assertEqual((taxable, tax, total), (200, 36, 236))
        self.assertEqual(stock["initial"] - sale["quantity"], 3)
        self.assertEqual((due, opening + due), (200, 300))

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
