//! rattlesnap: beautiful images of your code, without a browser.

mod fontdata;
mod lang;
mod png;
mod render;
mod theme;

use std::io::Read;
use std::time::Instant;

const HELP: &str = "rattlesnap 0.1.0: beautiful images of your code, without a browser

usage: rattlesnap [options] FILE       (- reads the standard input)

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
  -h, --help           print this
  -V, --version        print the version
";

fn fail(message: &str) -> ! {
    eprintln!("rattlesnap: {}", message);
    std::process::exit(2)
}

fn count(text: &str, what: &str) -> usize {
    match text.parse::<usize>() {
        Ok(n) if n <= 1_000_000 => n,
        _ => fail(&format!("{} wants a number, not {:?}", what, text)),
    }
}

/// What follows the last `mark`, or nothing.
fn after(text: &str, mark: u8) -> &str {
    let b = text.as_bytes();
    let mut i = b.len();
    while i > 0 {
        if b[i - 1] == mark {
            return &text[i..];
        }
        i -= 1;
    }
    ""
}

fn main() {
    let started = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut title: Option<String> = None;
    let mut language: Option<String> = None;
    let mut theme = 0;
    let mut range: Option<(usize, usize)> = None;
    let mut time = false;
    let mut options = render::Options {
        title: String::new(),
        numbers: false,
        first: 1,
        padding: 112,
        shadow: true,
        bar: true,
    };
    let mut i = 0;
    while i < args.len() {
        let arg: &str = &args[i];
        i += 1;
        match arg {
            "-h" | "--help" => {
                print!("{}", HELP);
                return;
            }
            "-V" | "--version" => {
                println!("rattlesnap 0.1.0");
                return;
            }
            "-n" | "--numbers" => options.numbers = true,
            "--no-shadow" => options.shadow = false,
            "--no-bar" => options.bar = false,
            "--time" => time = true,
            "-o" | "--output" | "-t" | "--theme" | "-l" | "--lang" | "--lines" | "--title" | "--padding" => {
                if i == args.len() {
                    fail(&format!("{} wants a value", arg));
                }
                let value: String = args[i].clone();
                i += 1;
                match arg {
                    "-o" | "--output" => output = Some(value),
                    "-l" | "--lang" => language = Some(value),
                    "--title" => title = Some(value),
                    "--padding" => {
                        options.padding = count(&value, arg);
                        if options.padding > 1000 {
                            fail("--padding is at most 1000");
                        }
                    }
                    "--lines" => {
                        let (a, b) = match value.split_once(':') {
                            Some((a, b)) => (count(a, arg), count(b, arg)),
                            None => fail("--lines wants A:B"),
                        };
                        if a == 0 || b < a {
                            fail("--lines wants A:B, from 1, with A <= B");
                        }
                        range = Some((a, b));
                    }
                    _ => {
                        let mut found = false;
                        for k in 0..theme::THEMES.len() {
                            if theme::THEMES[k].name == value.as_str() {
                                theme = k;
                                found = true;
                            }
                        }
                        if !found {
                            fail(&format!("no theme {:?}: try candy, ember, ocean, forest, mono or paper", value));
                        }
                    }
                }
            }
            _ => {
                if arg.len() > 1 && arg.as_bytes()[0] == b'-' {
                    fail(&format!("no option {}: see --help", arg));
                }
                if input.is_some() {
                    fail("one file at a time, please");
                }
                input = Some(arg.to_string());
            }
        }
    }
    let input = match input {
        Some(name) => name,
        None => {
            eprint!("{}", HELP);
            std::process::exit(2)
        }
    };
    let from_pipe = input == "-";
    let mut bytes: Vec<u8> = Vec::new();
    if from_pipe {
        if std::io::stdin().read_to_end(&mut bytes).is_err() {
            fail("can't read the standard input");
        }
    } else {
        match std::fs::read(input.as_str()) {
            Ok(b) => bytes = b,
            Err(e) => fail(&format!("can't read {}: {}", input, e)),
        }
    }
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(_) => fail("the input isn't UTF-8 text"),
    };

    let short: &str = if after(&input, b'/').is_empty() { &input } else { after(&input, b'/') };
    let lang = match &language {
        Some(name) => match lang::find(&name.to_ascii_lowercase()) {
            Some(k) => k,
            None => fail(&format!("no language {:?}", name)),
        },
        None => {
            let ext = after(short, b'.');
            let name = if ext.is_empty() { short } else { ext };
            lang::find(&name.to_ascii_lowercase()).unwrap_or(0)
        }
    };
    options.title = match title {
        Some(t) => t,
        None => String::from(if from_pipe { "" } else { short }),
    };
    let output = match output {
        Some(o) => o,
        None if from_pipe => String::from("rattlesnap.png"),
        None => format!("{}.png", short),
    };

    // Highlight all of it, so that a range that starts in a comment is right.
    let classes = lang::highlight(text.as_bytes(), &lang::LANGS[lang]);
    let mut from = 0;
    let mut to = text.len();
    if let Some((a, b)) = range {
        let bytes = text.as_bytes();
        let mut line = 1;
        from = text.len();
        if a == 1 {
            from = 0;
        }
        for k in 0..bytes.len() {
            if bytes[k] == b'\n' {
                line += 1;
                if line == a {
                    from = k + 1;
                }
                if line == b + 1 {
                    to = k;
                    break;
                }
            }
        }
        if from >= to {
            fail("the file has no such lines");
        }
        options.first = a;
    }
    let file = render::render(&text[from..to], &classes[from..to], &theme::THEMES[theme], &options);
    let done = if output == "-" {
        use std::io::Write;
        std::io::stdout().write_all(&file)
    } else {
        std::fs::write(output.as_str(), &file)
    };
    if let Err(e) = done {
        fail(&format!("can't write {}: {}", output, e));
    }
    if time {
        eprintln!("{} us, {} bytes", started.elapsed().as_micros(), file.len());
    }
}
