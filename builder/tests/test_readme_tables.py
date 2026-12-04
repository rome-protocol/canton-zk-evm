"""Every row of every table in the builder README has the cells its header has.

A row glued to the next one renders as one row with the extra cells dropped.
"""
import os
import re
import unittest

README = os.path.join(os.path.dirname(__file__), "..", "README.md")


def cells(line):
    line = re.sub(r"`[^`]*`", "x", line.strip())
    line = line.replace("\\|", "x")
    return line.strip("|").count("|") + 1


class ReadmeTables(unittest.TestCase):
    def test_every_row_has_the_cells_of_its_header(self):
        with open(README, encoding="utf-8") as f:
            lines = f.read().split("\n")
        bad = []
        width = None
        in_fence = False
        for n, line in enumerate(lines, 1):
            if line.lstrip().startswith("```"):
                in_fence = not in_fence
            if in_fence or not line.startswith("|"):
                width = None
                continue
            if width is None:
                width = cells(line)
            elif cells(line) != width:
                bad.append(n)
        self.assertEqual(bad, [], "rows with a different cell count than their header: %s" % bad)


if __name__ == "__main__":
    unittest.main()
