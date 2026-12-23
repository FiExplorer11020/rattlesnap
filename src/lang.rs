//! A small highlighter: one lexer, and a table of what differs between languages.

use crate::theme::{ATTRIBUTE, COMMENT, FUNCTION, KEYWORD, NUMBER, PLAIN, PUNCTUATION, STRING, TYPE};

pub struct Lang {
    pub names: &'static str,
    line: &'static str,
    line2: &'static str,
    open: &'static str,
    close: &'static str,
    quotes: &'static str,
    triple: bool,
    at: bool,
    keywords: &'static str,
}

const C_KEYWORDS: &str = " auto break case char class const constexpr continue default delete do double else enum explicit extern false final float for friend goto if inline int long namespace new noexcept nullptr operator override private protected public return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while bool NULL ";
const JS_KEYWORDS: &str = " abstract any as async await boolean break case catch class const continue debugger declare default delete do else enum export extends false finally for from function get if implements import in instanceof interface keyof let namespace never new null number of private protected public readonly return satisfies set static string super switch this throw true try type typeof undefined unknown var void while yield ";
const RUST_KEYWORDS: &str = " as async await bool break char const continue crate dyn else ensures enum extern f32 f64 false fn for i8 i16 i32 i64 i128 if impl in isize let loop match mod move mut pub ref requires return self static str struct super trait true type u8 u16 u32 u64 u128 union unsafe use usize where while ";
const PY_KEYWORDS: &str = " False None True and as assert async await break case class continue def del elif else except finally for from global if import in is lambda match nonlocal not or pass raise return self try while with yield ";
const GO_KEYWORDS: &str = " any bool break byte case chan const continue default defer else error fallthrough false float32 float64 for func go goto if import int int32 int64 interface iota map nil package range return rune select string struct switch true type uint uint32 uint64 var ";
const JAVA_KEYWORDS: &str = " abstract as boolean break by case catch char class companion const continue data default do double else enum extends extension false final finally float for fun func guard if implements import in init inout int interface internal is let long mutating native new nil null object open operator out override package private protected protocol public record return sealed self short static struct super switch synchronized this throw throws transient true try typealias val var void volatile when where while ";
const SH_KEYWORDS: &str = " alias case cd do done echo elif else esac eval exec exit export false fi for function if in local printf read return select set shift source then trap true unset until while ";
const SQL_KEYWORDS: &str = " ADD ALL ALTER AND AS ASC BEGIN BETWEEN BY CASE COMMIT CREATE DEFAULT DELETE DESC DISTINCT DROP ELSE END EXISTS FOREIGN FROM FULL GROUP HAVING IN INDEX INNER INSERT INTO IS JOIN KEY LEFT LIKE LIMIT NOT NULL ON OR ORDER OUTER OVER PARTITION PRIMARY REFERENCES RETURNING RIGHT SELECT SET TABLE THEN UNION UNIQUE UPDATE VALUES VIEW WHEN WHERE WITH add all alter and as asc begin between by case commit create default delete desc distinct drop else end exists foreign from full group having in index inner insert into is join key left like limit not null on or order outer over partition primary references returning right select set table then union unique update values view when where with ";
const RUBY_KEYWORDS: &str = " alias and array as begin break case class def do echo else elsif end ensure extends false fn for foreach function if implements in include module namespace new next nil not null or private protected public raise redo require rescue retry return self static super then true undef unless until use var when while yield ";

pub const LANGS: [Lang; 12] = [
    Lang { names: " text txt md log ", line: "", line2: "", open: "", close: "", quotes: "", triple: false, at: false, keywords: "" },
    Lang { names: " rattle rust rt rs ", line: "//", line2: "", open: "/*", close: "*/", quotes: "\"", triple: false, at: false, keywords: RUST_KEYWORDS },
    Lang { names: " python py pyi ", line: "#", line2: "", open: "", close: "", quotes: "\"'", triple: true, at: true, keywords: PY_KEYWORDS },
    Lang { names: " typescript javascript ts tsx js jsx mjs cjs ", line: "//", line2: "", open: "/*", close: "*/", quotes: "\"'`", triple: false, at: true, keywords: JS_KEYWORDS },
    Lang { names: " go golang ", line: "//", line2: "", open: "/*", close: "*/", quotes: "\"'`", triple: false, at: false, keywords: GO_KEYWORDS },
    Lang { names: " c cpp cc h hpp cxx cs zig ", line: "//", line2: "", open: "/*", close: "*/", quotes: "\"'", triple: false, at: false, keywords: C_KEYWORDS },
    Lang { names: " java kotlin swift kt scala dart ", line: "//", line2: "", open: "/*", close: "*/", quotes: "\"'", triple: true, at: true, keywords: JAVA_KEYWORDS },
    Lang { names: " bash shell sh zsh dockerfile makefile ", line: "#", line2: "", open: "", close: "", quotes: "\"'", triple: false, at: false, keywords: SH_KEYWORDS },
    Lang { names: " sql ", line: "--", line2: "", open: "/*", close: "*/", quotes: "'\"", triple: false, at: false, keywords: SQL_KEYWORDS },
    Lang { names: " ruby php rb ", line: "#", line2: "//", open: "/*", close: "*/", quotes: "\"'", triple: false, at: true, keywords: RUBY_KEYWORDS },
    Lang { names: " json yaml yml toml ini ", line: "#", line2: "//", open: "", close: "", quotes: "\"'", triple: false, at: false, keywords: " true false null yes no " },
    Lang { names: " css scss less ", line: "", line2: "", open: "/*", close: "*/", quotes: "\"'", triple: false, at: true, keywords: " important auto none inherit initial flex grid block inline absolute relative fixed sticky solid " },
];

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 128
}

fn starts(text: &[u8], at: usize, what: &str) -> bool {
    let w = what.as_bytes();
    let n = w.len();
    n > 0 && at + n <= text.len() && text[at..at + n] == *w
}

/// Whether the space-separated `list` has `word`.
fn listed(list: &str, word: &[u8]) -> bool {
    let l = list.as_bytes();
    let n = word.len();
    let mut i = 0;
    while i + n + 2 <= l.len() {
        if l[i] == b' ' && l[i + 1] == word[0] && l[i + 1 + n] == b' ' && l[i + 1..i + 1 + n] == *word {
            return true;
        }
        i += 1;
    }
    false
}

pub fn find(name: &str) -> Option<usize> {
    let word = name.as_bytes();
    if word.is_empty() {
        return None;
    }
    for i in 0..LANGS.len() {
        if listed(LANGS[i].names, word) {
            return Some(i);
        }
    }
    None
}

fn fill(out: &mut Vec<u8>, from: usize, to: usize, class: u8) {
    for i in from..to {
        out[i] = class;
    }
}

/// One class for each byte of `text`.
pub fn highlight(text: &[u8], lang: &Lang) -> Vec<u8> {
    let n = text.len();
    let mut out = vec![PLAIN; n];
    if lang.quotes.is_empty() {
        return out;
    }
    let quotes = lang.quotes.as_bytes();
    let mut i = 0;
    while i < n {
        let c = text[i];
        let from = i;
        // `#` in the middle of a word, as in `$#` or `a#b`, is not a comment.
        let spaced = i == 0 || !is_word(text[i - 1]) && text[i - 1] != b'$';
        if (starts(text, i, lang.line) || starts(text, i, lang.line2)) && (c != b'#' || spaced) {
            while i < n && text[i] != b'\n' {
                i += 1;
            }
            fill(&mut out, from, i, COMMENT);
        } else if starts(text, i, lang.open) {
            i += lang.open.len();
            while i < n && !starts(text, i, lang.close) {
                i += 1;
            }
            i += lang.close.len();
            if i > n {
                i = n;
            }
            fill(&mut out, from, i, COMMENT);
        } else if quotes.contains(&c) {
            let long = lang.triple && i + 2 < n && text[i + 1] == c && text[i + 2] == c;
            i += if long { 3 } else { 1 };
            while i < n {
                if text[i] == b'\\' {
                    i += 2;
                } else if long {
                    if text[i] == c && i + 2 < n && text[i + 1] == c && text[i + 2] == c {
                        i += 3;
                        break;
                    }
                    i += 1;
                } else if text[i] == c {
                    i += 1;
                    break;
                } else if text[i] == b'\n' && c != b'`' {
                    break;
                } else {
                    i += 1;
                }
            }
            if i > n {
                i = n;
            }
            // A string before a colon is a key.
            let key = i < n && text[i] == b':' && lang.keywords.len() < 40;
            fill(&mut out, from, i, if key { TYPE } else { STRING });
        } else if c.is_ascii_digit() {
            while i < n && (is_word(text[i]) || text[i] == b'.' && i + 1 < n && text[i + 1].is_ascii_digit()) {
                i += 1;
            }
            fill(&mut out, from, i, NUMBER);
        } else if c == b'@' && lang.at && i + 1 < n && is_word(text[i + 1]) {
            i += 1;
            while i < n && (is_word(text[i]) || text[i] == b'.') {
                i += 1;
            }
            fill(&mut out, from, i, ATTRIBUTE);
        } else if is_word(c) {
            while i < n && is_word(text[i]) {
                i += 1;
            }
            let word = &text[from..i];
            let class = if listed(lang.keywords, word) {
                KEYWORD
            } else if i < n && (text[i] == b'(' || text[i] == b'!' && i + 1 < n && text[i + 1] != b'=') {
                FUNCTION
            } else if c.is_ascii_uppercase() {
                TYPE
            } else {
                PLAIN
            };
            fill(&mut out, from, i, class);
        } else {
            if c > b' ' {
                out[i] = PUNCTUATION;
            }
            i += 1;
        }
    }
    out
}
