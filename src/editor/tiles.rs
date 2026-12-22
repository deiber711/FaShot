use super::{Area, Frame, Mark, Tool, span};
use std::collections::HashMap;
use windows_sys::Win32::Foundation::POINT;

const SIDE: i32 = 72;
#[derive(Default)]
pub(super) struct Original {
    pub(super) tiles: HashMap<(i32, i32), Vec<u8>>,
}

fn tile(frame: &Frame, x: i32, y: i32) -> Area {
    Area {
        l: x,
        t: y,
        r: (x + SIDE).min(frame.bounds.width),
        b: (y + SIDE).min(frame.bounds.height),
    }
}
impl Original {
    fn save(&mut self, frame: &Frame, a: Area) {
        let stride = frame.bounds.width as usize * 4;
        for y in (a.t / SIDE * SIDE..a.b).step_by(SIDE as usize) {
            for x in (a.l / SIDE * SIDE..a.r).step_by(SIDE as usize) {
                self.tiles.entry((x, y)).or_insert_with(|| {
                    let t = tile(frame, x, y);
                    let bytes = t.width() as usize * 4;
                    let mut data = Vec::with_capacity(bytes * t.height() as usize);
                    for row in t.t..t.b {
                        let start = row as usize * stride + x as usize * 4;
                        data.extend_from_slice(&frame.pixels()[start..start + bytes]);
                    }
                    data
                });
            }
        }
    }

    // Subdividir segmentos largos evita guardar todo el rectángulo de una diagonal.
    fn line(&mut self, frame: &Frame, m: &Mark, a: POINT, b: POINT) {
        let dx = i64::from(b.x - a.x);
        let dy = i64::from(b.y - a.y);
        let n = 1 + dx.abs().max(dy.abs()) / i64::from(SIDE);
        let mut last = a;
        for i in 1..=n {
            let p = POINT {
                x: a.x + (dx * i / n) as i32,
                y: a.y + (dy * i / n) as i32,
            };
            self.save(frame, span(last, p, m.style.weight + 2).intersect(m.clip));
            last = p;
        }
    }

    pub fn remember(&mut self, frame: &Frame, m: &Mark) {
        // Cada bloque se conserva una sola vez, incluso al superponer trazos.
        let a = m.start;
        let b = m.end;
        match m.style.tool {
            Tool::Pen if m.path.len() > 1 => {
                for pair in m.path.windows(2) {
                    self.line(frame, m, pair[0], pair[1]);
                }
            }
            Tool::Arrow => {
                self.line(frame, m, a, b);
                self.save(frame, span(b, b, m.style.weight * 6 + 4).intersect(m.clip));
            }
            Tool::Box => {
                for corner in [POINT { x: a.x, y: b.y }, POINT { x: b.x, y: a.y }] {
                    self.line(frame, m, a, corner);
                    self.line(frame, m, corner, b);
                }
            }
            _ => self.save(frame, m.bounds),
        }
    }
    pub fn restore(&self, frame: &mut Frame) {
        let stride = frame.bounds.width as usize * 4;
        for (&(x, y), data) in &self.tiles {
            let bytes = tile(frame, x, y).width() as usize * 4;
            for (i, row) in data.chunks_exact(bytes).enumerate() {
                let start = (y as usize + i) * stride + x as usize * 4;
                frame.pixels_mut()[start..start + bytes].copy_from_slice(row);
            }
        }
    }
}
