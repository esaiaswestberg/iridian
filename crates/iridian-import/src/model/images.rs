//! The images on models.

use std::{
    collections::HashMap,
    io::Cursor,
    panic::{AssertUnwindSafe, catch_unwind},
};

use image::{ImageFormat, ImageReader, Limits};

use super::Model;

/// Larger ones are scaled down, in pixels along each side.
const LARGEST: u32 = 1024;
/// The sides of what is scaled down, and how many bytes that may take.
const LARGEST_SOURCE: u32 = 16384;
const MOST_BYTES: u64 = 512 << 20;
/// How many pixels there can be in all images of a model.
const MOST_PIXELS: usize = 32 << 20;

/// What is on triangles.
#[derive(Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Red, green, blue and how opaque it is of each, from the top left. As on a screen.
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Image({} × {})", self.width, self.height)
    }
}

/// Those that have been read.
#[derive(Default)]
pub struct Images(HashMap<String, Option<u32>>);

impl Images {
    /// The position of an image in those of the model. Reads it if that has not been done. If it can't, that
    /// is a warning.
    pub fn add(
        &mut self,
        model: &mut Model,
        key: &str,
        name: &str,
        read: impl FnOnce() -> Result<Vec<u8>, String>,
    ) -> Option<u32> {
        if let Some(known) = self.0.get(key) {
            return *known;
        }
        let room = MOST_PIXELS - model.images.iter().map(Image::len).sum::<usize>();
        let image = read().and_then(|bytes| {
            // Like everything else, they can be from anywhere.
            let result = catch_unwind(AssertUnwindSafe(|| Image::read(&bytes)));
            result.unwrap_or_else(|_| Err("it is damaged".into()))
        });
        let image = image.and_then(|image| match image.len() > room {
            true => Err("there are too many".into()),
            false => Ok(image),
        });
        let position = match image {
            Ok(image) => {
                model.images.push(image);
                Some(model.images.len() as u32 - 1)
            }
            Err(error) => {
                let warning = format!("the image {name} cannot be shown: {error}");
                model.warnings.push(warning);
                None
            }
        };
        self.0.insert(key.into(), position);
        position
    }
}

impl Image {
    /// In pixels.
    fn len(&self) -> usize {
        self.pixels.len() / 4
    }

    fn read(bytes: &[u8]) -> Result<Self, String> {
        let format = image::guess_format(bytes).ok();
        let format = format.filter(|f| matches!(f, ImageFormat::Png | ImageFormat::Jpeg));
        let format = format.ok_or("it is neither PNG nor JPEG")?;
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = Limits::default();
        limits.max_image_width = Some(LARGEST_SOURCE);
        limits.max_image_height = Some(LARGEST_SOURCE);
        limits.max_alloc = Some(MOST_BYTES);
        reader.limits(limits);
        let image = reader.decode().map_err(|error| match error {
            image::ImageError::Limits(_) => "it is too large".into(),
            error => format!("{error}"),
        })?;
        let image = match image.width().max(image.height()) > LARGEST {
            true => image.thumbnail(LARGEST, LARGEST),
            false => image,
        };
        let image = image.into_rgba8();
        Ok(Self {
            width: image.width(),
            height: image.height(),
            pixels: image.into_raw(),
        })
    }
}
