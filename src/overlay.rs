use crate::{
    capture, clipboard, export,
    selection::{Area, Drag},
};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

use crate::editor::{COLORS, Editor, Tool};
use crate::toolbar::{self, Action};

struct View {
    editor: RefCell<Editor>,
    screens: toolbar::Screens,
    desktop: Area,

    hidden: Cell<bool>,
    area: Cell<Area>,
    drag: Cell<Option<Drag>>,
    hover: Cell<Option<Action>>,
}
thread_local! {static ACTIVE: Cell<Option<Rc<View>>>=const {Cell::new(None)};}
fn current() -> Option<Rc<View>> {
    ACTIVE.with(|slot| {
        let view = slot.take();
        slot.set(view.clone());
        view
    })
}
pub fn start(hwnd: HWND) -> Result<(), &'static str> {
    if current().is_some() {
        unsafe {
            SetForegroundWindow(hwnd);
        }
        return Ok(());
    }
    let frame = capture::desktop()?;
    let b = &frame.bounds;
    let (x, y, w, h) = (b.x, b.y, b.width, b.height);
    // La ventana emergente abarca el escritorio virtual, incluso con origen negativo.
    unsafe {
        let view = Rc::new(View {
            editor: RefCell::new(Editor::new(frame)?),
            screens: toolbar::Screens::detect(x, y, w, h),
            desktop: Area {
                l: 0,
                t: 0,
                r: w,
                b: h,
            },

            hidden: Cell::default(),
            area: Cell::default(),
            drag: Cell::default(),
            hover: Cell::default(),
        });
        ACTIVE.set(Some(view));
        if SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW) == 0 {
            ACTIVE.take();
            return Err("No se pudo abrir la selección.");
        }
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        InvalidateRect(hwnd, null(), 0);
        crate::settings::pause(hwnd);
        UpdateWindow(hwnd);
    }
    Ok(())
}
fn hide(hwnd: HWND) {
    ACTIVE.take();
    unsafe {
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
        ShowWindow(hwnd, SW_HIDE);
        crate::settings::resume(hwnd);
    }
}

impl View {
    fn bar(&self, a: Area) -> RECT {
        self.screens.bar(a)
    }
    fn action_at(&self, x: i32, y: i32) -> Option<Action> {
        let a = self.area.get();
        if !a.valid() || self.hidden.get() {
            return None;
        }
        let bar = self.bar(a);
        if x < bar.left || y < bar.top || x >= bar.right || y >= bar.bottom {
            return None;
        }
        toolbar::hit(bar, x, y)
    }
    fn refresh(&self, hwnd: HWND, dirty: Option<Area>) {
        unsafe {
            if let Some(a) = dirty {
                InvalidateRect(hwnd, &a.rect(), 0);
            }
            if !self.hidden.get() {
                InvalidateRect(hwnd, &self.bar(self.area.get()), 0);
            }
        }
    }
    fn update(&self, hwnd: HWND, result: Result<Option<Area>, &'static str>) -> bool {
        match result {
            Ok(area) => {
                self.refresh(hwnd, area);
                true
            }
            Err(e) => {
                crate::error(hwnd, e);
                false
            }
        }
    }
    fn finish(&self, hwnd: HWND) -> bool {
        let result = self.editor.borrow_mut().finish();
        self.update(hwnd, result)
    }
    fn perform(&self, hwnd: HWND, action: Action) {
        let a = self.area.get();
        if !a.valid() {
            return;
        }
        if matches!(action, Action::Undo | Action::Redo) {
            let res = if action == Action::Undo {
                self.editor.borrow_mut().undo()
            } else {
                self.editor.borrow_mut().redo()
            };
            self.update(hwnd, res);
            return;
        }
        if action == Action::Cancel {
            hide(hwnd);
            return;
        }
        if !self.finish(hwnd) {
            return;
        }
        // No mantener préstamos durante diálogos modales: Windows puede volver a WM_PAINT.
        match action {
            Action::Copy => {
                // Abrir el portapapeles puede provocar mensajes síncronos.
                let prepared = clipboard::prepare(&self.editor.borrow().frame, a);
                let result = prepared.and_then(|dib| clipboard::copy(hwnd, dib));
                match result {
                    Ok(()) => hide(hwnd),
                    Err(e) => crate::error(hwnd, e),
                }
            }
            Action::Save | Action::Quick => {
                let quick = action == Action::Quick;
                let destination = export::destination(hwnd, quick);
                // Un cambio de monitor puede haber cerrado esta sesión durante el diálogo.
                if !current().is_some_and(|v| std::ptr::eq(v.as_ref(), self)) {
                    return;
                }
                let result = destination.and_then(|path| {
                    let Some(path) = path else { return Ok(false) };
                    export::save(&path, &self.editor.borrow().frame, a, quick)?;
                    Ok(true)
                });
                match result {
                    Ok(true) => hide(hwnd),
                    Ok(false) => unsafe {
                        SetForegroundWindow(hwnd);
                        SetFocus(hwnd);
                    },
                    Err(e) => crate::error(hwnd, &e.to_string()),
                }
            }
            Action::Choose(tool) => {
                let mut editor = self.editor.borrow_mut();
                if tool == Tool::Highlight && editor.style.tool != Tool::Highlight {
                    editor.style.color = COLORS[2];
                }
                let handles_changed = (editor.style.tool == Tool::Select) != (tool == Tool::Select);
                editor.style.tool = tool;
                drop(editor);
                if handles_changed {
                    invalidate_border(hwnd, a, a);
                }
            }
            Action::Color(color) => self.editor.borrow_mut().style.color = color,
            Action::Weight(weight) => self.editor.borrow_mut().style.weight = weight,
            _ => {}
        }
    }
    fn change(&self, hwnd: HWND, next: Area) {
        let old = self.area.replace(next);
        if old == next {
            return;
        }
        // Invalidar las franjas que cambian, excluyendo el interior común.
        unsafe {
            for s in [old, next] {
                if !self.hidden.get() || !s.valid() {
                    InvalidateRect(hwnd, &self.bar(s), 0);
                }
                if !s.valid() {
                    continue;
                }
                invalidate_border(hwnd, s, old.intersect(next));
            }
        }
    }
    fn paint(&self, hwnd: HWND) {
        // BeginPaint limita todas las operaciones a la región invalidada.
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let p = ps.rcPaint;
            let (x, y, w, h) = (p.left, p.top, p.right - p.left, p.bottom - p.top);
            let a = self.area.get();
            if w > 0 && h > 0 {
                let editor = self.editor.borrow();
                let saved = SaveDC(dc);
                if a.valid() {
                    BitBlt(
                        dc,
                        a.l,
                        a.t,
                        a.width(),
                        a.height(),
                        editor.dc(),
                        a.l,
                        a.t,
                        SRCCOPY,
                    );
                    editor.preview(dc);
                    selection_frame(dc, a, editor.style.tool == Tool::Select);
                    ExcludeClipRect(dc, a.l, a.t, a.r, a.b);
                }
                // Evitar el sombreado cuando el repintado solo afecta al interior.
                if RectVisible(dc, &p) != 0 {
                    PatBlt(dc, x, y, w, h, BLACKNESS);
                    GdiAlphaBlend(
                        dc,
                        x,
                        y,
                        w,
                        h,
                        editor.dc(),
                        x,
                        y,
                        w,
                        h,
                        BLENDFUNCTION {
                            SourceConstantAlpha: 135,
                            ..Default::default()
                        },
                    );
                }
                RestoreDC(dc, saved);

                if !self.hidden.get() || !a.valid() {
                    toolbar::paint(
                        self.screens.font(a),
                        dc,
                        self.bar(a),
                        a,
                        &editor,
                        self.hover.get(),
                    );
                }
            }
            EndPaint(hwnd, &ps);
        }
    }
}

const GRIP: i32 = 7;
fn invalidate_border(hwnd: HWND, s: Area, common: Area) {
    // No repintar el interior común al ajustar la selección. Incluir los ocho tiradores.
    let (l, t, r, b) = (
        common.l + GRIP,
        common.t + GRIP,
        common.r - GRIP,
        common.b - GRIP,
    );
    if l >= r || t >= b {
        invalidate(hwnd, Some(s));
        return;
    }
    for strip in [
        Area { b: t, ..s },
        Area { t: b, ..s },
        Area { t, b, r: l, ..s },
        Area { t, b, l: r, ..s },
    ] {
        invalidate(hwnd, Some(strip));
    }
}

fn selection_frame(dc: HDC, a: Area, handles: bool) {
    // Solo se dibuja sobre el DC de pantalla, nunca sobre el bitmap exportado.
    unsafe {
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, 0xffd058);
        FrameRect(dc, &a.rect(), brush);
        if !handles || a.width() < GRIP * 4 || a.height() < GRIP * 4 {
            return;
        }
        let xs = [a.l, (a.l + a.r - GRIP) / 2, a.r - GRIP];
        let ys = [a.t, (a.t + a.b - GRIP) / 2, a.b - GRIP];
        for (i, &x) in xs.iter().enumerate() {
            for (j, &y) in ys.iter().enumerate() {
                if i == 1 && j == 1 {
                    continue;
                }
                let rect = RECT {
                    left: x,
                    top: y,
                    right: x + GRIP,
                    bottom: y + GRIP,
                };
                if RectVisible(dc, &rect) == 0 {
                    continue;
                }
                SetDCBrushColor(dc, 0xffffff);
                FillRect(dc, &rect, brush);
                SetDCBrushColor(dc, 0x543114);
                FrameRect(dc, &rect, brush);
            }
        }
    }
}

fn invalidate(hwnd: HWND, dirty: Option<Area>) {
    if let Some(r) = dirty {
        unsafe {
            InvalidateRect(hwnd, &r.rect(), 0);
        }
    }
}

impl View {
    fn down(&self, hwnd: HWND, x: i32, y: i32) {
        if let Some(action) = self.action_at(x, y) {
            self.perform(hwnd, action);
            return;
        }
        let a = self.area.get();
        if a.valid() && !self.hidden.get() && unsafe { PtInRect(&self.bar(a), POINT { x, y }) } != 0
        {
            return;
        }
        if self.editor.borrow().typing() {
            let dirty = self
                .editor
                .borrow_mut()
                .point_text(x, Some(y), unsafe { GetKeyState(VK_SHIFT as i32) < 0 });
            if dirty.is_some() {
                unsafe {
                    SetCapture(hwnd);
                }
                invalidate(hwnd, dirty);
                return;
            }
        }
        if self.editor.borrow().active() && !self.finish(hwnd) {
            return;
        }
        let tool = self.editor.borrow().style.tool;
        if a.valid() && tool != Tool::Select {
            if tool == Tool::Text {
                let result = self.editor.borrow_mut().reopen(a, x, y);
                match result {
                    Ok(Some(r)) => {
                        unsafe {
                            SetCapture(hwnd);
                        }
                        self.refresh(hwnd, Some(r));
                        return;
                    }
                    Err(e) => {
                        crate::error(hwnd, e);
                        return;
                    }
                    Ok(None) => {}
                }
            }
            let dirty = self.editor.borrow_mut().begin(a, x, y);
            if dirty.is_some() {
                unsafe {
                    SetCapture(hwnd);
                }
                self.refresh(hwnd, dirty);
            }
            return;
        }
        unsafe {
            SetCapture(hwnd);
        }
        let drag = a.drag(x, y);
        self.hover.set(None);
        self.drag.set(Some(drag));
        if matches!(drag, Drag::New(..)) {
            self.hidden.set(false);
            self.change(hwnd, Area::default());
        }
    }
    fn pointer(&self, hwnd: HWND, x: i32, y: i32, up: bool) {
        let a = self.area.get();
        let drawing = {
            let e = self.editor.borrow();
            e.active() && !e.typing()
        };
        if self.editor.borrow().typing() && unsafe { GetCapture() == hwnd } {
            let dirty = self.editor.borrow_mut().point_text(x, None, true);
            invalidate(hwnd, dirty);
            if up {
                unsafe {
                    ReleaseCapture();
                }
            }
        } else if drawing {
            invalidate(hwnd, self.editor.borrow_mut().extend(x, y));
            if up {
                self.finish(hwnd);
                unsafe {
                    ReleaseCapture();
                }
            }
        } else if let Some(d) = self.drag.get() {
            self.change(hwnd, d.update(a, x, y, self.desktop.r, self.desktop.b));
            if up {
                self.drag.set(None);
                unsafe {
                    ReleaseCapture();
                }
            }
        }
        let area = self.area.get();
        let over = if !drawing && self.drag.get().is_none() {
            self.action_at(x, y)
        } else {
            None
        };
        let previous = self.hover.replace(over);
        if previous != over && !self.hidden.get() {
            toolbar::invalidate_hover(hwnd, self.bar(area), previous, over);
        }
        let tool = self.editor.borrow().style.tool;
        let cursor = if over.is_some() {
            IDC_HAND
        } else if tool == Tool::Text {
            IDC_IBEAM
        } else if tool != Tool::Select {
            IDC_CROSS
        } else {
            match self.drag.get().unwrap_or_else(|| area.drag(x, y)) {
                Drag::New(..) => IDC_CROSS,
                Drag::Move(..) => IDC_SIZEALL,
                Drag::Resize(_, 0, _) => IDC_SIZENS,
                Drag::Resize(_, _, 0) => IDC_SIZEWE,
                Drag::Resize(_, dx, dy) if dx == dy => IDC_SIZENWSE,
                _ => IDC_SIZENESW,
            }
        };
        unsafe {
            SetCursor(LoadCursorW(null_mut(), cursor));
        }
    }
    fn key(&self, hwnd: HWND, key: u16, repeat: bool) {
        let a = self.area.get();
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT as i32) < 0 };
        if key == VK_ESCAPE {
            let result = self.editor.borrow_mut().cancel();
            let cancelled = match result {
                Ok(d) => d,
                Err(e) => {
                    crate::error(hwnd, e);
                    return;
                }
            };
            if cancelled.is_some() {
                self.refresh(hwnd, cancelled);
                unsafe {
                    if GetCapture() == hwnd {
                        ReleaseCapture();
                    }
                }
            } else if !repeat {
                hide(hwnd)
            }
            return;
        }
        if !a.valid() && key == VK_A && ctrl {
            self.change(hwnd, self.desktop);
            return;
        }
        if !a.valid() || self.drag.get().is_some() {
            return;
        }
        let typing = self.editor.borrow().typing();
        if !typing && self.editor.borrow().active() {
            return;
        }
        if typing {
            let dirty = self.editor.borrow_mut().text_key(key, shift, ctrl);
            if dirty.is_some() {
                invalidate(hwnd, dirty);
                return;
            }
        }
        if key == VK_TAB && !repeat {
            self.hover.set(None);
            self.hidden.set(!self.hidden.get());
            unsafe {
                InvalidateRect(hwnd, &self.bar(a), 0);
            }
        } else if ctrl && (key == VK_Z || key == VK_Y) {
            self.perform(
                hwnd,
                if key == VK_Y || shift {
                    Action::Redo
                } else {
                    Action::Undo
                },
            );
        } else if key == VK_RETURN && typing {
            self.finish(hwnd);
        } else if !repeat && (key == VK_RETURN || (ctrl && key == VK_C)) {
            self.perform(hwnd, Action::Copy);
        } else if !repeat && ctrl && key == VK_S {
            self.perform(hwnd, if shift { Action::Quick } else { Action::Save });
        } else if ctrl && key == VK_A {
            if self.finish(hwnd) {
                self.change(hwnd, self.desktop);
            }
        } else if !typing && !ctrl {
            let tools = [
                Tool::Select,
                Tool::Pen,
                Tool::Arrow,
                Tool::Box,
                Tool::Text,
                Tool::Highlight,
                Tool::Mosaic,
            ];
            if (VK_1..=VK_7).contains(&key) {
                self.perform(hwnd, Action::Choose(tools[(key - VK_1) as usize]));
            } else if (VK_LEFT..=VK_DOWN).contains(&key) {
                let step = if shift { 10 } else { 1 };
                let dx = step * ((key == VK_RIGHT) as i32 - (key == VK_LEFT) as i32);
                let dy = step * ((key == VK_DOWN) as i32 - (key == VK_UP) as i32);
                self.change(
                    hwnd,
                    Drag::Move(0, 0).update(a, a.l + dx, a.t + dy, self.desktop.r, self.desktop.b),
                );
            }
        }
    }
}

pub fn handle(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    let v = current()?;
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    // La referencia local mantiene la vista viva incluso si Windows reentra.
    match msg {
        WM_PAINT => v.paint(hwnd),
        WM_ERASEBKGND => return Some(1),
        WM_CLOSE | WM_RBUTTONUP | WM_DISPLAYCHANGE => hide(hwnd),
        WM_LBUTTONDOWN => v.down(hwnd, x, y),
        WM_MOUSEMOVE | WM_LBUTTONUP => v.pointer(hwnd, x, y, msg == WM_LBUTTONUP),
        WM_CAPTURECHANGED => {
            v.drag.set(None);
            if !v.editor.borrow().typing() {
                let result = v.editor.borrow_mut().cancel();
                if !matches!(result, Ok(None)) {
                    v.update(hwnd, result);
                }
            }
        }
        WM_KEYDOWN => v.key(hwnd, wp as u16, lp & (1 << 30) != 0),
        WM_CHAR => invalidate(hwnd, v.editor.borrow_mut().character(wp as u16)),
        WM_LBUTTONDBLCLK => {
            if v.editor.borrow().style.tool == Tool::Select
                && v.area.get().contains(x, y)
                && v.action_at(x, y).is_none()
            {
                v.perform(hwnd, Action::Copy);
            } else {
                v.down(hwnd, x, y);
                if v.editor.borrow().typing() && v.action_at(x, y).is_none() {
                    unsafe {
                        ReleaseCapture();
                    }
                    invalidate(hwnd, v.editor.borrow_mut().text_key(VK_A, false, true));
                }
            }
        }
        _ => return None,
    }
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{Bounds, Frame};
    use windows_sys::core::w;

    #[test]
    fn toolbar_to_output() {
        // Ventana de mensajes sin escritorio visible, sin registrar atajos ni modificar el portapapeles.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!hwnd.is_null());
        let desktop = Area {
            l: 0,
            t: 0,
            r: 720,
            b: 430,
        };
        let a = Area {
            l: 36,
            t: 26,
            r: 684,
            b: 296,
        };
        let allocate = || {
            Frame::allocate(Bounds {
                x: 0,
                y: 0,
                width: desktop.r,
                height: desktop.b,
            })
            .unwrap()
        };
        let mut frame = allocate();
        for (i, p) in frame
            .pixels_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let x = i % 720;
            let y = i / 720;
            let b = if x > 410 && x < 650 && y > 160 && y < 250 {
                (x * 13 + y * 5) as u8
            } else {
                245
            };
            p.copy_from_slice(&[b, b, b, 0]);
        }
        let view = Rc::new(View {
            editor: RefCell::new(Editor::new(frame).unwrap()),
            screens: toolbar::Screens::single(desktop),
            desktop,

            hidden: Cell::default(),
            area: Cell::new(a),
            drag: Cell::default(),
            hover: Cell::default(),
        });
        ACTIVE.set(Some(view.clone()));
        let bar = view.bar(a);
        let click = |col, row| {
            let (x, y) = (bar.left + col, bar.top + row);
            view.down(hwnd, x, y);
        };
        let stroke = |x, y, u, v| {
            view.down(hwnd, x, y);
            view.pointer(hwnd, u, v, true);
        };
        click(88 * 4 + 30, 12);
        assert_eq!(view.editor.borrow().style.tool, Tool::Text);
        click(220, 53);
        view.down(hwnd, 98, 91);
        for c in "Revisar aquí".encode_utf16() {
            handle(hwnd, WM_CHAR, c as _, 0);
        }
        handle(hwnd, WM_KEYDOWN, VK_RETURN as _, 0);
        assert!(!view.editor.borrow().typing());
        // Reabrir la línea por posición, seleccionar un fragmento y cancelar.
        let original = view.editor.borrow().frame.pixels().to_vec();
        view.down(hwnd, 99, 94);
        assert!(view.editor.borrow().typing());
        view.pointer(hwnd, 152, 94, false);
        view.pointer(hwnd, 152, 94, true);
        handle(hwnd, WM_CHAR, 88, 0);
        handle(hwnd, WM_KEYDOWN, VK_ESCAPE as _, 0);
        assert!(view.editor.borrow().frame.pixels() == original);
        click(88 * 3 + 30, 12);
        click(14, 53);
        stroke(80, 77, 259, 138);
        click(88 * 2 + 30, 12);
        stroke(376, 162, 275, 113);
        click(88 + 30, 12);
        click(144, 53);
        view.down(hwnd, 92, 215);
        view.pointer(hwnd, 119, 239, false);
        view.pointer(hwnd, 174, 177, true);
        click(88 * 5 + 10, 12);
        stroke(405, 88, 634, 118);
        click(88 * 6 + 10, 12);
        stroke(410, 160, 649, 249);
        let expected = view.editor.borrow().frame.pixels().to_vec();
        click(450, 53);
        assert!(view.editor.borrow().frame.pixels() != expected);
        click(540, 53);
        assert!(view.editor.borrow().frame.pixels() == expected);
        view.key(hwnd, VK_TAB, false);
        assert!(view.action_at(bar.left + 90, bar.top + 12).is_none());
        view.key(hwnd, VK_TAB, false);
        click(30, 12);
        let editor = view.editor.borrow();
        clipboard::assert_prepared(&editor.frame, a);
        let temp = std::env::temp_dir().join(format!("fashot-editor-{}.png", std::process::id()));
        export::save(&temp, &editor.frame, a, true).unwrap();
        let bytes = std::fs::read(&temp).unwrap();
        assert_eq!(bytes[16..20], 648u32.to_be_bytes());
        assert_eq!(bytes[20..24], 270u32.to_be_bytes());
        std::fs::remove_file(temp).unwrap();
        if std::env::var_os("FASHOT_TEST_PREVIEW").is_some() {
            let sample = Editor::new(allocate()).unwrap();
            unsafe {
                assert_ne!(
                    BitBlt(sample.dc(), 0, 0, 720, 430, editor.dc(), 0, 0, SRCCOPY),
                    0
                );
                selection_frame(sample.dc(), a, true);
                toolbar::paint(view.screens.font(a), sample.dc(), bar, a, &editor, None);
                GdiFlush();
            }
            export::save(
                std::path::Path::new("target/phase5-test.png"),
                &sample.frame,
                desktop,
                false,
            )
            .unwrap();
            export::save(
                std::path::Path::new("target/phase5-output.png"),
                &editor.frame,
                a,
                false,
            )
            .unwrap();
        }
        ACTIVE.take();
        unsafe {
            DestroyWindow(hwnd);
        }
    }
}
