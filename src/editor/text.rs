use super::{Area, Editor, Mark, Tool};
use windows_sys::{
    Win32::{Foundation::SIZE, Graphics::Gdi::*, UI::Input::KeyboardAndMouse::*},
    core::w,
};

#[derive(Default, Clone, Copy)]
pub(super) struct Cursor {
    pub anchor: usize,
    pub head: usize,
}
impl Cursor {
    fn range(self) -> std::ops::Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    fn move_to(&mut self, pos: usize, extend: bool) {
        self.head = pos;
        if !extend {
            self.anchor = pos;
        }
    }
}

// Los índices se expresan en unidades UTF-16 igual que WM_CHAR y GDI.
fn prev(t: &[u16], i: usize) -> usize {
    if i >= 2 && (0xdc00..=0xdfff).contains(&t[i - 1]) && (0xd800..=0xdbff).contains(&t[i - 2]) {
        i - 2
    } else {
        i.saturating_sub(1)
    }
}
fn next(t: &[u16], i: usize) -> usize {
    if i + 1 < t.len() && (0xd800..=0xdbff).contains(&t[i]) && (0xdc00..=0xdfff).contains(&t[i + 1])
    {
        i + 2
    } else {
        (i + 1).min(t.len())
    }
}
pub(super) fn width(dc: HDC, t: &[u16]) -> i32 {
    let mut size = SIZE::default();
    if !t.is_empty() {
        unsafe {
            GetTextExtentPoint32W(dc, t.as_ptr(), t.len() as i32, &mut size);
        }
    }
    size.cx
}
impl Mark {
    pub(super) fn font(&self) -> HFONT {
        unsafe {
            CreateFontW(
                -self.font_size(),
                0,
                0,
                0,
                FW_SEMIBOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                ANTIALIASED_QUALITY as _,
                0,
                w!("Segoe UI"),
            )
        }
    }
    fn position(&self, dc: HDC, x: i32, y: Option<i32>) -> Option<usize> {
        if self.style.tool != Tool::Text || y.is_some_and(|y| !self.bounds.contains(x, y)) {
            return None;
        }
        if self.text.is_empty() {
            return y.is_none().then_some(0);
        }
        let mut size = SIZE::default();
        let mut fit = 0;
        let dx = (x - self.start.x).max(0);
        // Misma fuente que en pantalla. Medir solo al pulsar o arrastrar.
        unsafe {
            let font = self.font();
            if font.is_null() {
                return None;
            }
            let old = SelectObject(dc, font);
            let ok = GetTextExtentExPointW(
                dc,
                self.text.as_ptr(),
                self.text.len() as _,
                dx,
                &mut fit,
                std::ptr::null_mut(),
                &mut size,
            );
            let mut i = (fit as usize).min(self.text.len());
            if matches!(self.text.get(i), Some(0xdc00..=0xdfff)) {
                i = i.saturating_sub(1);
            }
            let j = next(&self.text, i);
            if i < j && 2 * dx >= width(dc, &self.text[..i]) + width(dc, &self.text[..j]) {
                i = j;
            }
            SelectObject(dc, old);
            DeleteObject(font);
            if ok == 0 || y.is_some_and(|y| y >= self.start.y + size.cy || dx > size.cx + 4) {
                None
            } else {
                Some(i)
            }
        }
    }
}
impl Editor {
    pub fn character(&mut self, ch: u16) -> Option<Area> {
        if !self.typing() {
            return None;
        }
        let m = self.draft.as_mut()?;
        let mut range = self.cursor.range();
        if ch == 8 || ch == 127 {
            if range.is_empty() {
                if ch == 8 {
                    range.start = prev(&m.text, range.start)
                } else {
                    range.end = next(&m.text, range.end)
                }
            }
            self.cursor.move_to(range.start, false);
            m.text.drain(range);
        } else if ch >= 32 && m.text.len() - range.len() < 4096 {
            self.cursor.move_to(range.start + 1, false);
            m.text.splice(range, [ch]);
        } else {
            return None;
        }
        Some(m.bounds)
    }

    pub fn text_key(&mut self, key: u16, shift: bool, ctrl: bool) -> Option<Area> {
        if !self.typing() {
            return None;
        }
        if key == VK_DELETE {
            return self.character(127);
        }
        let m = self.draft.as_ref()?;
        let t = &m.text;
        let range = self.cursor.range();
        let pos = match key {
            VK_A if ctrl => {
                self.cursor = Cursor {
                    anchor: 0,
                    head: t.len(),
                };
                return Some(m.bounds);
            }
            VK_HOME => 0,
            VK_END => t.len(),
            VK_LEFT if !shift && !range.is_empty() => range.start,
            VK_RIGHT if !shift && !range.is_empty() => range.end,
            VK_LEFT => prev(t, self.cursor.head),
            VK_RIGHT => next(t, self.cursor.head),
            _ => return None,
        };
        self.cursor.move_to(pos, shift);
        Some(m.bounds)
    }

    pub fn point_text(&mut self, x: i32, y: Option<i32>, extend: bool) -> Option<Area> {
        let m = self.draft.as_ref()?;
        let pos = m.position(self.dc, x, y)?;
        self.cursor.move_to(pos, extend);
        Some(m.bounds)
    }

    pub fn reopen(&mut self, clip: Area, x: i32, y: i32) -> Result<Option<Area>, &'static str> {
        if self.active() || self.style.tool != Tool::Text || !clip.contains(x, y) {
            return Ok(None);
        }
        let Some((index, pos)) = self
            .done
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, m)| m.position(self.dc, x, Some(y)).map(|p| (i, p)))
        else {
            return Ok(None);
        };
        let draft = self.done[index].clone();
        self.replay(Some(index))?;
        let dirty = draft.bounds;
        self.cursor.move_to(pos, false);
        self.editing = Some(index);
        self.draft = Some(draft);
        Ok(Some(dirty))
    }
}
