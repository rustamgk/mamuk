//! Small icons drawn in code: the buttons under the taskbar thumbnail (Compose, New event,
//! Gemini). Anti-aliased strokes and fills on a 32x32 RGBA canvas; Windows scales them down.

pub const SIZE: usize = 32;
/// Readable on both the light and the dark thumbnail flyout.
const BLUE: [u8; 3] = [0x4F, 0x8D, 0xF7];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Compose,
    NewEvent,
    Gemini,
}

/// RGBA pixels of `glyph`, `SIZE` x `SIZE`.
pub fn render(glyph: Glyph) -> Vec<u8> {
    let mut c = Canvas::new();
    match glyph {
        Glyph::Compose => {
            c.rect(3.0, 8.0, 26.0, 18.0, 2.4);
            c.line(4.5, 9.5, 16.0, 18.0, 2.4);
            c.line(16.0, 18.0, 27.5, 9.5, 2.4);
        }
        Glyph::NewEvent => {
            c.rect(4.0, 6.0, 24.0, 22.0, 2.4);
            c.line(4.0, 12.0, 28.0, 12.0, 2.4);
            c.line(10.0, 3.0, 10.0, 8.0, 2.4);
            c.line(22.0, 3.0, 22.0, 8.0, 2.4);
            c.line(16.0, 15.0, 16.0, 25.0, 2.4);
            c.line(11.0, 20.0, 21.0, 20.0, 2.4);
        }
        Glyph::Gemini => {
            // Four-pointed star with concave sides, approximated by a 16-gon.
            let mut points = Vec::new();
            for i in 0..16 {
                let a = i as f32 * std::f32::consts::TAU / 16.0 - std::f32::consts::FRAC_PI_2;
                let r = match i % 4 {
                    0 => 14.0,
                    2 => 3.2,
                    _ => 5.0,
                };
                points.push((16.0 + r * a.cos(), 16.0 + r * a.sin()));
            }
            c.fill(&points);
        }
    }
    c.into_rgba()
}

/// `rgba` (`size` x `size`, top-down) as the image data of an .ico entry: a BITMAPINFOHEADER,
/// bottom-up BGRA pixels and an empty AND mask. Windows' CreateIconFromResourceEx takes this
/// and keeps the alpha channel.
pub fn ico_image(rgba: &[u8], size: usize) -> Vec<u8> {
    assert_eq!(rgba.len(), size * size * 4, "rgba must be size x size");
    let mask_row = size.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + rgba.len() + mask_row * size);
    let header: [u32; 10] = [
        40,                // biSize
        size as u32,       // biWidth
        (size * 2) as u32, // biHeight: colour plus mask
        1 | (32 << 16),    // biPlanes = 1, biBitCount = 32
        0,                 // BI_RGB
        (rgba.len() + mask_row * size) as u32,
        0,
        0,
        0,
        0,
    ];
    header.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
    for row in rgba.chunks(size * 4).rev() {
        for p in row.chunks(4) {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    out.resize(out.len() + mask_row * size, 0);
    out
}

struct Canvas {
    alpha: Vec<f32>,
}

impl Canvas {
    fn new() -> Self {
        Self { alpha: vec![0.0; SIZE * SIZE] }
    }

    fn plot(&mut self, x: usize, y: usize, a: f32) {
        let p = &mut self.alpha[y * SIZE + x];
        *p = p.max(a.clamp(0.0, 1.0));
    }

    /// A line of width `w` with round ends; coverage from the distance to the segment.
    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = (dx * dx + dy * dy).max(f32::EPSILON);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = (((px - x0) * dx + (py - y0) * dy) / len2).clamp(0.0, 1.0);
                let d = ((px - x0 - t * dx).powi(2) + (py - y0 - t * dy).powi(2)).sqrt();
                self.plot(x, y, w / 2.0 - d + 0.5);
            }
        }
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, stroke: f32) {
        self.line(x, y, x + w, y, stroke);
        self.line(x + w, y, x + w, y + h, stroke);
        self.line(x + w, y + h, x, y + h, stroke);
        self.line(x, y + h, x, y, stroke);
    }

    /// Fill a polygon, 4x4 samples per pixel.
    fn fill(&mut self, points: &[(f32, f32)]) {
        let inside = |px: f32, py: f32| {
            let mut odd = false;
            let mut j = points.len() - 1;
            for i in 0..points.len() {
                let ((xi, yi), (xj, yj)) = (points[i], points[j]);
                if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
                    odd = !odd;
                }
                j = i;
            }
            odd
        };
        for y in 0..SIZE {
            for x in 0..SIZE {
                let mut hits = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let (px, py) =
                            (x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0);
                        hits += i32::from(inside(px, py));
                    }
                }
                self.plot(x, y, hits as f32 / 16.0);
            }
        }
    }

    fn into_rgba(self) -> Vec<u8> {
        self.alpha.iter().flat_map(|a| [BLUE[0], BLUE[1], BLUE[2], (a * 255.0).round() as u8]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_are_drawn_inside_the_canvas() {
        for g in [Glyph::Compose, Glyph::NewEvent, Glyph::Gemini] {
            let px = render(g);
            assert_eq!(px.len(), SIZE * SIZE * 4);
            let opaque = px.chunks(4).filter(|p| p[3] > 200).count();
            assert!(opaque > 40, "{g:?} draws something");
            assert!(opaque < SIZE * SIZE / 2, "{g:?} is not a filled block");
            assert_eq!(px[3], 0, "{g:?} leaves the corner transparent");
        }
    }

    #[test]
    fn ico_image_layout() {
        let mut rgba = vec![0u8; SIZE * SIZE * 4];
        rgba[..4].copy_from_slice(&[1, 2, 3, 4]); // top-left pixel
        let ico = ico_image(&rgba, SIZE);
        assert_eq!(ico.len(), 40 + SIZE * SIZE * 4 + 4 * SIZE);
        assert_eq!(u32::from_le_bytes(ico[8..12].try_into().unwrap()), (SIZE * 2) as u32);
        // Bottom-up: the top-left pixel is the first pixel of the last row, as BGRA.
        let last_row = 40 + (SIZE - 1) * SIZE * 4;
        assert_eq!(&ico[last_row..last_row + 4], &[3, 2, 1, 4]);
    }

    #[test]
    fn gemini_star_is_symmetric() {
        let px = render(Glyph::Gemini);
        let a = |x: usize, y: usize| px[(y * SIZE + x) * 4 + 3];
        assert_eq!(a(16, 4), a(4, 16));
        assert!(a(16, 16) > 200, "centre is filled");
    }
}
