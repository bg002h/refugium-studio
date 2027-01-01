//! Three changes to one title share a frame on each side of the report.
#[path = "../../engine/tests/common/mod.rs"]
mod common;
#[path = "../src/numbers.rs"]
mod numbers;

use studio_engine::page;

/// Read the white dots on the orange background. Missing or overwritten
/// digits do not count even if the app reported all three frame numbers.
fn readable(pixels: &[u8], width: usize, dot: usize, bits: [u8; 5]) -> bool {
    let height = pixels.len() / 3 / width;
    let pixel = |x, y| {
        let i = 3 * (y * width + x);
        &pixels[i..i + 3]
    };
    (0..=height - dot * 7).any(|y| {
        (0..=width - dot * 5).any(|x| {
            pixel(x, y) == numbers::FRAME
                && (0..7 * dot).all(|dy| {
                    (0..5 * dot).all(|dx| {
                        let (row, col) = (dy / dot, dx / dot);
                        let white = (1..6).contains(&row)
                            && (1..4).contains(&col)
                            && bits[row - 1] & (8 >> col) != 0;
                        pixel(x + dx, y + dy) == if white { [255; 3] } else { numbers::FRAME }
                    })
                })
        })
    })
}

#[test]
fn three_changes_to_one_title_have_three_numbers_on_both_sides() {
    let p = common::project("three-numbers");
    let file = p.ui("start.slint");
    let before = std::fs::read_to_string(&file).unwrap();
    let after = before
        .replacen("Where are you starting?", "Welcome back", 1)
        .replacen(
            "font-size: Theme.fs-title-page;",
            "font-size: 40px; horizontal-alignment: right;",
            1,
        );
    std::fs::write(file, after).unwrap();
    let changes = page::changed(&p).unwrap();
    assert_eq!(changes.len(), 3);
    assert_eq!(changes.iter().filter(|c| c.kind == "style").count(), 2);
    assert_eq!(changes.iter().filter(|c| c.kind == "words").count(), 1);
    let digits = [[2, 6, 2, 2, 7], [7, 1, 7, 4, 7], [7, 1, 7, 1, 7]];
    // A crop around the title's old position, then at the upper right edge.
    for (old, x, y, scale) in [(true, 50., 25., 1.), (false, 95., 0., 1.5)] {
        let address = |i: usize| if old { &changes[i].was } else { &changes[i].at };
        let at = address(0).as_ref().unwrap();
        let labels = (0..3)
            .map(|i| {
                assert_eq!(address(i).as_ref(), Some(at));
                ((i + 1) as u64, x, y)
            })
            .collect();
        let mut pixels = vec![0; 96 * 72 * 3];
        numbers::paint(&mut pixels, (96, 72), scale, labels);
        for (i, digit) in digits.iter().enumerate() {
            assert!(
                readable(&pixels, 96, (3.0 * scale).round() as usize, *digit),
                "missing number {} on the {} picture",
                i + 1,
                if old { "before" } else { "after" }
            );
        }
    }
}
