//! Display filters (feature `filters`), checked on small offscreen renders.
#![cfg(feature = "filters")]

use retro_render::{Filter, Frame, OffscreenRenderer, Palette, ScalingMode, Settings};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

fn palette() -> Palette {
    Palette::new(&[[255, 0, 0], [0, 255, 0], [255, 255, 255]]).unwrap()
}

/// One render at a time: Mesa lavapipe, the software GPU of the CI, can
/// crash when several devices compile pipelines at once
static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn render(width: u32, height: u32, frame: &Frame, filter: Filter, mode: ScalingMode) -> Vec<u8> {
    let _gpu = GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut renderer = OffscreenRenderer::new(width, height).expect("a GPU adapter is needed");
    renderer.set_settings(Settings {
        scaling_mode: mode,
        ..Default::default()
    });
    renderer.set_filter(filter);
    renderer.render(frame).unwrap()
}

fn pixel(image: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    image[offset..offset + 4].try_into().unwrap()
}

#[test]
fn every_filter_renders() {
    let palette = palette();
    let pixels: Vec<u8> = (0..16 * 16).map(|i| (i % 3) as u8).collect();
    let frame = Frame::new(16, 16, &pixels, &palette).unwrap();
    for filter in Filter::ALL {
        let image = render(64, 64, &frame, filter, ScalingMode::default());
        assert_eq!(image.len(), 64 * 64 * 4, "{}", filter.name());
        assert!(
            image.chunks(4).any(|p| p != BLACK),
            "{} drew nothing",
            filter.name()
        );
    }
}

#[test]
fn sharp_bilinear_is_exact_at_integer_scales() {
    let palette = palette();
    let pixels = [0, 1, 1, 0];
    let frame = Frame::new(2, 2, &pixels, &palette).unwrap();
    let nearest = render(8, 8, &frame, Filter::Nearest, ScalingMode::default());
    let sharp = render(8, 8, &frame, Filter::SharpBilinear, ScalingMode::default());
    assert_eq!(sharp, nearest);
}

#[test]
fn sharp_bilinear_blends_only_on_edges() {
    // 2 pixels over 5: the middle screen pixel straddles both
    let palette = palette();
    let pixels = [0, 1];
    let frame = Frame::new(2, 1, &pixels, &palette).unwrap();
    let image = render(5, 1, &frame, Filter::SharpBilinear, ScalingMode::Stretch);
    assert_eq!(pixel(&image, 5, 0, 0), RED);
    assert_eq!(pixel(&image, 5, 4, 0), GREEN);
    let middle = pixel(&image, 5, 2, 0);
    assert!(middle[0] > 50 && middle[1] > 50, "blended: {middle:?}");
}

#[test]
fn scale2x_rounds_corners() {
    // Red pixel with green on its right and below: its bottom-right quarter
    // turns green, where nearest neighbour keeps it red
    let palette = palette();
    let pixels = [0, 1, 1, 1];
    let frame = Frame::new(2, 2, &pixels, &palette).unwrap();
    let nearest = render(4, 4, &frame, Filter::Nearest, ScalingMode::default());
    let scale2x = render(4, 4, &frame, Filter::Scale2x, ScalingMode::default());
    assert_eq!(pixel(&nearest, 4, 1, 1), RED);
    assert_eq!(pixel(&scale2x, 4, 1, 1), GREEN);
    assert_eq!(pixel(&scale2x, 4, 0, 0), RED);
    assert_eq!(pixel(&scale2x, 4, 3, 3), GREEN);
}

#[test]
fn scanlines_darken_between_lines() {
    let palette = palette();
    let pixels = [2; 4];
    let frame = Frame::new(2, 2, &pixels, &palette).unwrap();
    let image = render(8, 8, &frame, Filter::Scanlines, ScalingMode::default());
    // Rows 1-2: middle of the first source line; rows 0 and 3: its edges
    assert_eq!(pixel(&image, 8, 3, 1), WHITE);
    let edge = pixel(&image, 8, 3, 0);
    assert!(edge[0] < 230, "darker edge: {edge:?}");
}

#[test]
fn crt_curves_the_picture() {
    let palette = palette();
    let pixels = [2; 64 * 64];
    let frame = Frame::new(64, 64, &pixels, &palette).unwrap();
    let image = render(256, 256, &frame, Filter::Crt, ScalingMode::default());
    assert_eq!(
        pixel(&image, 256, 0, 0),
        BLACK,
        "corner outside the curved glass"
    );
    assert_ne!(pixel(&image, 256, 128, 129), BLACK);
}

/// A 16x16 picture: a white disc on red, a green diagonal.
fn shapes() -> Vec<u8> {
    (0..16 * 16)
        .map(|i| {
            let (x, y) = (i % 16, i / 16);
            if x == y {
                1
            } else if (x - 5) * (x - 5) + (y - 9) * (y - 9) < 12 {
                2
            } else {
                0
            }
        })
        .map(|v: i32| v as u8)
        .collect()
}

#[test]
fn scalefx_smooths_with_original_colours_only() {
    let palette = palette();
    let pixels = shapes();
    let frame = Frame::new(16, 16, &pixels, &palette).unwrap();
    let nearest = render(48, 48, &frame, Filter::Nearest, ScalingMode::default());
    let scalefx = render(48, 48, &frame, Filter::ScaleFx, ScalingMode::default());
    assert_ne!(scalefx, nearest, "edges moved");
    for colour in scalefx.chunks(4) {
        assert!(
            [RED, GREEN, WHITE].contains(&colour.try_into().unwrap()),
            "{colour:?}"
        );
    }
    // Flat areas are untouched
    assert_eq!(pixel(&scalefx, 48, 46, 2), RED);
}

#[test]
fn xbr_blends_diagonals() {
    let palette = palette();
    let pixels = shapes();
    let frame = Frame::new(16, 16, &pixels, &palette).unwrap();
    let nearest = render(64, 64, &frame, Filter::Nearest, ScalingMode::default());
    let xbr = render(64, 64, &frame, Filter::Xbr, ScalingMode::default());
    assert_ne!(xbr, nearest);
    let blended = xbr
        .chunks(4)
        .filter(|c| ![RED, GREEN, WHITE].contains(&(*c).try_into().unwrap()))
        .count();
    assert!(blended > 0, "anti-aliased edges");
    assert_eq!(pixel(&xbr, 64, 62, 2), RED);
}
