//! GPU rendering of indexed-color retro framebuffers.
//!
//! Emulators and ports of old games produce small images where each pixel is an index
//! into a palette: 256x240 for the NES, 320x200 for VGA games... `retro-render` takes
//! such a [`Frame`] and draws it into a window with [`wgpu`]: palette lookup on the GPU,
//! [`ScalingMode`]s (fit, integer factor, fill, stretch) and [`PixelAspect`] correction
//! for the non-square pixels of the original hardware.
//!
//! The window comes from any library that provides `raw-window-handle` 0.6 handles
//! (SDL2 with its `raw-window-handle` feature, winit...). Events, input and sound stay
//! with that library: `retro-render` only does the display.
//!
//! ```no_run
//! use retro_render::{Frame, Palette, PixelAspect, Renderer};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let sdl = sdl2::init()?;
//! let window = sdl.video()?.window("Game", 960, 600).resizable().build()?;
//! let (width, height) = window.size();
//! let mut renderer = Renderer::new(&window, width, height)?;
//! // 320x200 VGA image displayed at 4:3, as on a CRT
//! renderer.set_pixel_aspect(PixelAspect::display_ratio(4.0, 3.0));
//!
//! let palette = Palette::new(&[[0, 0, 0], [255, 255, 255]])?;
//! let pixels = vec![1u8; 320 * 200];
//! renderer.render(&Frame::new(320, 200, &pixels, &palette)?)?;
//! # Ok(())
//! # }
//! ```
//!
//! [`OffscreenRenderer`] renders into memory instead, without a window: for tests
//! and screenshots.
//!
//! # Display filters
//!
//! With the `filters` feature (off by default), `set_filter` on both renderers picks
//! a [`Filter`](crate::Filter): sharp bilinear, Scale2x, scanlines or a CRT look.
//! Without it, nothing of the filters is compiled.
//!
//! ```toml
//! retro-render = { version = "0.1", features = ["filters"] }
//! ```

#![warn(missing_docs)]

mod error;
#[cfg(feature = "filters")]
mod filter;
mod frame;
mod gpu;
mod renderer;
mod scaling;

pub use error::RenderError;
#[cfg(feature = "filters")]
pub use filter::Filter;
pub use frame::{Frame, FrameError, Palette, Rgb};
pub use renderer::{OffscreenRenderer, Renderer, Settings};
pub use scaling::{PixelAspect, ScalingMode, Viewport, compute_viewport};
