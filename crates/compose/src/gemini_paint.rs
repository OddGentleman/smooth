//! What only the chat with the assistant needs: code in letters of one width, and its star.
use super::*;

/// Comes with Windows 11.
const CODE: &str = "Cascadia Mono";

impl Shared {
    fn code(&self, text: &str, size: f32, w: f32) -> Result<IDWriteTextLayout> {
        unsafe {
            let name = HSTRING::from(if self.has_family(CODE) { CODE } else { "Consolas" });
            let f = self.dwrite.CreateTextFormat(&name, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, &*self.locale.borrow())?;
            self.dwrite.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &f, w, 1e5)
        }
    }
    /// How high code is, broken into lines of this width where it has to be.
    pub fn code_height(&self, text: &str, size: f32, w: f32) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        self.code(text, size, w).and_then(|l| unsafe { l.GetMetrics(&mut m) }).map_or(0.0, |()| m.height)
    }
}

impl Painter<'_> {
    pub fn code(&self, s: &str, a: Rect, size: f32, col: Color) {
        let Some(b) = self.brush(col).filter(|_| self.sees(a)) else { return };
        if let Ok(l) = self.gfx.shared.code(s, size, a.w) {
            unsafe { self.dc.DrawTextLayout(v2(a.x, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) };
        }
    }
    /// A star with four points and hollow sides.
    pub fn spark(&self, a: Rect, col: Color) {
        let (x, y, r) = (a.cx(), a.cy(), a.w.min(a.h) / 2.0);
        // How close to the middle the sides come.
        let q = r * 0.12;
        let g = self.path(|s| unsafe {
            s.BeginFigure(v2(x, y - r), D2D1_FIGURE_BEGIN_FILLED);
            for (dx, dy, tx, ty) in [(q, -q, r, 0.0), (q, q, 0.0, r), (-q, q, -r, 0.0), (-q, -q, 0.0, -r)] {
                s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v2(x + dx, y + dy), point2: v2(x + tx, y + ty) });
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.FillGeometry(&g, &b, None) }
        }
    }
}
