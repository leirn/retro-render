//! GPU rendering tests, run without a window through `OffscreenRenderer`.
//!
//! They need a GPU adapter: on a machine without GPU, install a software Vulkan
//! driver (Mesa lavapipe, package `mesa-vulkan-drivers` on Debian/Ubuntu).

use retro_render::{Frame, OffscreenRenderer, Palette, PixelAspect, ScalingMode, Settings};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

fn palette() -> Palette {
    Palette::new(&[[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]]).unwrap()
}

fn pixel(image: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    image[offset..offset + 4].try_into().unwrap()
}

fn render(width: u32, height: u32, frame: &Frame, settings: Settings) -> Vec<u8> {
    let mut renderer = OffscreenRenderer::new(width, height).expect("a GPU adapter is needed");
    renderer.set_settings(settings);
    renderer.render(frame).unwrap()
}

#[test]
fn same_size_matches_cpu_conversion() {
    // 256x240 with every palette index, compared to the CPU reference
    let colors: Vec<[u8; 3]> = (0..=255u8).map(|i| [i, 255 - i, i / 2]).collect();
    let palette = Palette::new(&colors).unwrap();
    let pixels: Vec<u8> = (0..256 * 240).map(|i| (i * 7 % 256) as u8).collect();
    let frame = Frame::new(256, 240, &pixels, &palette).unwrap();
    let image = render(256, 240, &frame, Settings::default());
    assert_eq!(image, frame.to_rgba());
}

#[test]
fn nearest_neighbor_doubles_pixels() {
    let palette = palette();
    let pixels = [0, 1, 2, 3];
    let frame = Frame::new(2, 2, &pixels, &palette).unwrap();
    let image = render(4, 4, &frame, Settings::default());
    for (x, y, color) in [(0, 0, RED), (1, 1, RED), (2, 0, GREEN), (3, 1, GREEN)] {
        assert_eq!(pixel(&image, 4, x, y), color, "pixel ({}, {})", x, y);
    }
    for (x, y, color) in [(0, 2, BLUE), (1, 3, BLUE), (2, 2, WHITE), (3, 3, WHITE)] {
        assert_eq!(pixel(&image, 4, x, y), color, "pixel ({}, {})", x, y);
    }
}

#[test]
fn aspect_fit_adds_black_bars() {
    // 2x1 image in a 4x4 target: 4x2 image centered vertically
    let palette = palette();
    let pixels = [0, 2];
    let frame = Frame::new(2, 1, &pixels, &palette).unwrap();
    let image = render(4, 4, &frame, Settings::default());
    for x in 0..4 {
        assert_eq!(pixel(&image, 4, x, 0), BLACK);
        assert_eq!(pixel(&image, 4, x, 3), BLACK);
    }
    assert_eq!(pixel(&image, 4, 0, 1), RED);
    assert_eq!(pixel(&image, 4, 3, 2), BLUE);
}

#[test]
fn stretch_fills_the_target() {
    let palette = palette();
    let pixels = [0, 2];
    let frame = Frame::new(2, 1, &pixels, &palette).unwrap();
    let settings = Settings {
        scaling_mode: ScalingMode::Stretch,
        ..Default::default()
    };
    let image = render(4, 4, &frame, settings);
    assert_eq!(pixel(&image, 4, 0, 0), RED);
    assert_eq!(pixel(&image, 4, 3, 3), BLUE);
}

#[test]
fn display_ratio_corrects_non_square_pixels() {
    // 2x2 image shown at 2:1 in a 4x4 target: 4x2, like AspectFit of a 2x1 image
    let palette = palette();
    let pixels = [0, 1, 2, 3];
    let frame = Frame::new(2, 2, &pixels, &palette).unwrap();
    let settings = Settings {
        pixel_aspect: PixelAspect::display_ratio(2.0, 1.0),
        ..Default::default()
    };
    let image = render(4, 4, &frame, settings);
    assert_eq!(pixel(&image, 4, 0, 0), BLACK);
    assert_eq!(pixel(&image, 4, 0, 1), RED);
    assert_eq!(pixel(&image, 4, 3, 2), WHITE);
}

#[test]
fn frame_size_and_palette_can_change() {
    let mut renderer = OffscreenRenderer::new(2, 2).expect("a GPU adapter is needed");
    let first = palette();
    let pixels = [0, 0, 0, 0];
    let image = renderer
        .render(&Frame::new(2, 2, &pixels, &first).unwrap())
        .unwrap();
    assert_eq!(pixel(&image, 2, 0, 0), RED);

    // New palette (fade) and new size
    let second = Palette::new(&[[0, 0, 255]]).unwrap();
    let pixels = [0];
    let image = renderer
        .render(&Frame::new(1, 1, &pixels, &second).unwrap())
        .unwrap();
    assert_eq!(pixel(&image, 2, 1, 1), BLUE);
}
