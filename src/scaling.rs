//! Where the image goes in the window

/// How the image is fitted into the window
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScalingMode {
    /// Largest size that keeps the aspect ratio, with black bars (letterboxing)
    #[default]
    AspectFit,
    /// Fills the window keeping the aspect ratio: the image is cropped
    AspectFill,
    /// Largest whole multiple of the image size: every source pixel has the same size
    IntegerFactor,
    /// Stretched to the whole window, aspect ratio ignored
    Stretch,
}

/// Shape of the source pixels.
///
/// Old systems did not have square pixels: Supaplex' 320x200 and the NES' 256x240
/// were both displayed at 4:3 on a TV. Use [`PixelAspect::display_ratio`] for that.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PixelAspect {
    /// Square pixels: the image keeps its width / height ratio
    #[default]
    Square,
    /// The whole image is shown with this width / height ratio (e.g. 4/3)
    DisplayRatio(f32),
}

impl PixelAspect {
    /// The whole image is displayed with a `width`:`height` ratio
    pub fn display_ratio(width: f32, height: f32) -> PixelAspect {
        PixelAspect::DisplayRatio(width / height)
    }
}

/// Rectangle in window pixels. May extend outside the window (AspectFill)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Left edge, from the left of the window
    pub x: f32,
    /// Top edge, from the top of the window
    pub y: f32,
    /// Width in window pixels
    pub width: f32,
    /// Height in window pixels
    pub height: f32,
}

/// Compute where to draw a `source_width` x `source_height` image in the window
pub fn compute_viewport(
    window_width: u32,
    window_height: u32,
    source_width: u32,
    source_height: u32,
    mode: ScalingMode,
    aspect: PixelAspect,
) -> Viewport {
    let window_width = window_width.max(1) as f32;
    let window_height = window_height.max(1) as f32;
    let ratio = match aspect {
        PixelAspect::Square => source_width as f32 / source_height as f32,
        PixelAspect::DisplayRatio(ratio) => ratio,
    };

    let (width, height) = match mode {
        ScalingMode::Stretch => (window_width, window_height),
        ScalingMode::AspectFit | ScalingMode::AspectFill => {
            let window_ratio = window_width / window_height;
            let fit_width = (window_ratio > ratio) == (mode == ScalingMode::AspectFit);
            if fit_width {
                // Window wider than the image: height is the limit
                (window_height * ratio, window_height)
            } else {
                (window_width, window_width / ratio)
            }
        }
        ScalingMode::IntegerFactor => {
            // Size of the image at factor 1, with the aspect correction applied on the width
            let base_width = source_height as f32 * ratio;
            let base_height = source_height as f32;
            let factor = (window_width / base_width)
                .min(window_height / base_height)
                .floor()
                .max(1.0);
            (base_width * factor, base_height * factor)
        }
    };

    Viewport {
        x: ((window_width - width) / 2.0).round(),
        y: ((window_height - height) / 2.0).round(),
        width: width.round(),
        height: height.round(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport(window: (u32, u32), mode: ScalingMode, aspect: PixelAspect) -> Viewport {
        compute_viewport(window.0, window.1, 256, 240, mode, aspect)
    }

    #[test]
    fn aspect_fit_letterboxes_wide_windows() {
        let v = viewport((1920, 1080), ScalingMode::AspectFit, PixelAspect::Square);
        assert_eq!((v.width, v.height), (1152.0, 1080.0));
        assert_eq!((v.x, v.y), (384.0, 0.0));
    }

    #[test]
    fn aspect_fit_pillarboxes_tall_windows() {
        let v = viewport((512, 1000), ScalingMode::AspectFit, PixelAspect::Square);
        assert_eq!((v.width, v.height), (512.0, 480.0));
        assert_eq!(v.y, 260.0);
    }

    #[test]
    fn aspect_fill_crops() {
        let v = viewport((1920, 1080), ScalingMode::AspectFill, PixelAspect::Square);
        assert_eq!((v.width, v.height), (1920.0, 1800.0));
        assert_eq!(v.y, -360.0);
    }

    #[test]
    fn integer_factor() {
        let v = viewport(
            (1920, 1080),
            ScalingMode::IntegerFactor,
            PixelAspect::Square,
        );
        assert_eq!((v.width, v.height), (1024.0, 960.0));
        assert_eq!((v.x, v.y), (448.0, 60.0));
    }

    #[test]
    fn integer_factor_is_at_least_one() {
        let v = viewport((100, 100), ScalingMode::IntegerFactor, PixelAspect::Square);
        assert_eq!((v.width, v.height), (256.0, 240.0));
    }

    #[test]
    fn display_ratio_4_3() {
        // Supaplex: 320x200 shown at 4:3
        let v = compute_viewport(
            1600,
            1200,
            320,
            200,
            ScalingMode::AspectFit,
            PixelAspect::display_ratio(4.0, 3.0),
        );
        assert_eq!((v.width, v.height), (1600.0, 1200.0));
    }

    #[test]
    fn stretch() {
        let v = viewport((800, 600), ScalingMode::Stretch, PixelAspect::Square);
        assert_eq!((v.x, v.y, v.width, v.height), (0.0, 0.0, 800.0, 600.0));
    }
}
