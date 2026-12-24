"""Check the published reference without accessing the website."""
import re
import unittest
from pathlib import Path

REFERENCE = (Path(__file__).resolve().parents[1] / "docs/website-reference.md").read_text(
    encoding="utf-8"
)


class WebsiteReference(unittest.TestCase):
    def test_inventory(self):
        groups = re.findall(r"```routes\n(.*?)\n```", REFERENCE, re.S)
        routes = [group.splitlines() for group in groups]
        self.assertEqual([len(group) for group in routes], [6, 13, 3, 9, 9, 4])
        self.assertEqual(len({path for group in routes for path in group}), 44)

    def test_sale(self):
        rows = re.findall(r"^\| (\d+) \| (.+) \|$", REFERENCE, re.M)
        self.assertEqual([state for state, _ in rows], ["27", "29"])
        total = 2 * 118
        taxable, remainder = divmod(total * 100, 100 + 18)
        self.assertEqual(remainder, 0)
        tax = total - taxable
        due = total - 36
        for state, values in rows:
            with self.subTest(supply=state):
                heads = [tax // 2, tax // 2, 0] if state == "27" else [0, 0, tax]
                self.assertEqual(
                    list(map(int, values.split(" | "))),
                    [taxable, *heads, 1, total, 5 - 2, due, 100 + due],
                )


if __name__ == "__main__":
    unittest.main()
