#!/usr/bin/env bash
# Builds ./rattlesnap with Rattle's optimizing backend. No proof is checked (see the README).
set -euo pipefail
cd "$(dirname "$0")/.."
tc=${RATTLE_HOME:-.toolchain/rattle}
L=$tc/lib
"$tc/bin/rattle" build --unproved -O3 --crate-name rattlesnap --output rattlesnap \
  --library-crates core,os,access,heap,global,alloc,std \
  core=$L/core.rti os=$L/os.rti access=$L/access.rti heap=$L/heap.rti \
  global=$L/global.rti alloc=$L/alloc.rti std=$L/std.rti \
  rattlesnap=src/main.rs,core,std
ls -l rattlesnap
