mod drawing;
mod text;
mod tiles;
use crate::{capture::Frame, selection::Area};
use std::ptr::null_mut;
use tiles::Original;
use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::*};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Pen,
    Arrow,
    Box,
    Text,
    Highlight,
    Mosaic,
}

// COLORREF de Windows (0x00BBGGRR).
pub const COLORS: [u32; 7] = [
    0x4444ef, 0x1296ff, 0x36e9ff, 0x80de34, 0xff9b20, 0xffffff, 0x171311,
];
pub const WEIGHTS: [i32; 3] = [2, 4, 8];
#[derive(Clone, Copy)]
pub struct Style {
    pub tool: Tool,
    pub color: u32,
    pub weight: i32,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            color: COLORS[0],
            weight: 4,
        }
    }
}

#[derive(Clone)]
struct Mark {
    style: Style,
    clip: Area,
    start: POINT,
    end: POINT,
    path: Vec<POINT>,
    text: Vec<u16>,
    bounds: Area,
}

fn span(a: POINT, b: POINT, pad: i32) -> Area {
    Area {
        l: a.x.min(b.x) - pad,
        t: a.y.min(b.y) - pad,
        r: a.x.max(b.x) + pad + 1,
        b: a.y.max(b.y) + pad + 1,
    }
}
impl Area {
    pub fn intersect(self, b: Self) -> Self {
        Self {
            l: self.l.max(b.l),
            t: self.t.max(b.t),
            r: self.r.min(b.r),
            b: self.b.min(b.b),
        }
    }
    pub fn union(self, b: Self) -> Self {
        Self {
            l: self.l.min(b.l),
            t: self.t.min(b.t),
            r: self.r.max(b.r),
            b: self.b.max(b.b),
        }
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.l..self.r).contains(&x) && (self.t..self.b).contains(&y)
    }
}

impl Mark {
    fn region(&self) -> Area {
        let margin = match self.style.tool {
            Tool::Arrow => self.style.weight * 6 + 4,
            Tool::Text => {
                return Area {
                    l: self.start.x,
                    t: self.start.y,
                    r: self.clip.r,
                    b: self.start.y + self.font_size() * 2,
                }
                .intersect(self.clip);
            }
            Tool::Highlight | Tool::Mosaic => 0,
            _ => self.style.weight + 1,
        };
        span(self.start, self.end, margin).intersect(self.clip)
    }
    fn font_size(&self) -> i32 {
        12 + 3 * self.style.weight
    }
    fn usable(&self) -> bool {
        match self.style.tool {
            Tool::Text => !self.text.is_empty(),
            Tool::Pen => true,
            _ => self.start.x != self.end.x || self.start.y != self.end.y,
        }
    }
}

// Una revisión conserva solo la línea anterior y su posición en el historial.
struct Revision {
    depth: usize,
    index: usize,
    text: Vec<u16>,
}
enum Redo {
    Add(Mark),
    Edit(Revision),
}
pub struct Editor {
    editing: Option<usize>,
    revisions: Vec<Revision>,
    cursor: text::Cursor,
    pub frame: Frame,
    dc: HDC,
    pub style: Style,
    draft: Option<Mark>,
    done: Vec<Mark>,
    undone: Vec<Redo>,
    original: Original,
}
impl Drop for Editor {
    fn drop(&mut self) {
        // Destruir el DC deselecciona la DIB antes de liberar Frame.
        unsafe {
            DeleteDC(self.dc);
        }
    }
}

impl Editor {
    pub fn new(frame: Frame) -> Result<Self, &'static str> {
        // Un único DC de memoria para la captura y las anotaciones.
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        if dc.is_null() {
            return Err("No se pudo preparar la vista.");
        }
        let editor = Self {
            frame,
            dc,
            style: Style::default(),
            draft: None,
            editing: None,
            revisions: Vec::new(),
            cursor: text::Cursor::default(),
            done: Vec::new(),
            undone: Vec::new(),
            original: Original::default(),
        };
        if unsafe { SelectObject(dc, editor.frame.handle()) }.is_null() {
            return Err("No se pudo mostrar la imagen.");
        }
        Ok(editor)
    }
    pub fn dc(&self) -> HDC {
        self.dc
    }
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty() || self.draft.is_some()
    }
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }
    pub fn active(&self) -> bool {
        self.draft.is_some()
    }
    pub fn typing(&self) -> bool {
        self.active() && self.style.tool == Tool::Text
    }

    pub fn begin(&mut self, clip: Area, x: i32, y: i32) -> Option<Area> {
        if !clip.contains(x, y) || self.style.tool == Tool::Select || self.active() {
            return None;
        }
        self.cursor = text::Cursor::default();
        let p = POINT { x, y };
        let mut m = Mark {
            style: self.style,
            clip,
            start: p,
            end: p,
            path: Vec::new(),
            text: Vec::new(),
            bounds: Area::default(),
        };
        if self.style.tool == Tool::Pen {
            m.path.push(p);
        }
        m.bounds = m.region();
        let dirty = m.bounds;
        self.draft = Some(m);
        Some(dirty)
    }
    pub fn extend(&mut self, x: i32, y: i32) -> Option<Area> {
        let m = self.draft.as_mut()?;
        if m.style.tool == Tool::Text {
            return None;
        }
        let p = POINT {
            x: x.clamp(m.clip.l, m.clip.r - 1),
            y: y.clamp(m.clip.t, m.clip.b - 1),
        };
        if p.x == m.end.x && p.y == m.end.y {
            return None;
        }
        let old = m.end;
        m.end = p;
        if m.style.tool == Tool::Pen {
            m.path.push(p);
            let segment = span(old, p, m.style.weight + 1).intersect(m.clip);
            m.bounds = m.bounds.union(segment);
            return Some(segment);
        }
        let prev = m.bounds;
        m.bounds = m.region();
        Some(prev.union(m.bounds))
    }

    fn replay(&mut self, skip: Option<usize>) -> Result<(), &'static str> {
        flush()?;
        self.original.restore(&mut self.frame);
        for (i, m) in self.done.iter().enumerate() {
            if Some(i) != skip {
                m.render(self.dc, &mut self.frame)?;
            }
        }
        Ok(())
    }
    fn swap_revision(&mut self, r: &mut Revision) -> Result<Area, &'static str> {
        std::mem::swap(&mut self.done[r.index].text, &mut r.text);
        if let Err(e) = self.replay(None) {
            std::mem::swap(&mut self.done[r.index].text, &mut r.text);
            return Err(e);
        }
        Ok(self.done[r.index].bounds)
    }
    pub fn cancel(&mut self) -> Result<Option<Area>, &'static str> {
        if self.editing.is_some() {
            self.replay(None)?;
            self.editing = None;
        }
        Ok(self.draft.take().map(|m| m.bounds))
    }
    pub fn finish(&mut self) -> Result<Option<Area>, &'static str> {
        if let Some(index) = self.editing {
            let Some(draft) = self.draft.as_mut() else {
                return Ok(None);
            };
            if self.done[index].text == draft.text {
                return self.cancel();
            }
            let mut r = Revision {
                depth: self.done.len(),
                index,
                text: std::mem::take(&mut draft.text),
            };
            let dirty = match self.swap_revision(&mut r) {
                Ok(a) => a,
                Err(e) => {
                    if let Some(m) = self.draft.as_mut() {
                        m.text = r.text;
                    }
                    return Err(e);
                }
            };
            self.revisions.push(r);
            self.editing = None;
            self.draft = None;
            self.undone.clear();
            return Ok(Some(dirty));
        }
        let Some(mark) = self.draft.take() else {
            return Ok(None);
        };
        let bounds = mark.bounds;
        if mark.usable() {
            if let Err(err) = self.apply(&mark) {
                self.draft = Some(mark);
                return Err(err);
            }
            self.done.push(mark);
            self.undone.clear();
        }
        Ok(Some(bounds))
    }
    fn apply(&mut self, m: &Mark) -> Result<(), &'static str> {
        // Sincronizar antes de acceder a la memoria de la DIB desde la CPU.
        flush()?;
        self.original.remember(&self.frame, m);
        m.render(self.dc, &mut self.frame)
    }
    pub fn undo(&mut self) -> Result<Option<Area>, &'static str> {
        if self.active() {
            return self.cancel();
        }
        if self
            .revisions
            .last()
            .is_some_and(|r| r.depth == self.done.len())
            && let Some(mut r) = self.revisions.pop()
        {
            let result = self.swap_revision(&mut r);
            if result.is_ok() {
                self.undone.push(Redo::Edit(r))
            } else {
                self.revisions.push(r)
            }
            return result.map(Some);
        }
        let Some(last) = self.done.last() else {
            return Ok(None);
        };
        let dirty = last.bounds;
        self.replay(Some(self.done.len() - 1))?;
        if let Some(m) = self.done.pop() {
            self.undone.push(Redo::Add(m))
        }
        if self.done.is_empty() {
            self.original = Original::default();
        }
        Ok(Some(dirty))
    }
    pub fn redo(&mut self) -> Result<Option<Area>, &'static str> {
        if self.active() {
            return Ok(None);
        }
        let m = match self.undone.pop() {
            None => return Ok(None),
            Some(Redo::Add(m)) => m,
            Some(Redo::Edit(mut r)) => {
                let result = self.swap_revision(&mut r);
                if result.is_ok() {
                    self.revisions.push(r)
                } else {
                    self.undone.push(Redo::Edit(r))
                }
                return result.map(Some);
            }
        };
        if let Err(e) = self.apply(&m) {
            self.undone.push(Redo::Add(m));
            return Err(e);
        }
        let dirty = m.bounds;
        self.done.push(m);
        Ok(Some(dirty))
    }
    pub fn preview(&self, dc: HDC) {
        if let Some(m) = &self.draft {
            let _ = m.draw(dc, Some(self.cursor));
        }
    }
}
fn flush() -> Result<(), &'static str> {
    if unsafe { GdiFlush() } == 0 {
        Err("Windows no pudo completar el dibujo.")
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
