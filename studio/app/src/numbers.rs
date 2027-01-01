//! Numbered labels for the frames in a before or after picture.

/// The colour of a frame.
pub(crate) const FRAME: [u8; 3] = [255, 115, 26];

/// The figures 0 to 9, three dots wide and five high, a row in each digit.
const FIGURES: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// The number `n` of a frame, white on orange, at the frame's upper left.
fn number(rgb: &mut [u8], (w, h): (u32, u32), dot: i64, (x, y): (i64, i64), n: u64) {
    let digits: Vec<usize> = (n.to_string().bytes())
        .map(|b| usize::from(b - b'0'))
        .collect();
    let (wide, high) = ((4 * digits.len() as i64 + 1) * dot, 7 * dot);
    let mut put = |x: i64, y: i64, colour: [u8; 3]| {
        if x < i64::from(w) && y < i64::from(h) {
            let i = ((y * i64::from(w) + x) * 3) as usize;
            rgb[i..i + 3].copy_from_slice(&colour);
        }
    };
    for dy in 0..high {
        for dx in 0..wide {
            put(x + dx, y + dy, FRAME);
        }
    }
    for (at, &d) in digits.iter().enumerate() {
        for (row, bits) in FIGURES[d].iter().enumerate() {
            for col in (0..3).filter(|c| bits & (4 >> c) != 0) {
                let left = x + (1 + 4 * at as i64 + col) * dot;
                let top = y + (1 + row as i64) * dot;
                for dy in 0..dot {
                    for dx in 0..dot {
                        put(left + dx, top + dy, [255, 255, 255]);
                    }
                }
            }
        }
    }
}

pub(crate) fn paint(rgb: &mut [u8], size: (u32, u32), scale: f32, labels: Vec<(u64, f32, f32)>) {
    let dot = (3.0 * scale).round().max(1.0) as i64;
    let (w, h) = (i64::from(size.0), i64::from(size.1));
    let mut corners = std::collections::BTreeMap::new();
    for (n, x, y) in labels {
        corners
            .entry((x as i64, y as i64))
            .or_insert_with(Vec::new)
            .push(n);
    }
    for ((x, y), mut group) in corners {
        // All the numbers for one corner move together at an edge. Clamping
        // them separately would put the last number on top of the others.
        group.sort_unstable();
        group.dedup();
        let mut badges = Vec::new();
        let (mut left, mut top, mut width) = (0, 0, 0);
        for n in group {
            let wide = (4 * n.to_string().len() as i64 + 1) * dot;
            if left > 0 && left + wide > w {
                left = 0;
                top += 8 * dot;
            }
            badges.push((n, left, top));
            width = width.max(left + wide);
            left += wide + dot;
        }
        let height = top + 7 * dot;
        let x = (x - width).clamp(0, (w - width).max(0));
        let y = (y - height).clamp(0, (h - height).max(0));
        for (n, dx, dy) in badges {
            number(rgb, size, dot, (x + dx, y + dy), n);
        }
    }
}
