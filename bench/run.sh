#!/usr/bin/env bash
# Times whole processes, exec to exit, on one machine and one file. Results in bench/out.
set -uo pipefail
cd "$(dirname "$0")"; mkdir -p out
f=${1:-../tests/samples/agent.py}
t() { python3 ../scripts/time.py "$@"; }
{
  echo "machine: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2), $(nproc) cores; file: $(basename "$f"), $(wc -l < "$f") lines"
  freeze --version; silicon --version; echo "carbon-now-cli $(node -p "require('./node_modules/carbon-now-cli/package.json').version")"
  t 200 ../rattlesnap "$f" -o out/rattlesnap.png
  t 30 freeze "$f" -o out/freeze.png --window
  t 10 silicon "$f" -o out/silicon.png -f 'DejaVu Sans Mono'
  t 10 node chrome.mjs "$f" out/chrome.png
  # This one loads carbon.now.sh, so only a few runs.
  t 5 npx --no-install carbon-now "$f" --save-to out --save-as carbon --skip-display
} 2>&1 | tee out/results.txt
ls -l out
