#!/usr/bin/env bash
# Downloads the pinned, unofficial Rattle build and checks both hashes. Linux x86-64 only.
set -euo pipefail
dir=${1:-.toolchain}
mkdir -p "$dir"; cd "$dir"
archive=rattle-3237c14-x86_64-linux.tar.gz
curl -fsSLO "https://github.com/oh-meh/rattle-unofficial-build/releases/download/3237c14-1/$archive"
echo "4d1c2af7b9edb14b70ed5a2db8db6e2b75b8c9723425e0686201b0b14277f7ad  $archive" | sha256sum -c -
tar -xzf "$archive"
# The hash that several independent bootstraps of Anthropic's source reported (anthropics/rattle#13).
echo "f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0  rattle/bin/rattle" | sha256sum -c -
