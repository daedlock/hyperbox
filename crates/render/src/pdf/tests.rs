//! The page breaks of a PDF (`cpp/pdfplan.cpp`), on made-up parts: a page 1000 px high.

use super::Keep;

const PAGE: f64 = 1000.0;
/// `kGap` in `pdfplan.cpp`.
const GAP: f64 = 16.0;

#[repr(C)]
#[derive(Clone, Copy)]
struct Line {
    top: f64,
    bottom: f64,
}

#[repr(C)]
struct RawPart {
    height: f64,
    scale: f64,
    keep_with_next: bool,
    boxes: *const Line,
    box_count: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Slice {
    part: usize,
    top: f64,
    end: f64,
    y: f64,
    new_page: bool,
}

unsafe extern "C" {
    fn hyperbox_render_pdf_plan(
        parts: *const RawPart,
        count: usize,
        page_height: f64,
        out: *mut Slice,
        capacity: usize,
    ) -> usize;
}

struct Part {
    height: f64,
    scale: f64,
    keep: Keep,
    boxes: Vec<Line>,
}

/// A part of `height` px at scale 1 with a line of 20 px every 30 px.
fn text(height: f64, keep: Keep) -> Part {
    let lines = (0..(height / 30.0) as usize)
        .map(|n| Line {
            top: n as f64 * 30.0 + 5.0,
            bottom: n as f64 * 30.0 + 25.0,
        })
        .collect();
    Part {
        height,
        scale: 1.0,
        keep,
        boxes: lines,
    }
}

fn plan(parts: &[Part]) -> Vec<Slice> {
    let raw: Vec<RawPart> = parts
        .iter()
        .map(|part| RawPart {
            height: part.height,
            scale: part.scale,
            keep_with_next: part.keep == Keep::WithNext,
            boxes: part.boxes.as_ptr(),
            box_count: part.boxes.len(),
        })
        .collect();
    // SAFETY: `raw` borrows `parts`, and `out` holds `capacity` slices, both for the call.
    let count =
        unsafe { hyperbox_render_pdf_plan(raw.as_ptr(), raw.len(), PAGE, std::ptr::null_mut(), 0) };
    let mut out = vec![Slice::default(); count];
    let written = unsafe {
        hyperbox_render_pdf_plan(raw.as_ptr(), raw.len(), PAGE, out.as_mut_ptr(), out.len())
    };
    assert_eq!(written, count);
    out
}

/// The slices of each part cover it from top to bottom, and no line is cut that fits a page.
fn assert_whole(parts: &[Part], slices: &[Slice]) {
    for (index, part) in parts.iter().enumerate() {
        let own: Vec<_> = slices.iter().filter(|s| s.part == index).collect();
        assert_eq!(own.first().map(|s| s.top), Some(0.0));
        assert_eq!(own.last().map(|s| s.end), Some(part.height));
        for pair in own.windows(2) {
            assert_eq!(pair[0].end, pair[1].top);
            assert!(pair[1].new_page);
        }
        for line in &part.boxes {
            assert!(
                own.iter()
                    .any(|s| s.top <= line.top && line.bottom <= s.end)
            );
        }
    }
}

#[test]
fn a_part_that_fits_is_one_slice() {
    let parts = [text(300.0, Keep::Alone)];
    let slices = plan(&parts);
    assert_eq!(
        slices,
        [Slice {
            part: 0,
            top: 0.0,
            end: 300.0,
            y: 0.0,
            new_page: false
        }]
    );
}

#[test]
fn a_long_part_breaks_between_lines() {
    let parts = [text(2500.0, Keep::Alone)];
    let slices = plan(&parts);
    assert_eq!(slices.len(), 3);
    assert!(slices[0].end <= PAGE);
    assert_whole(&parts, &slices);
}

#[test]
fn a_header_moves_with_the_start_of_its_body() {
    // 84 px left under the first part: room for the header, not for the start of its body.
    let kept = [
        text(900.0, Keep::Alone),
        text(60.0, Keep::WithNext),
        text(500.0, Keep::Alone),
    ];
    let slices = plan(&kept);
    assert!(slices[1].new_page);
    assert_eq!(slices[1].y, 0.0);
    assert!(!slices[2].new_page);
    assert_eq!(slices[2].y, 60.0 + GAP);
    assert_whole(&kept, &slices);

    let alone = [
        text(900.0, Keep::Alone),
        text(60.0, Keep::Alone),
        text(500.0, Keep::Alone),
    ];
    let slices = plan(&alone);
    assert!(!slices[1].new_page);
    assert_eq!(slices[1].y, 900.0 + GAP);
}

#[test]
fn a_part_starts_on_a_new_page_when_little_room_is_left() {
    let parts = [text(900.0, Keep::Alone), text(500.0, Keep::Alone)];
    let slices = plan(&parts);
    assert_eq!(slices.len(), 2);
    assert!(slices[1].new_page);

    let small = [text(900.0, Keep::Alone), text(50.0, Keep::Alone)];
    let slices = plan(&small);
    assert!(!slices[1].new_page);
    assert_eq!(slices[1].y, 900.0 + GAP);
}

#[test]
fn an_image_taller_than_a_page_is_cut() {
    let parts = [Part {
        height: 2100.0,
        scale: 1.0,
        keep: Keep::Alone,
        boxes: vec![Line {
            top: 10.0,
            bottom: 2050.0,
        }],
    }];
    let slices = plan(&parts);
    assert!(slices.iter().all(|s| s.end > s.top));
    assert_eq!(slices.last().map(|s| s.end), Some(2100.0));
    assert!(slices.len() <= 4);
}

#[test]
fn a_wide_part_scales_to_the_page() {
    let mut wide = text(3000.0, Keep::Alone);
    wide.scale = 0.5;
    let parts = [wide];
    let slices = plan(&parts);
    assert_eq!(slices.len(), 2);
    assert!(slices[0].end <= PAGE / 0.5);
    assert!(slices[0].end > PAGE / 0.5 - 30.0);
    assert_whole(&parts, &slices);
}
