//! Input of the renderer: an indexed-color image and its palette

use std::fmt;

/// One RGB color of a palette
pub type Rgb = [u8; 3];

/// A palette of up to 256 colors. Pixels of a [`Frame`] are indices into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    colors: Vec<Rgb>,
}

impl Palette {
    /// Build a palette from its colors (1 to 256)
    pub fn new(colors: &[Rgb]) -> Result<Palette, FrameError> {
        if colors.is_empty() || colors.len() > 256 {
            return Err(FrameError::InvalidPaletteSize(colors.len()));
        }
        Ok(Palette {
            colors: colors.to_vec(),
        })
    }

    /// Number of colors
    pub fn len(&self) -> usize {
        self.colors.len()
    }

    /// Always false: a palette has at least one color
    pub fn is_empty(&self) -> bool {
        self.colors.is_empty()
    }

    /// The colors, in index order
    pub fn colors(&self) -> &[Rgb] {
        &self.colors
    }

    /// 256 RGBA entries, missing ones black: the layout uploaded to the GPU
    pub fn to_rgba_256(&self) -> [[u8; 4]; 256] {
        let mut rgba = [[0, 0, 0, 255]; 256];
        for (entry, color) in rgba.iter_mut().zip(&self.colors) {
            *entry = [color[0], color[1], color[2], 255];
        }
        rgba
    }
}

/// An indexed-color image: one palette index per pixel, row by row
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    width: u32,
    height: u32,
    pixels: &'a [u8],
    palette: &'a Palette,
}

impl<'a> Frame<'a> {
    /// `pixels` must hold exactly `width * height` palette indices
    pub fn new(
        width: u32,
        height: u32,
        pixels: &'a [u8],
        palette: &'a Palette,
    ) -> Result<Frame<'a>, FrameError> {
        if width == 0 || height == 0 {
            return Err(FrameError::EmptyFrame);
        }
        let expected = width as usize * height as usize;
        if pixels.len() != expected {
            return Err(FrameError::PixelCountMismatch {
                expected,
                actual: pixels.len(),
            });
        }
        Ok(Frame {
            width,
            height,
            pixels,
            palette,
        })
    }

    /// Width in pixels
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Palette indices, one byte per pixel, row by row
    pub fn pixels(&self) -> &'a [u8] {
        self.pixels
    }

    /// The palette the indices refer to
    pub fn palette(&self) -> &'a Palette {
        self.palette
    }

    /// RGBA conversion on the CPU (reference implementation, used by tests)
    pub fn to_rgba(&self) -> Vec<u8> {
        let rgba = self.palette.to_rgba_256();
        self.pixels
            .iter()
            .flat_map(|&index| rgba[index as usize])
            .collect()
    }
}

/// Invalid frame or palette
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Width or height is 0
    EmptyFrame,
    /// The pixel buffer does not hold `width * height` indices
    PixelCountMismatch {
        /// `width * height`
        expected: usize,
        /// Length of the pixel buffer
        actual: usize,
    },
    /// A palette needs 1 to 256 colors; holds the number given
    InvalidPaletteSize(usize),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::EmptyFrame => write!(f, "frame width and height must not be 0"),
            FrameError::PixelCountMismatch { expected, actual } => {
                write!(f, "expected {} pixels, got {}", expected, actual)
            }
            FrameError::InvalidPaletteSize(size) => {
                write!(f, "a palette has 1 to 256 colors, got {}", size)
            }
        }
    }
}

impl std::error::Error for FrameError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_pixel_count() {
        let palette = Palette::new(&[[0, 0, 0]]).unwrap();
        let pixels = [0u8; 5];
        assert_eq!(
            Frame::new(2, 2, &pixels, &palette).unwrap_err(),
            FrameError::PixelCountMismatch {
                expected: 4,
                actual: 5
            }
        );
    }

    #[test]
    fn rejects_invalid_palettes() {
        assert!(Palette::new(&[]).is_err());
        assert!(Palette::new(&[[0, 0, 0]; 257]).is_err());
        assert!(Palette::new(&[[0, 0, 0]; 256]).is_ok());
    }

    #[test]
    fn indices_outside_the_palette_are_black() {
        let palette = Palette::new(&[[10, 20, 30]]).unwrap();
        let pixels = [0u8, 7];
        let frame = Frame::new(2, 1, &pixels, &palette).unwrap();
        assert_eq!(frame.to_rgba(), vec![10, 20, 30, 255, 0, 0, 0, 255]);
    }
}
