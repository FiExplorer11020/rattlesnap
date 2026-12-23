#!/usr/bin/env python3
"""Wall time of a whole process, exec to exit: median and minimum of N runs."""
import os, statistics, subprocess, sys, time
n = int(sys.argv[1]); cmd = sys.argv[2:]
null = open(os.devnull, "w"); t = []
first = subprocess.run(cmd, stdin=subprocess.DEVNULL, capture_output=True, text=True)
if first.returncode:
    sys.exit(f"failed: {cmd[0]}: {(first.stdout + first.stderr)[-400:]}")
for _ in range(n + 1):
    a = time.perf_counter(); subprocess.run(cmd, stdin=subprocess.DEVNULL, stdout=null, stderr=null, check=True)
    t.append((time.perf_counter() - a) * 1000)
t = t[1:]
print(f"{statistics.median(t):9.2f} ms median {min(t):9.2f} ms min  {' '.join(cmd)[:90]}")
