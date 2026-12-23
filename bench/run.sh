#!/usr/bin/env bash
# Times whole processes, exec to exit, on one machine. Results and pictures in bench/out.
set -uo pipefail
cd "$(dirname "$0")"; mkdir -p out
t() { python3 ../scripts/time.py "$@"; }
{
  echo "machine: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2), $(nproc) cores"
  freeze --version; silicon --version; echo "carbon-now-cli $(node -p "require('./node_modules/carbon-now-cli/package.json').version")"
  for n in agent.py server.ts; do
    f=../tests/samples/$n
    echo "== $n, $(wc -l < "$f") lines"
    t 200 ../rattlesnap "$f" -o "out/$n.rattlesnap.png"
    t 100 taskset -c 0 ../rattlesnap "$f" -o "out/$n.one-core.png"
    t 20 silicon "$f" -o "out/$n.silicon.png" -f 'DejaVu Sans Mono'
    t 10 freeze "$f" -o "out/$n.freeze.png" --window
    t 10 node chrome.mjs "$f" "out/$n.chrome.png"
    # This one loads carbon.now.sh each time, so the network counts and the runs are few.
    t 7 npx --no-install carbon-now "$f" --save-to out --save-as "$n.carbon" --skip-display
  done
} 2>&1 | tee out/results.txt
ls -l out
