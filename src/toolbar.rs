use crate::{
    editor::{COLORS, Editor, Tool, WEIGHTS},
    selection::Area,
};
use windows_sys::{
    Win32::{Foundation::RECT, Graphics::Gdi::*},
    core::w,
};

pub struct Font(HFONT);
impl Font {
    fn new(dpi: i32) -> Self {
        // Una fuente por sesión de selección. Si falla, se usa la fuente del sistema.
        Self(unsafe {
            CreateFontW(
                -scale(14, dpi),
                0,
                0,
                0,
                FW_NORMAL as _,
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
        })
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Copy,
    Save,
    Quick,
    Cancel,
    Choose(Tool),
    Color(u32),
    Weight(i32),
    Undo,
    Redo,
}
use Action::*;
use Tool::*;
const W: i32 = 616;
const HEIGHT: i32 = 120;
const TOOLS: [(Tool, &str); 7] = [
    (Select, "Selección"),
    (Pen, "Lápiz"),
    (Arrow, "Flecha"),
    (Box, "Rectángulo"),
    (Text, "Texto"),
    (Highlight, "Resaltar"),
    (Mosaic, "Pixelar"),
];

fn scale(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48) / 96
}

struct Screen {
    bounds: Area,
    dpi: i32,
    font: Font,
}
impl Screen {
    fn new(bounds: Area, dpi: i32) -> Self {
        let dpi = dpi
            .min(bounds.width() * 96 / W)
            .min(bounds.height() * 96 / HEIGHT)
            .max(1);
        Self {
            bounds,
            dpi,
            font: Font::new(dpi),
        }
    }
}
pub struct Screens(Vec<Screen>);
impl Screens {
    pub fn detect(x: i32, y: i32, w: i32, h: i32) -> Self {
        use windows_sys::Win32::UI::HiDpi::*;
        // EnumDisplayMonitors es síncrona. El vector vive durante todas las llamadas.
        unsafe extern "system" fn collect(id: HMONITOR, _: HDC, r: *mut RECT, data: isize) -> i32 {
            unsafe {
                let screens = &mut *(data as *mut Vec<Screen>);
                let r = *r;
                let (mut dx, mut dy) = (96, 96);
                if GetDpiForMonitor(id, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) != 0 {
                    dx = 96;
                }
                screens.push(Screen::new(
                    Area {
                        l: r.left,
                        t: r.top,
                        r: r.right,
                        b: r.bottom,
                    },
                    dx as i32,
                ));
                1
            }
        }
        let mut screens: Vec<Screen> = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(collect),
                (&raw mut screens) as isize,
            );
        }
        screens.sort_by_key(|m| !m.bounds.contains(0, 0));
        for m in &mut screens {
            m.bounds.l -= x;
            m.bounds.r -= x;
            m.bounds.t -= y;
            m.bounds.b -= y;
        }
        if screens.is_empty() {
            return Self::single(Area {
                l: 0,
                t: 0,
                r: w,
                b: h,
            });
        }
        Self(screens)
    }
    pub fn single(a: Area) -> Self {
        Self(vec![Screen::new(a, 96)])
    }
    fn screen(&self, a: Area) -> &Screen {
        if !a.valid() {
            return &self.0[0];
        }
        self.0
            .iter()
            .max_by_key(|m| {
                let part = m.bounds.intersect(a);
                i64::from(part.width().max(0)) * i64::from(part.height().max(0))
            })
            .unwrap_or(&self.0[0])
    }
    pub fn font(&self, a: Area) -> &Font {
        &self.screen(a).font
    }
    pub fn bar(&self, a: Area) -> RECT {
        let screen = self.screen(a);
        let d = screen.dpi;
        let b = screen.bounds;
        let gap = scale(8, d);
        let (w, h) = if a.valid() {
            (scale(W, d), scale(HEIGHT, d))
        } else {
            (scale(484, d), scale(42, d))
        };
        let (x, y) = if !a.valid() {
            (b.l + scale(20, d), b.t + scale(20, d))
        } else if a.b + h + gap <= b.b {
            (a.l, a.b + gap)
        } else if a.t - h - gap >= b.t {
            (a.l, a.t - h - gap)
        } else {
            (a.l, a.t + gap)
        };
        let left = x.clamp(b.l, (b.r - w).max(b.l));
        let top = y.clamp(b.t, (b.b - h).max(b.t));
        RECT {
            left,
            top,
            right: left + w,
            bottom: top + h,
        }
    }
}
fn items(bar: RECT, mut visit: impl FnMut(Action, &'static str, RECT)) {
    let mut row = |i: i32, x: i32, w: i32, action: Action, text: &'static str| {
        let px = |n: i32| bar.left + (n * (bar.right - bar.left) + W / 2) / W;
        let py = |n: i32| bar.top + n * (bar.bottom - bar.top) / HEIGHT;
        let bounds = [0, 40, 78, 120];
        visit(
            action,
            text,
            RECT {
                left: px(x),
                right: px(x + w),
                top: py(bounds[i as usize]),
                bottom: py(bounds[i as usize + 1]),
            },
        );
    };
    for (i, (tool, label)) in TOOLS.into_iter().enumerate() {
        row(0, i as i32 * 88, 88, Choose(tool), label);
    }
    for (i, c) in COLORS.into_iter().enumerate() {
        row(1, i as i32 * 34, 34, Color(c), "");
    }
    for (i, t) in WEIGHTS.into_iter().enumerate() {
        row(
            1,
            238 + i as i32 * 54,
            54,
            Weight(t),
            ["Fino", "Medio", "Ancho"][i],
        );
    }
    row(1, 400, 108, Undo, "Deshacer");
    row(1, 508, 108, Redo, "Rehacer");
    row(2, 136, 90, Copy, "Copiar");
    row(2, 226, 130, Save, "Guardar como…");
    row(2, 356, 155, Quick, "Guardado rápido");
    row(2, 511, 105, Cancel, "Cancelar");
}
pub fn hit(bar: RECT, x: i32, y: i32) -> Option<Action> {
    let mut found = None;
    items(bar, |action, _, r| {
        if x >= r.left && x < r.right && y >= r.top && y < r.bottom {
            found = Some(action)
        }
    });
    found
}

pub fn invalidate_hover(
    hwnd: windows_sys::Win32::Foundation::HWND,
    bar: RECT,
    old: Option<Action>,
    new: Option<Action>,
) {
    items(bar, |action, _, r| {
        if Some(action) == old || Some(action) == new {
            unsafe {
                InvalidateRect(hwnd, &r, 0);
            }
        }
    });
}

fn inset(r: RECT, x: i32, y: i32) -> RECT {
    RECT {
        left: r.left + x,
        top: r.top + y,
        right: r.right - x,
        bottom: r.bottom - y,
    }
}

pub fn paint(font: &Font, dc: HDC, bar: RECT, a: Area, editor: &Editor, hover: Option<Action>) {
    const PANEL: u32 = 0x271d16;
    const BASE: u32 = 0x35291f;
    const ACCENT: u32 = 0xffd058;
    const WHITE: u32 = 0xfff8f3;
    const INK: u32 = 0x27190b;
    const BORDER: u32 = 0x554435;
    let unit = |v: i32| (v * (bar.right - bar.left) + W / 2) / W;
    // Cada repintado utiliza objetos de stock y la fuente de la sesión.
    unsafe {
        if RectVisible(dc, &bar) == 0 {
            return;
        }
        let saved = SaveDC(dc);
        if saved == 0 {
            return;
        }
        SelectObject(
            dc,
            if font.0.is_null() {
                GetStockObject(DEFAULT_GUI_FONT)
            } else {
                font.0
            },
        );
        SelectObject(dc, GetStockObject(NULL_PEN));
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SetBkMode(dc, TRANSPARENT as i32);
        let fill = |r: RECT, c: u32, radius: i32| {
            SetDCBrushColor(dc, c);
            if radius == 0 {
                FillRect(dc, &r, GetStockObject(DC_BRUSH));
            } else {
                RoundRect(dc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
            }
        };
        let label = |mut r: RECT, text: &str, c: u32| {
            let mut buf = [0u16; 96];
            let mut n = 0;
            for (dst, ch) in buf.iter_mut().zip(text.encode_utf16()) {
                *dst = ch;
                n += 1;
            }
            SetTextColor(dc, c);
            DrawTextW(
                dc,
                buf.as_ptr(),
                n,
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        };
        fill(bar, BORDER, unit(10));
        fill(inset(bar, 1, 1), PANEL, unit(9));
        if !a.valid() {
            label(
                bar,
                "Arrastra para seleccionar    ·    Ctrl+A todo    ·    Esc cancelar",
                WHITE,
            );
            RestoreDC(dc, saved);
            return;
        }
        for y in [40, 78] {
            let top = bar.top + unit(y);
            fill(
                RECT {
                    left: bar.left + unit(10),
                    top,
                    right: bar.right - unit(10),
                    bottom: top + 1,
                },
                BORDER,
                0,
            );
        }
        let size = RECT {
            top: bar.top + unit(78),
            right: bar.left + unit(136),
            ..bar
        };
        label(size, &format!("{} × {} px", a.width(), a.height()), ACCENT);
        let s = editor.style;
        items(bar, |action, text, r| {
            if RectVisible(dc, &r) == 0 {
                return;
            }
            let selected = matches!(action,Choose(t) if t==s.tool)
                || action == Color(s.color)
                || action == Weight(s.weight);
            let disabled =
                (action == Undo && !editor.can_undo()) || (action == Redo && !editor.can_redo());
            let hot = hover == Some(action) && !disabled;
            if let Color(c) = action {
                let x = (r.left + r.right) / 2 + unit(3);
                let y = (r.top + r.bottom) / 2;
                let disk = |d: i32, color: u32| {
                    let k = unit(d);
                    SetDCBrushColor(dc, color);
                    Ellipse(dc, x - k, y - k, x + k + 1, y + k + 1);
                };
                if selected || hot {
                    disk(14, if selected { WHITE } else { ACCENT });
                    disk(12, PANEL);
                }
                disk(10, c);
                return;
            }
            let (bg, fg) = if action == Copy {
                (if hot { 0xffe394 } else { ACCENT }, INK)
            } else if hot && action == Cancel {
                (0x443a86, WHITE)
            } else if selected {
                (0x60411c, ACCENT)
            } else if hot {
                (0x614a36, WHITE)
            } else if disabled {
                (PANEL, 0x9a897b)
            } else if matches!(action, Quick | Save) {
                (BASE, WHITE)
            } else {
                (PANEL, WHITE)
            };
            let button = inset(r, unit(4), unit(5));
            if bg != PANEL {
                fill(button, bg, unit(6));
            }
            label(button, text, fg);
        });
        RestoreDC(dc, saved);
    }
}

#[test]
fn monitor_bounds_and_dpi() {
    let left = Area {
        l: 0,
        t: 300,
        r: 1280,
        b: 1020,
    };
    let right = Area {
        l: 1280,
        t: 0,
        r: 3840,
        b: 1440,
    };
    let screens = Screens(vec![Screen::new(right, 144), Screen::new(left, 96)]);
    let s = screens.bar(Area {
        l: 980,
        t: 360,
        r: 1340,
        b: 1010,
    });
    assert!(s.bottom <= left.b && s.top >= left.t && s.right <= left.r);
    assert_eq!(s.right - s.left, 616);
    let big = screens.bar(right);
    assert_eq!(big.right - big.left, 924);
    assert_eq!(hit(big, big.left + 150, big.top + 22), Some(Choose(Pen)));
    assert_eq!(hit(big, big.left + 430, big.top + 155), Some(Save));
    assert_eq!(hit(big, big.right, big.top), None);
}
