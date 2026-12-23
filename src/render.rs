//! Draws the window, one row of pixels at a time and a band of rows on each core. The whole
//! picture is never in memory.

use crate::fontdata::{ATLAS, EXTRA};
use crate::png::{Band, Encoder, join};
use crate::theme::{CLASSES, GUTTER, PLAIN, TITLE, Theme};

/// Everything is at 2x: these are pixels of the file.
const CELL_W: usize = 18;
const CELL_H: usize = 40;
const LINE_H: usize = 42;
const BAR: usize = 80;
const INSET: usize = 44;
const RADIUS: usize = 22;
const SOFT: usize = 72;
const DROP: usize = 28;
const DARK: u32 = 120;
const MAX_COLUMNS: usize = 560;
const NO_GLYPH: u16 = 0xffff;
const TAB: usize = 4;
/// Pixels that are worth a thread.
const BAND: usize = 350_000;
const MAX_BANDS: usize = 8;

pub struct Options {
    pub title: String,
    pub numbers: bool,
    pub first: usize,
    pub padding: usize,
    pub shadow: bool,
    pub bar: bool,
}

#[derive(Clone, Copy)]
struct Cell {
    glyph: u16,
    class: u8,
}

fn channel(color: u32, k: usize) -> u32 {
    color >> (16 - 8 * k as u32) & 255
}

fn mix(from: u32, to: u32, part: u32, whole: u32) -> u8 {
    ((from * (whole - part) + to * part + whole / 2) / whole) as u8
}

fn glyph(c: u32) -> u16 {
    if c == 32 || c == 160 {
        return NO_GLYPH;
    }
    if c > 32 && c < 127 {
        return (c - 32) as u16;
    }
    if c > 160 && c < 256 {
        return (c - 160 + 95) as u16;
    }
    let mut box_at = 0;
    for i in 0..EXTRA.len() {
        if EXTRA[i] == c {
            return (191 + i) as u16;
        }
        if EXTRA[i] == 0x25a1 {
            box_at = i;
        }
    }
    (191 + box_at) as u16
}

/// Splits highlighted text into lines of cells.
fn layout(text: &str, classes: &[u8]) -> Vec<Vec<Cell>> {
    let mut lines: Vec<Vec<Cell>> = Vec::new();
    let mut line: Vec<Cell> = Vec::new();
    let mut at = 0;
    for c in text.chars() {
        let class = if at < classes.len() { classes[at] } else { PLAIN };
        at += c.len_utf8();
        if c == '\n' {
            lines.push(line);
            line = Vec::new();
        } else if line.len() >= MAX_COLUMNS {
            line[MAX_COLUMNS - 1] = Cell { glyph: glyph(0x2026), class: GUTTER };
        } else if c == '\t' {
            let stop = (line.len() / TAB + 1) * TAB;
            while line.len() < stop {
                line.push(Cell { glyph: NO_GLYPH, class });
            }
        } else if c != '\r' && c as u32 != 0xfe0f && c as u32 != 0x200d {
            line.push(Cell { glyph: glyph(c as u32), class });
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

fn number(mut n: usize, digits: usize) -> Vec<Cell> {
    let mut cells = vec![Cell { glyph: NO_GLYPH, class: GUTTER }; digits];
    let mut i = digits;
    while i > 0 && n > 0 {
        i -= 1;
        cells[i].glyph = (16 + n % 10) as u16;
        n /= 10;
    }
    cells
}

/// How much of a pixel at distance `sqrt(d2)` from a circle's center is inside, of 256.
fn inside(dx: f32, dy: f32, radius: f32) -> u32 {
    let d = radius - (dx * dx + dy * dy).sqrt() + 0.5;
    if d <= 0.0 {
        0
    } else if d >= 1.0 {
        256
    } else {
        (d * 256.0) as u32
    }
}

/// A shadow's darkness along one axis, of 256: 0 far outside `from..to`, 256 well inside.
fn soften(size: usize, from: usize, to: usize) -> Vec<u32> {
    let mut v = vec![0u32; size];
    for i in 0..size {
        let a = (i + SOFT) as f32 - from as f32;
        let b = (to + SOFT) as f32 - i as f32;
        let near = if a < b { a } else { b };
        let mut t = near / (2 * SOFT) as f32;
        if t < 0.0 {
            t = 0.0;
        }
        if t > 1.0 {
            t = 1.0;
        }
        v[i] = (t * t * (3.0 - 2.0 * t) * 256.0) as u32;
    }
    v
}

fn draw(row: &mut [u8], x: usize, cells: &[Cell], line_y: usize, ink: &[[u8; 3]]) {
    for i in 0..cells.len() {
        let cell = cells[i];
        if cell.glyph == NO_GLYPH {
            continue;
        }
        let from = cell.glyph as usize * (CELL_W / 2 * CELL_H) + line_y * (CELL_W / 2);
        let bits = &ATLAS[from..from + CELL_W / 2];
        let colors = &ink[cell.class as usize * 16..cell.class as usize * 16 + 16];
        let left = 3 * (x + i * CELL_W);
        let out = &mut row[left..left + 3 * CELL_W];
        for k in 0..CELL_W / 2 {
            let b = bits[k];
            if b == 0 {
                continue;
            }
            let p = colors[(b >> 4) as usize];
            let q = colors[(b & 15) as usize];
            let o = 6 * k;
            out[o] = p[0];
            out[o + 1] = p[1];
            out[o + 2] = p[2];
            out[o + 3] = q[0];
            out[o + 4] = q[1];
            out[o + 5] = q[2];
        }
    }
}

/// Darkens pixels by `dark` where the shadow is full.
fn shade(px: &mut [u8], full: &[u32], dark: u32) {
    let n = full.len();
    let mut at = 0;
    let mut x = 0;
    while x < n {
        // In the middle the shadow is even, and eight bytes take two multiplications.
        while x + 8 <= n && full[x] == 256 && full[x + 7] == 256 {
            let light = 256 - dark as u64;
            for _ in 0..3 {
                let p = &mut px[at..at + 8];
                let v = u64::from_le_bytes([p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]]);
                let low = ((v & 0x00ff_00ff_00ff_00ff) * light) >> 8 & 0x00ff_00ff_00ff_00ff;
                let high = ((v >> 8 & 0x00ff_00ff_00ff_00ff) * light) & 0xff00_ff00_ff00_ff00;
                p.copy_from_slice(&(low | high).to_le_bytes());
                at += 8;
            }
            x += 8;
        }
        if x == n {
            break;
        }
        let light = 256 - (dark * full[x] >> 8);
        // All three channels in one multiplication, 16 bits apart.
        let p = &mut px[at..at + 3];
        let v = (p[0] as u64 | (p[1] as u64) << 16 | (p[2] as u64) << 32) * light as u64;
        p[0] = (v >> 8) as u8;
        p[1] = (v >> 24) as u8;
        p[2] = (v >> 40) as u8;
        at += 3;
        x += 1;
    }
}

pub fn render(text: &str, classes: &[u8], theme: &Theme, options: &Options) -> Vec<u8> {
    let lines = layout(text, classes);
    let mut columns = 0;
    for i in 0..lines.len() {
        if lines[i].len() > columns {
            columns = lines[i].len();
        }
    }
    let mut titles = layout(&options.title, &[]);
    let mut title = titles.swap_remove(0);
    title.truncate(columns.max(30) - 14);
    for i in 0..title.len() {
        title[i].class = TITLE;
    }
    let mut digits = 0;
    let mut n = options.first + lines.len() - 1;
    while options.numbers && n > 0 {
        digits += 1;
        n /= 10;
    }
    let gutter = if options.numbers { (digits + 2) * CELL_W } else { 0 };

    let pad = options.padding;
    let bar = if options.bar { BAR } else { INSET };
    let win_w = 2 * INSET + gutter + columns.max(30) * CELL_W;
    let win_h = bar + lines.len() * LINE_H + INSET;
    let width = win_w + 2 * pad;
    let height = win_h + 2 * pad;

    // The background depends only on x + y, so each row is a slice of this.
    let steps = width + height;
    let mut gradient: Vec<u8> = Vec::with_capacity(3 * steps);
    let half = (steps / 2) as u32;
    for t in 0..steps as u32 {
        for k in 0..3 {
            gradient.push(if t < half {
                mix(channel(theme.from, k), channel(theme.middle, k), t, half)
            } else {
                mix(channel(theme.middle, k), channel(theme.to, k), t - half, steps as u32 - half)
            });
        }
    }
    let window = [channel(theme.window, 0) as u8, channel(theme.window, 1) as u8, channel(theme.window, 2) as u8];
    let mut ink: Vec<[u8; 3]> = Vec::with_capacity(16 * CLASSES);
    for class in 0..CLASSES {
        for level in 0..16u32 {
            let mut p = [0u8; 3];
            for k in 0..3 {
                p[k] = mix(channel(theme.window, k), channel(theme.ink[class], k), level, 15);
            }
            ink.push(p);
        }
    }
    let mut blank: Vec<u8> = Vec::with_capacity(3 * win_w);
    for _ in 0..win_w {
        blank.extend_from_slice(&window);
    }
    let shade_x = soften(width, pad, pad + win_w);
    let shade_y = soften(height, pad + DROP, pad + DROP + win_h);

    let scene = Scene {
        options, lines, title, digits, gutter, bar, win_w, win_h, width, height, gradient, window, ink, blank, shade_x, shade_y,
    };
    // The number of bands depends on the picture alone, so the file is the same on any machine.
    let count = (width * height / BAND).max(1).min(MAX_BANDS);
    let mut bands: Vec<Option<Band>> = Vec::new();
    for _ in 0..count {
        bands.push(None);
    }
    std::thread::scope(|scope| {
        let scene = &scene;
        let mut k = 0;
        for slot in bands.iter_mut() {
            let from = height * k / count;
            let to = height * (k + 1) / count;
            k += 1;
            if k == count {
                *slot = Some(draw_band(scene, from, to));
            } else {
                scope.spawn(move || {
                    *slot = Some(draw_band(scene, from, to));
                });
            }
        }
    });
    let mut done: Vec<Band> = Vec::new();
    for band in bands {
        if let Some(band) = band {
            done.push(band);
        }
    }
    join(width, height, &done)
}

/// What every band needs.
struct Scene<'a> {
    options: &'a Options,
    lines: Vec<Vec<Cell>>,
    title: Vec<Cell>,
    digits: usize,
    gutter: usize,
    bar: usize,
    win_w: usize,
    win_h: usize,
    width: usize,
    height: usize,
    gradient: Vec<u8>,
    window: [u8; 3],
    ink: Vec<[u8; 3]>,
    blank: Vec<u8>,
    shade_x: Vec<u32>,
    shade_y: Vec<u32>,
}

fn draw_band(scene: &Scene, first: usize, end: usize) -> Band {
    let options = scene.options;
    let (lines, title, ink) = (&scene.lines, &scene.title, &scene.ink);
    let (gradient, blank, window) = (&scene.gradient, &scene.blank, scene.window);
    let (shade_x, shade_y) = (&scene.shade_x, &scene.shade_y);
    let (digits, gutter, bar) = (scene.digits, scene.gutter, scene.bar);
    let (win_w, win_h, width) = (scene.win_w, scene.win_h, scene.width);
    let pad = options.padding;
    let mut png = Encoder::new(width);
    let mut row = vec![0u8; 3 * width];
    let right = pad + win_w;
    // The pixels that the row above drew on.
    let mut before = (right, pad);
    for y in first..end {
        let in_window = y >= pad && y < pad + win_h;
        let wy = if in_window { y - pad } else { 0 };
        // How far this row is into a rounded corner, from the window's nearer edge.
        let edge = if wy < win_h - 1 - wy { wy } else { win_h - 1 - wy };
        let round = if in_window && edge < RADIUS { RADIUS } else { 0 };

        // Below the first corners, the window's inside is the row above's, but for its text.
        let steady = in_window && y > first && wy > RADIUS && round == 0;
        if steady {
            row[0..3 * pad].copy_from_slice(&gradient[3 * y..3 * (y + pad)]);
            row[3 * right..3 * width].copy_from_slice(&gradient[3 * (y + right)..3 * (y + width)]);
        } else {
            row.copy_from_slice(&gradient[3 * y..3 * (y + width)]);
        }
        if options.shadow && shade_y[y] > 0 {
            let dark = shade_y[y] * DARK / 256;
            let from = pad.saturating_sub(SOFT);
            let to = if right + SOFT < width { right + SOFT } else { width };
            // Inside the window only the rounded corners show it.
            let stop = if in_window { pad + round } else { to };
            shade(&mut row[3 * from..3 * stop], &shade_x[from..stop], dark);
            if in_window {
                shade(&mut row[3 * (right - round)..3 * to], &shade_x[right - round..to], dark);
            }
        }
        // The pixels that this row draws on.
        let mut drawn = (right, pad);
        if in_window {
            if !steady {
                row[3 * (pad + round)..3 * (right - round)].copy_from_slice(&blank[0..3 * (win_w - 2 * round)]);
            } else if before.0 < before.1 {
                row[3 * before.0..3 * before.1].copy_from_slice(&blank[0..3 * (before.1 - before.0)]);
            }
            for i in 0..round {
                let r = RADIUS as f32;
                let cover = inside(r - i as f32 - 0.5, r - edge as f32 - 0.5, r);
                for side in 0..2 {
                    let x = if side == 0 { pad + i } else { right - 1 - i };
                    for k in 0..3 {
                        row[3 * x + k] = mix(row[3 * x + k] as u32, window[k] as u32, cover, 256);
                    }
                }
            }
            if options.bar && wy < BAR {
                let middle = 40.0;
                if wy >= 27 && wy < 53 {
                    let lights = [0xff5f57u32, 0xfebc2e, 0x28c840];
                    for light in 0..3 {
                        let center = pad + INSET + 12 + light * 40;
                        drawn = (pad + INSET - 1, center + 13);
                        for x in center - 13..center + 13 {
                            let cover = inside(x as f32 + 0.5 - center as f32, wy as f32 + 0.5 - middle, 12.0);
                            for k in 0..3 {
                                row[3 * x + k] = mix(window[k] as u32, channel(lights[light], k), cover, 256);
                            }
                        }
                    }
                }
                let top = (BAR - CELL_H) / 2;
                if wy >= top && wy < top + CELL_H {
                    let x = pad + (win_w - title.len() * CELL_W) / 2;
                    draw(&mut row, x, title, wy - top, ink);
                    if title.len() > 0 {
                        let left = if drawn.0 < x { drawn.0 } else { x };
                        drawn = (left, x + title.len() * CELL_W);
                    }
                }
            } else if wy >= bar && wy < win_h - INSET {
                let line = (wy - bar) / LINE_H;
                let line_y = (wy - bar) % LINE_H;
                if line_y < CELL_H {
                    if options.numbers {
                        draw(&mut row, pad + INSET, &number(options.first + line, digits), line_y, ink);
                    }
                    draw(&mut row, pad + INSET + gutter, &lines[line], line_y, ink);
                    if gutter + lines[line].len() > 0 {
                        drawn = (pad + INSET, pad + INSET + gutter + lines[line].len() * CELL_W);
                    }
                }
            }
        }
        if steady {
            let from = if drawn.0 < before.0 { drawn.0 } else { before.0 };
            let to = if drawn.1 > before.1 { drawn.1 } else { before.1 };
            png.row_like_above(&row, &[(0, 3 * pad), (3 * from, 3 * to), (3 * right, 3 * width)]);
        } else if in_window && y > first {
            png.row_like_above(&row, &[(0, 3 * width)]);
        } else {
            png.row(&row);
        }
        before = drawn;
    }
    png.finish(end == scene.height)
}
