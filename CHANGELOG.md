# Changelog

## Unreleased

- Display filters behind the new `filters` feature (off by default): `Filter::Nearest`,
  `SharpBilinear`, `Scale2x`, `Scanlines`, `Crt`, chosen with `set_filter` on both
  renderers. Without the feature nothing changes
- `filter_gallery` example; F4 cycles the filters in `sdl2_window`
- Pixel-art upscalers `Filter::ScaleFx` (ScaleFX by Sp00kyFox, 5 passes, original colours
  only) and `Filter::Xbr` (xBR-lv2 by Hyllian), ported from the MIT-licensed libretro
  shaders; shaders compiled on first use of each filter

## 0.1.2

- Documentation for every public item, and a warning on missing docs
- README: depend on the crates.io version

## 0.1.1

First version published on crates.io.

- `Renderer::set_vsync`: VSync can be turned off when the program paces itself
  (e.g. an emulator synchronized on its audio output)

## 0.1.0

First version.

- `Frame` and `Palette`: indexed-color image (up to 256 colors) with validation
- `Renderer`: draws frames into any window providing `raw-window-handle` 0.6 handles,
  with VSync
- Palette lookup and nearest-neighbor scaling on the GPU (wgpu)
- Scaling modes: aspect fit, integer factor, aspect fill, stretch
- Pixel aspect correction (`PixelAspect::display_ratio(4.0, 3.0)`)
- `OffscreenRenderer`: renders into memory for tests and screenshots
- SDL2 example
