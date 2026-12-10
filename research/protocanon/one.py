#!/usr/bin/env python3
"""Run one input through every oracle and protocanon, side by side.

    python3 one.py TYPE HEX [TYPE HEX ...]

Prints each oracle's raw dump (unnormalized) and protocanon's verdict line.
Used to write reproducers; diff.py is the systematic harness.
"""
import sys

import diff


def main():
    args = sys.argv[1:]
    if not args or len(args) % 2:
        sys.exit(__doc__)
    lines = ["%s %s" % (args[i], args[i + 1].lower()) for i in range(0, len(args), 2)]
    res, ref = diff.run_all(lines)
    for i, line in enumerate(lines):
        print("==", line)
        print("   protocanon:", ref[i][:300])
        for letter, name, _ in diff.ORACLES:
            print("   %s %-12s %s" % (letter, name, res[letter][i][:300]))


if __name__ == "__main__":
    main()
