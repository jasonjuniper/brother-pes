"""Encode tests/crosscheck.txt with the Python implementation.

Produces the reference bytes the Rust `fixture` example must reproduce
exactly. Both read the same explicit point list, so the digitisers -- which do
float geometry and may legitimately differ in the last unit -- are out of the
comparison, and only the encoder is being tested.

    python tests/crosscheck.py tests/crosscheck.txt reference.pes
"""

import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "brotherstitch"))

from brotherstitch.palette import nearest          # noqa: E402
from brotherstitch.pes import Pattern, pes_bytes   # noqa: E402


def load(path):
    pattern = Pattern(name="FIXTURE")
    pts, colour, started = [], 20, False
    with open(path, "r", encoding="utf-8") as fh:
        for lineno, raw in enumerate(fh, 1):
            line = raw.split("#", 1)[0].strip()
            if not line:
                continue
            head = line.split()[0]
            if head == "name":
                pattern.name = line[len("name"):].strip()
            elif head == "color":
                if started and pts:
                    pattern.add(pts, colour)
                    pts = []
                vals = [int(t) for t in line.split()[1:]]
                if len(vals) != 3:
                    sys.exit(f"line {lineno}: color needs three values")
                colour = nearest(*vals)
                started = True
            else:
                vals = [int(t) for t in line.split()]
                if len(vals) != 2:
                    sys.exit(f"line {lineno}: expected 'x y', got {line!r}")
                pts.append((vals[0], vals[1]))
    if pts:
        pattern.add(pts, colour)
    return pattern


def main():
    if len(sys.argv) < 3:
        sys.exit("usage: crosscheck.py <fixture.txt> <out.pes>")
    pattern = load(sys.argv[1])
    data = pes_bytes(pattern)
    with open(sys.argv[2], "wb") as fh:
        fh.write(data)
    colours = [b.colour for b in pattern.blocks if b.points]
    print(f"{len(data)} bytes, {sum(len(b.points) for b in pattern.blocks)} stitches, "
          f"{len(colours) - 1} colour changes, palette {colours}")


if __name__ == "__main__":
    main()
