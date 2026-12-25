//! Animated 256x240 test pattern in an SDL2 window.
//!
//! Keys: F1 cycles the scaling modes, F2 toggles 4:3 display, F3 toggles VSync,
//! F4 cycles the display filters (with `--features filters`), Escape quits.
//! Run with `cargo run --example sdl2_window`.

use retro_render::{Frame, Palette, PixelAspect, Renderer, ScalingMode};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;

const WIDTH: u32 = 256;
const HEIGHT: u32 = 240;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let window = video
        .window("retro-render", WIDTH * 3, HEIGHT * 3)
        .position_centered()
        .resizable()
        .build()?;

    let (width, height) = window.size();
    let mut renderer = Renderer::new(&window, width, height)?;

    // 16 shades of a rainbow
    let colors: Vec<[u8; 3]> = (0..16)
        .map(|i| {
            let hue = i as f32 / 16.0 * 6.0;
            let x = (1.0 - (hue % 2.0 - 1.0).abs()) * 255.0;
            let (r, g, b) = match hue as u32 {
                0 => (255.0, x, 0.0),
                1 => (x, 255.0, 0.0),
                2 => (0.0, 255.0, x),
                3 => (0.0, x, 255.0),
                4 => (x, 0.0, 255.0),
                _ => (255.0, 0.0, x),
            };
            [r as u8, g as u8, b as u8]
        })
        .collect();
    let palette = Palette::new(&colors)?;

    let modes = [
        ScalingMode::AspectFit,
        ScalingMode::IntegerFactor,
        ScalingMode::AspectFill,
        ScalingMode::Stretch,
    ];
    let mut mode_index = 0;
    let mut is_4_3 = false;
    let mut pixels = vec![0u8; (WIDTH * HEIGHT) as usize];
    let mut events = sdl.event_pump()?;

    for time in 0u32.. {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                } => return Ok(()),
                Event::KeyDown {
                    keycode: Some(Keycode::F1),
                    ..
                } => {
                    mode_index = (mode_index + 1) % modes.len();
                    renderer.set_scaling_mode(modes[mode_index]);
                    println!("Scaling mode: {:?}", modes[mode_index]);
                }
                Event::KeyDown {
                    keycode: Some(Keycode::F2),
                    ..
                } => {
                    is_4_3 = !is_4_3;
                    renderer.set_pixel_aspect(if is_4_3 {
                        PixelAspect::display_ratio(4.0, 3.0)
                    } else {
                        PixelAspect::Square
                    });
                }
                Event::KeyDown {
                    keycode: Some(Keycode::F3),
                    ..
                } => {
                    let enabled = !renderer.is_vsync_enabled();
                    renderer.set_vsync(enabled);
                    println!("VSync: {}", enabled);
                }
                #[cfg(feature = "filters")]
                Event::KeyDown {
                    keycode: Some(Keycode::F4),
                    ..
                } => {
                    let filter = renderer.filter().next();
                    renderer.set_filter(filter);
                    println!("Filter: {}", filter.name());
                }
                Event::Window {
                    win_event: WindowEvent::SizeChanged(..),
                    ..
                } => {
                    let (width, height) = window.size();
                    renderer.resize(width, height);
                }
                _ => {}
            }
        }

        // Moving diagonal stripes, with a white border to check the edges
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let index = (y * WIDTH + x) as usize;
                pixels[index] = if x == 0 || y == 0 || x == WIDTH - 1 || y == HEIGHT - 1 {
                    0
                } else {
                    (((x + y + time) / 8) % 16) as u8
                };
            }
        }
        renderer.render(&Frame::new(WIDTH, HEIGHT, &pixels, &palette)?)?;
    }
    Ok(())
}
