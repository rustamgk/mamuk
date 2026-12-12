//! The unread-mail badge drawn over the taskbar button (Windows "overlay icon") and the tray icon.
//! Rendered in code with a 3x5 pixel font, so no font or image files are needed.

pub const SIZE: usize = 32;
const RED: [u8; 3] = [0xD9, 0x30, 0x25];

/// 3x5 glyphs, one row per byte, bits 2..0 from left to right.
fn glyph(c: char) -> Option<[u8; 5]> {
    Some(match c {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        _ => return None,
    })
}

/// Text shown for a count: up to 99, then "99+".
pub fn label(count: u32) -> String {
    if count > 99 { "99+".into() } else { count.to_string() }
}

/// RGBA pixels (`SIZE` x `SIZE`) of a red disc with the count in white; `None` for zero.
pub fn render(count: u32) -> Option<Vec<u8>> {
    if count == 0 {
        return None;
    }
    let text = label(count);
    let scale = match text.len() {
        1 => 4,
        2 => 3,
        _ => 2,
    };
    let mut px = vec![0u8; SIZE * SIZE * 4];

    // Anti-aliased disc: coverage from the distance to the edge.
    let c = SIZE as f32 / 2.0;
    let radius = c - 0.5;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
            let alpha = (radius - d + 0.5).clamp(0.0, 1.0);
            let i = (y * SIZE + x) * 4;
            px[i..i + 3].copy_from_slice(&RED);
            px[i + 3] = (alpha * 255.0) as u8;
        }
    }

    // Glyphs are 3 wide with 1 column between them, centred.
    let text_w = (text.len() * 4 - 1) * scale;
    let text_h = 5 * scale;
    let (ox, oy) = ((SIZE - text_w) / 2, (SIZE - text_h) / 2);
    for (n, ch) in text.chars().enumerate() {
        let Some(rows) = glyph(ch) else { continue };
        for (gy, row) in rows.iter().enumerate() {
            for gx in 0..3 {
                if row & (0b100 >> gx) == 0 {
                    continue;
                }
                for sy in 0..scale {
                    for sx in 0..scale {
                        let x = ox + (n * 4 + gx) * scale + sx;
                        let y = oy + gy * scale + sy;
                        let i = (y * SIZE + x) * 4;
                        px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
        }
    }
    Some(px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_has_no_badge() {
        assert!(render(0).is_none());
    }

    #[test]
    fn badge_is_square_and_has_white_text_inside_a_red_disc() {
        for n in [1, 7, 42, 1234] {
            let px = render(n).unwrap();
            assert_eq!(px.len(), SIZE * SIZE * 4);
            let white = px.chunks(4).filter(|p| p == &[255, 255, 255, 255]).count();
            assert!(white > 10, "{n} renders text");
            assert_eq!(px[3], 0, "corner is transparent");
            let centre = (SIZE / 2 * SIZE + 2) * 4;
            assert_eq!(&px[centre..centre + 3], &RED);
        }
        assert_eq!(label(150), "99+");
    }
}
