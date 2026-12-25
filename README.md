# retro-render

[![CI](https://github.com/leirn/retro-render/actions/workflows/ci.yml/badge.svg)](https://github.com/leirn/retro-render/actions/workflows/ci.yml)

GPU rendering of indexed-color retro framebuffers, for emulators and ports of old games.

Those programs produce small images where each pixel is an index into a palette:
256x240 for the NES, 320x200 for VGA games... `retro-render` draws such a frame into
a window with [wgpu](https://wgpu.rs) (Vulkan, Metal, DirectX 12, OpenGL):

- palette lookup on the GPU: palette changes (fades) cost nothing,
- scaling modes: aspect fit (letterboxing), integer factor, aspect fill, stretch,
- aspect ratio correction for the non-square pixels of the original hardware
  (e.g. 320x200 or 256x240 shown at 4:3),
- an offscreen renderer for tests and screenshots, which also runs on a software GPU,
- optional display filters (feature `filters`): pixel-art upscalers (Scale2x, ScaleFX, xBR),
  sharp bilinear, scanlines, CRT.

It works with any window library providing `raw-window-handle` 0.6 handles
(SDL2 with its `raw-window-handle` feature, winit...). Input, events and sound stay
with that library.

Used by [nes_emu_rust](https://github.com/leirn/nes_emu_rust) and
[rustaplex](https://github.com/leirn/rustaplex).

## Usage

```toml
[dependencies]
retro-render = "0.1"
```

```rust
use retro_render::{Frame, Palette, PixelAspect, Renderer};

let (width, height) = window.size();
let mut renderer = Renderer::new(&window, width, height)?;
renderer.set_pixel_aspect(PixelAspect::display_ratio(4.0, 3.0));

let palette = Palette::new(&[[0, 0, 0], [255, 255, 255]])?;
renderer.render(&Frame::new(320, 200, &pixels, &palette)?)?;
```

Call `renderer.resize(width, height)` when the window is resized. When the renderer is
stored in the same struct as the window, create it with the `unsafe`
`Renderer::new_unchecked` and keep the window alive as long as the renderer.

A complete SDL2 example: `cargo run --example sdl2_window` (F1: scaling mode, F2: 4:3).

## Display filters

Opt-in, so that programs that do not use them do not compile them:

```toml
[dependencies]
retro-render = { version = "0.1", features = ["filters"] }
```

```rust
use retro_render::Filter;

renderer.set_filter(Filter::Crt);
// or cycle through them from a key: renderer.set_filter(renderer.filter().next());
```

| Filter | Look |
|---|---|
| `Nearest` (default) | square sharp pixels; uneven widths at non-integer scales |
| `SharpBilinear` | sharp pixels of even widths: blends only across the screen pixel on their edges |
| `Scale2x` | EPX: rounds the diagonal edges of pixel art, keeps its colours |
| `ScaleFx` | ScaleFX: follows slopes up to 6 pixels long, keeps only the original colours (5 passes) |
| `Xbr` | xBR level 2: smooth anti-aliased curves and diagonals, blends colours on the edges |
| `Scanlines` | dark gaps between the source lines |
| `Crt` | curved glass, scanlines, aperture grille, darker corners (best from 3x) |

`Nearest` costs nothing extra. `Scale2x` works on the palette indices in one pass; the
others decode the frame to an RGB texture of the source size, then filter it into the
window (ScaleFX runs four analysis passes at the source size first). GPU objects are
only created, and each filter's shaders only compiled, when it is first used.

xBR (Hyllian) and ScaleFX (Sp00kyFox) are ports of the MIT-licensed libretro shaders;
their license is at the top of `shaders/xbr.wgsl` and `shaders/scalefx.wgsl`.

`cargo run --example filter_gallery --features filters -- folder` saves the same
picture through every filter, and `sdl2_window` cycles them with F4.

## Roadmap

- 0.1: palette lookup, scaling modes, aspect correction, offscreen rendering
- Display filters (feature `filters`): sharp bilinear, Scale2x, ScaleFX, xBR,
  scanlines, CRT
- HD tile replacement: draw high-resolution versions of the source tiles
- Optional AI upscaling

## Tests

`cargo test` renders on the GPU. On a machine without GPU, install a software
Vulkan driver: Mesa lavapipe, package `mesa-vulkan-drivers` on Debian/Ubuntu.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for
inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual
licensed as above, without any additional terms or conditions.

Shaders ported from other projects keep their own license, stated at the top of each
file. Only permissively licensed (MIT, BSD, public domain...) shaders are included.
