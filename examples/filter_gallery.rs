//! Renders a small pixel-art picture through every filter and saves one PPM
//! image per filter, to compare them.
//!
//! ```sh
//! cargo run --example filter_gallery --features filters -- output_folder
//! ```

use retro_render::{Filter, Frame, OffscreenRenderer, Palette};
use std::io::Write;

const WIDTH: u32 = 64;
const HEIGHT: u32 = 48;
const SCALE: u32 = 5;

/// A disc, a diagonal, a checkerboard and colour bands.
fn picture() -> Vec<u8> {
    let mut pixels = vec![0u8; (WIDTH * HEIGHT) as usize];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (fx, fy) = (x as i32 - 20, y as i32 - 22);
            let index = if fx * fx + fy * fy < 14 * 14 {
                if (fx + 4).pow(2) + (fy + 4).pow(2) < 16 {
                    4
                } else {
                    1
                }
            } else if x >= 40 && (x as i32 - 40 - y as i32).abs() <= 1 {
                2
            } else if x >= 40 && y >= 30 {
                if (x / 2 + y / 2) % 2 == 0 { 3 } else { 0 }
            } else if y < 4 {
                5 + (x / 8) as u8 % 4
            } else {
                0
            };
            pixels[(y * WIDTH + x) as usize] = index;
        }
    }
    pixels
}

fn main() {
    let folder = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let palette = Palette::new(&[
        [20, 24, 48],
        [240, 180, 40],
        [90, 220, 120],
        [230, 230, 240],
        [30, 30, 30],
        [220, 60, 60],
        [60, 120, 220],
        [200, 80, 200],
        [80, 200, 200],
    ])
    .unwrap();
    let pixels = picture();
    let frame = Frame::new(WIDTH, HEIGHT, &pixels, &palette).unwrap();
    let mut renderer =
        OffscreenRenderer::new(WIDTH * SCALE, HEIGHT * SCALE).expect("a GPU adapter is needed");
    for filter in Filter::ALL {
        renderer.set_filter(filter);
        let rgba = renderer.render(&frame).unwrap();
        let name = filter.name().to_lowercase().replace(' ', "_");
        let path = format!("{folder}/{name}.ppm");
        let mut file = std::fs::File::create(&path).unwrap();
        write!(file, "P6\n{} {}\n255\n", WIDTH * SCALE, HEIGHT * SCALE).unwrap();
        let rgb: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        file.write_all(&rgb).unwrap();
        println!("{path}");
    }
}
