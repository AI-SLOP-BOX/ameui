#!/usr/bin/env python3
import os, sys

ROOTS = ("src", "crates")
CHECKS = [
    ("todo!(", "todo!() macro"),
    ("unimplemented!(", "unimplemented!() macro"),
    ("try_into().unwrap()", "unchecked try_into().unwrap()"),
    ("try_into().expect(", "unchecked try_into().expect()"),
]
errors = []
for root in ROOTS:
    for dp, _, fns in os.walk(root):
        for fn in fns:
            if not fn.endswith(".rs") or "test" in fn:
                continue
            path = os.path.join(dp, fn)
            if "/tests/" in path.replace("\\", "/"):
                continue
            head = open(path, encoding="utf-8").read().split("#[cfg(test)]")[0]
            for i, line in enumerate(head.splitlines(), 1):
                s = line.strip()
                if s.startswith("//"):
                    continue
                for needle, desc in CHECKS:
                    if needle in s:
                        errors.append(f"{path}:{i}: forbidden {desc}")
                if "partial_cmp(" in s and ".unwrap()" in s:
                    errors.append(f"{path}:{i}: forbidden partial_cmp().unwrap()")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print("lint_invariants: PASS")
