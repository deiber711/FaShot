use super::{Area, Frame, Mark, Tool, flush, span};
use windows_sys::{
    Win32::{
        Foundation::{POINT, SIZE},
        Graphics::Gdi::*,
    },
    core::w,
};

impl Mark {
    pub(super) fn render(&self, dc: HDC, frame: &mut Frame) -> Result<(), &'static str> {
        if matches!(self.style.tool, Tool::Mosaic | Tool::Highlight) {
            flush()?;
            let stride = frame.bounds.width as usize * 4;
            let pixels = frame.pixels_mut();
            if self.style.tool == Tool::Highlight {
                highlight(pixels, stride, self.bounds, self.style.color);
            } else {
                mosaic(pixels, stride, self.bounds, 6 + 2 * self.style.weight);
            }
            Ok(())
        } else {
            self.draw(dc, false)?;
            flush()
        }
    }

    // El mismo dibujo sirve para la vista previa y la DIB. El recorte se
    // fija al crear la anotación, aunque cambie la selección posteriormente.
    pub(super) fn draw(&self, dc: HDC, preview: bool) -> Result<(), &'static str> {
        let a = self.bounds;
        let text = self.style.tool == Tool::Text;
        let outline = matches!(self.style.tool, Tool::Highlight | Tool::Mosaic);
        let color = if self.style.tool == Tool::Mosaic {
            0xffcf38
        } else {
            self.style.color
        };
        // Restaurar el estado antes de destruir el único objeto creado.
        unsafe {
            let saved = SaveDC(dc);
            if saved == 0 {
                return Err("No se pudo preparar el dibujo.");
            }
            let obj = if text {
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
            } else {
                CreatePen(PS_SOLID, if outline { 2 } else { self.style.weight }, color)
            };
            let ready = !obj.is_null()
                && !SelectObject(dc, obj).is_null()
                && IntersectClipRect(dc, a.l, a.t, a.r, a.b) != 0;
            let ok = ready
                && match self.style.tool {
                    Tool::Pen if self.path.len() == 1 => {
                        let d = self.style.weight / 2;
                        let p = self.start;
                        SelectObject(dc, GetStockObject(DC_BRUSH));
                        SetDCBrushColor(dc, color);
                        SelectObject(dc, GetStockObject(NULL_PEN));
                        Ellipse(dc, p.x - d, p.y - d, p.x + d + 1, p.y + d + 1) != 0
                    }
                    Tool::Pen => Polyline(dc, self.path.as_ptr(), self.path.len() as _) != 0,
                    Tool::Arrow => {
                        let tip = self.end;
                        let line = [self.start, tip];
                        let head = arrow_head(self.start, tip, self.style.weight);
                        SelectObject(dc, GetStockObject(DC_BRUSH));
                        SetDCBrushColor(dc, color);
                        Polyline(dc, line.as_ptr(), 2) != 0 && Polygon(dc, head.as_ptr(), 3) != 0
                    }
                    Tool::Box | Tool::Mosaic | Tool::Highlight => {
                        SelectObject(dc, GetStockObject(NULL_BRUSH));
                        let r = span(self.start, self.end, 0);
                        Rectangle(dc, r.l, r.t, r.r, r.b) != 0
                    }
                    Tool::Text => {
                        SetTextColor(dc, color);
                        SetBkMode(dc, TRANSPARENT as i32);
                        let count = self.text.len() as i32;
                        let printed =
                            count == 0 || TextOutW(dc, a.l, a.t, self.text.as_ptr(), count) != 0;
                        if preview {
                            let mut size = SIZE::default();
                            if count > 0 {
                                GetTextExtentPoint32W(dc, self.text.as_ptr(), count, &mut size);
                            }
                            PatBlt(dc, a.l + size.cx, a.t, 2, self.font_size() + 4, DSTINVERT);
                        }
                        printed
                    }
                    Tool::Select => false,
                };
            RestoreDC(dc, saved);
            if !obj.is_null() {
                DeleteObject(obj);
            }
            if !ok {
                return Err("No se pudo dibujar la anotación.");
            }
        }
        Ok(())
    }
}

fn arrow_head(a: POINT, b: POINT, weight: i32) -> [POINT; 3] {
    let dx = (b.x - a.x) as f64;
    let dy = (b.y - a.y) as f64;
    let scale = (weight as f64 * 4.0 / dx.hypot(dy).max(1.0)).min(0.8);
    let wing = |sign: f64| POINT {
        x: b.x - ((dx + sign * dy * 0.48) * scale).round() as i32,
        y: b.y - ((dy - sign * dx * 0.48) * scale).round() as i32,
    };
    [b, wing(1.0), wing(-1.0)]
}

fn highlight(data: &mut [u8], stride: usize, a: Area, color: u32) {
    let [r, g, b, _] = color.to_le_bytes();
    for y in a.t..a.b {
        let offset = y as usize * stride + a.l as usize * 4;
        for pixel in data[offset..offset + a.width() as usize * 4]
            .as_chunks_mut::<4>()
            .0
        {
            for (channel, c) in pixel.iter_mut().zip([b, g, r]) {
                *channel = ((3 * *channel as u16 + 2 * c as u16) / 5) as u8;
            }
        }
    }
}
fn mosaic(data: &mut [u8], stride: usize, a: Area, step: i32) {
    for y in (a.t..a.b).step_by(step as usize) {
        for x in (a.l..a.r).step_by(step as usize) {
            let bottom = (y + step).min(a.b);
            let right = (x + step).min(a.r);
            let row = |i: i32| {
                i as usize * stride + x as usize * 4..i as usize * stride + right as usize * 4
            };
            let mut sum = [0u32; 3];
            for i in y..bottom {
                for p in data[row(i)].as_chunks::<4>().0 {
                    for k in 0..3 {
                        sum[k] += p[k] as u32;
                    }
                }
            }
            let n = ((right - x) * (bottom - y)) as u32;
            let rgb = sum.map(|s| (s / n) as u8);
            for i in y..bottom {
                for p in data[row(i)].as_chunks_mut::<4>().0 {
                    p[..3].copy_from_slice(&rgb);
                }
            }
        }
    }
}
