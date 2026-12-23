# rattlesnap

Beautiful images of your code, in about 6 milliseconds. No browser, no website, no dependencies.

Written in [Rattle](https://github.com/anthropics/rattle), the language that Anthropic published in December 2026.

![A Python snippet drawn by rattlesnap](docs/demo.png)

```bash
rattlesnap agent.py                      # writes agent.py.png
rattlesnap -t ocean -n --lines 10:30 server.ts
cat main.go | rattlesnap -l go -o - > main.png
```

## About 500 times faster than Carbon's command line

Median time of the whole process, from start to exit, on a GitHub Actions runner (AMD EPYC 7763, 2 cores):

| Tool | How it draws | `agent.py`, 18 lines | `server.ts`, 17 lines | rattlesnap is |
|---|---|--:|--:|--:|
| **rattlesnap** | by itself | **6.1 ms** | **6.2 ms** | |
| [silicon](https://github.com/Aloxaf/silicon) 0.5.2 (Rust) | by itself | 91 ms | 111 ms | 15 to 18× faster |
| [freeze](https://github.com/charmbracelet/freeze) 0.2.2 (Go) | through SVG | 1,298 ms | 1,383 ms | 212 to 222× faster |
| Headless Chromium, local page | browser | 1,902 ms | 1,965 ms | 311 to 315× faster |
| [carbon-now-cli](https://github.com/mixn/carbon-now-cli) 2.1.0 | browser and carbon.now.sh | 3,022 ms | 3,115 ms | 494 to 500× faster |

Before you quote this:

- **Most of the gain comes from not starting a browser**, not from the language. The same source compiled with `rustc -O` runs at about the same speed.
- carbon-now-cli loads a website each time, so its time includes the network. The Chromium row is the same job without it.
- Runners differ. In earlier runs on other processors, with slower versions of rattlesnap, the gap to carbon-now-cli was 364× and 422×.
- The pictures aren't identical. Each tool ran with its own look and nearly default options, and sizes range from 1198×894 (silicon) to 2240×1476 (freeze). The others also do things that rattlesnap doesn't: any font, more languages, more themes, SVG.
- On one core, rattlesnap takes 7.7 and 8.3 ms.

Run it yourself: fork the repository and start the `bench` workflow. The script is [`bench/run.sh`](bench/run.sh).

## How it works

- **The font is already drawn.** JetBrains Mono is stored in the program as small 4-bit pictures of each character.
- **Rows, not a picture.** Each row of pixels goes straight to the PNG encoder. The whole picture is never in memory.
- **The encoder knows the drawing.** It is told which pixels are the same as in the row above, so it doesn't read them, compare them or checksum them.
- **One band per thread.** The picture is cut into bands that are drawn and compressed at the same time, then joined into one ordinary PNG file.

## Options

```
-o, --output FILE    where to write the PNG (default: FILE.png; - for the standard output)
-t, --theme NAME     candy, ember, ocean, forest, mono, paper (default: candy)
-l, --lang NAME      the language, by name or extension (default: from FILE)
-n, --numbers        show line numbers
    --lines A:B      only these lines
    --title TEXT     the window's title (default: the file's name)
    --padding N      space around the window, in pixels (default: 112)
    --no-shadow      leave out the shadow
    --no-bar         leave out the title bar
    --time           print how long it took
```

![The six themes](docs/themes.png)

## Build

On Linux x86-64 with AVX2 (Rattle has no other target yet):

```bash
scripts/toolchain.sh
```

```bash
scripts/build.sh
```

The first script downloads [an unofficial build of Rattle](https://github.com/oh-meh/rattle-unofficial-build) and checks its hash, which [several people got independently](https://github.com/anthropics/rattle/issues/13) from Anthropic's source. The second makes `./rattlesnap`.

On other systems, `rustc --edition 2024 -O -o rattlesnap src/main.rs` builds the same source: it stays in the part of Rattle that is also Rust. That gives you a Rust program, and the tests check that it writes the same bytes. They run it on Linux and macOS.

## What it is not

- **Not proved.** Rattle can check proofs about code. This program has none, and is built with `--unproved`.
- **Not for production.** Rattle is a research preview that Anthropic doesn't maintain, with known holes.
- **Not complete.** One font, Latin text and common symbols: Chinese, Japanese or emoji characters aren't drawn. Highlighting is simple and works by word, not by grammar.
- **Not from Anthropic.** This project isn't affiliated with Anthropic or Carbon.

It was written with Claude Code.

## License

[MIT](LICENSE). The font is [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono), under the [SIL Open Font License](assets/JetBrainsMono-OFL.txt). The code in `tests/samples/at.rt`, which the theme pictures show, is adapted from [Rattle's README](https://github.com/anthropics/rattle), under the Apache License 2.0.
