#!/usr/bin/env bash
# Inputs that tend to break tools. A failure must be a message and exit code 1 or 2, never a crash.
set -uo pipefail
d=$(mktemp -d); bad=0
ok() { # name, then the command
  local n=$1; shift
  if "$@" > "$d/log" 2>&1 && python3 -c "import sys; from PIL import Image; i=Image.open('$d/o.png'); i.load(); print('ok    ', sys.argv[1], i.size)" "$n"; then :; else echo "FAILED $n: $(head -c 300 "$d/log")"; bad=1; fi
  rm -f "$d/o.png"
}
no() {
  local n=$1; shift
  "$@" > "$d/log" 2>&1; local c=$?
  if [ $c = 1 ] || [ $c = 2 ]; then echo "ok     $n: exit $c, $(head -1 "$d/log")"; else echo "FAILED $n: exit $c, $(head -c 300 "$d/log")"; bad=1; fi
}
r=./rattlesnap
: > "$d/empty.py"; printf 'x' > "$d/one.c"; printf '\n\n\n' > "$d/lines.txt"
head -c 4000 /dev/urandom > "$d/noise.bin"
printf 'let café = "naïve → 日本語 🦀";\r\n\tif (a) { b }\r\n' > "$d/uni.js"
printf '"never closed\n/* nor this' > "$d/open.c"
python3 -c "print('x' * 5000)" > "$d/wide.txt"
python3 -c "print('\n'.join(f'line {i} = {i*i}' for i in range(3000)))" > "$d/tall.py"
for f in empty.py one.c lines.txt uni.js open.c wide.txt tall.py; do ok $f $r -o "$d/o.png" "$d/$f"; done
ok "stdin" bash -c "echo 'print(1)' | $r -l py -o $d/o.png -"
ok "stdout" bash -c "$r -o - tests/samples/agent.py > $d/o.png"
for t in candy ember ocean forest mono paper; do ok "theme $t" $r -t $t -n -o "$d/o.png" tests/samples/server.ts; done
ok "no padding" $r --padding 0 -o "$d/o.png" tests/samples/at.rt
ok "small padding" $r --padding 7 --no-bar -o "$d/o.png" tests/samples/at.rt
ok "lines" $r --lines 3:6 -n -o "$d/o.png" tests/samples/agent.py
no "missing file" $r "$d/none.py"
no "not text" $r -o "$d/o.png" "$d/noise.bin"
no "bad theme" $r -t nope tests/samples/agent.py
no "bad option" $r --nope tests/samples/agent.py
no "lines past the end" $r --lines 900:901 -o "$d/o.png" tests/samples/agent.py
no "unwritable" $r -o /nonexistent/a.png tests/samples/agent.py
rm -r "$d"; exit $bad
