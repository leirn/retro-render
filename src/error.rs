use std::fmt;

/// Error while setting up the GPU or rendering
#[derive(Debug)]
#[non_exhaustive]
pub enum RenderError {
    /// No compatible GPU adapter (not even a software one)
    NoAdapter(String),
    /// The GPU device could not be created
    Device(String),
    /// The window cannot be rendered to
    Surface(String),
    /// Reading the image back from the GPU failed
    Readback(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::NoAdapter(error) => write!(f, "no compatible GPU adapter: {}", error),
            RenderError::Device(error) => write!(f, "cannot create the GPU device: {}", error),
            RenderError::Surface(error) => write!(f, "cannot render to the window: {}", error),
            RenderError::Readback(error) => write!(f, "cannot read the image back: {}", error),
        }
    }
}

impl std::error::Error for RenderError {}
