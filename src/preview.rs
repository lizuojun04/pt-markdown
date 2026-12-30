#[cfg(feature = "terminal")]
mod grid;
use crate::{
    graphics::{CellSize, Crop, Mode, Placement, Texture},
    layout,
};
use base64::{Engine, engine::general_purpose::STANDARD};
#[cfg(feature = "terminal")]
pub use grid::Grid;
/// Bind these actions to keys, mouse gestures or touch controls in the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    ZoomIn,
    ZoomOut,
    Fit,
    Actual,
    Left,
    Right,
    Up,
    Down,
}

use image::{DynamicImage, GenericImageView, ImageFormat};
use ratatui::{prelude::*, widgets::Paragraph};

#[derive(Clone)]
enum Picture {
    Graphic(Texture),
    Blocks(std::sync::Arc<DynamicImage>, Mode),
}

#[derive(Clone)]
pub struct Viewer {
    picture: Picture,
    size: (f32, f32),
    zoom: Option<f32>,
    scale: f32,
    center: (f32, f32),
    visible: (f32, f32),
}

impl Viewer {
    /// Load original image bytes for zoom and export, including in block mode.
    pub fn image(bytes: &[u8], mode: Mode) -> Option<Self> {
        Self::decoded(bytes, mode, None)
    }
    /// Keep a validated PNG payload for terminals accepting base64 directly.
    pub fn image_base64(data: String, mode: Mode) -> Option<Self> {
        let bytes = STANDARD.decode(&data).ok()?;
        let png = (image::guess_format(&bytes).ok()? == ImageFormat::Png).then_some(data);
        Self::decoded(&bytes, mode, png)
    }
    fn decoded(bytes: &[u8], mode: Mode, original: Option<String>) -> Option<Self> {
        let image = crate::visual::decoded(bytes)?;
        let (w, h) = image.dimensions();
        if !mode.graphics() {
            return Some(Self::from_picture(
                Picture::Blocks(image.into(), mode),
                w,
                h,
            ));
        }
        Some(Self::graphic(Texture::new(mode, &image, original)?, w, h))
    }

    /// An encoded PNG frame from the caller's trusted decoder. No second
    /// pixel decode when the original frame can be sent to Kitty.
    pub fn frame(data: &[u8], mode: Mode, max_side: Option<u32>) -> Option<Self> {
        let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(data), ImageFormat::Png)
            .into_dimensions()
            .ok()?;
        if !mode.graphics() {
            return Self::image(data, mode);
        }
        if let Some(limit) = max_side
            && w.max(h) > limit
        {
            if limit == 0 {
                return None;
            }
            let image = image::load_from_memory_with_format(data, ImageFormat::Png).ok()?;
            let scaled = image.thumbnail(limit, limit);
            let texture = Texture::from_image(mode, &scaled)?.playback();
            return Some(Self::graphic(texture, scaled.width(), scaled.height()));
        }
        Some(Self::graphic(
            Texture::from_png(mode, STANDARD.encode(data)).playback(),
            w,
            h,
        ))
    }

    /// An encoded PNG frame sent by a trusted decoder over a text transport.
    /// On a graphics terminal the original payload goes straight to the texture.
    pub fn frame_base64(data: String, mode: Mode, max_side: Option<u32>) -> Option<Self> {
        if mode.graphics() {
            let head = STANDARD.decode(data.get(..32)?).ok()?;
            if !head.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
                return None;
            }
            let w = u32::from_be_bytes(head.get(16..20)?.try_into().ok()?);
            let h = u32::from_be_bytes(head.get(20..24)?.try_into().ok()?);
            if w == 0 || h == 0 {
                return None;
            }
            if max_side.is_none_or(|limit| w.max(h) <= limit) {
                return Some(Self::graphic(
                    Texture::from_png(mode, data).playback(),
                    w,
                    h,
                ));
            }
        }
        Self::frame(&STANDARD.decode(data).ok()?, mode, max_side)
    }
    pub fn bytes(&self) -> usize {
        match &self.picture {
            Picture::Blocks(img, _) => img.as_bytes().len(),
            Picture::Graphic(t) => t.bytes(),
        }
    }
    pub fn is_graphic(&self) -> bool {
        matches!(self.picture, Picture::Graphic(_))
    }
    pub fn dimensions(&self) -> (u32, u32) {
        (self.size.0 as u32, self.size.1 as u32)
    }

    pub(crate) fn graphic(texture: Texture, w: u32, h: u32) -> Self {
        Self::from_picture(Picture::Graphic(texture), w, h)
    }

    fn from_picture(picture: Picture, w: u32, h: u32) -> Self {
        Self {
            picture,
            size: (w as f32, h as f32),
            zoom: None,
            scale: 1.,
            center: (w as f32 / 2., h as f32 / 2.),
            visible: (w as f32, h as f32),
        }
    }

    pub fn png(&self) -> std::io::Result<Vec<u8>> {
        use std::io::{Cursor, Error};
        let (w, h) = self.visible;
        let x = (self.center.0 - w / 2.).round().clamp(0., self.size.0 - w) as u32;
        let y = (self.center.1 - h / 2.).round().clamp(0., self.size.1 - h) as u32;
        let decoded;
        let image = match &self.picture {
            Picture::Graphic(texture) => {
                let bytes = texture.png()?;
                if self.visible == self.size {
                    return Ok(bytes);
                }
                decoded = image::load_from_memory(&bytes).map_err(Error::other)?;
                &decoded
            }
            Picture::Blocks(img, _) => img.as_ref(),
        };
        let mut png = Cursor::new(Vec::new());
        image
            .crop_imm(x, y, w as u32, h as u32)
            .write_to(&mut png, ImageFormat::Png)
            .map_err(Error::other)?;
        Ok(png.into_inner())
    }

    pub fn adjust(&mut self, key: Action) {
        use Action::*;
        let (w, h) = self.visible;
        match key {
            ZoomIn => self.zoom = Some(self.scale * 1.25),
            ZoomOut => self.zoom = Some(self.scale / 1.25),
            Fit => self.zoom = None,
            Actual => self.zoom = Some(1.),
            Left => self.center.0 -= w / 6.,
            Right => self.center.0 += w / 6.,
            Up => self.center.1 -= h / 6.,
            Down => self.center.1 += h / 6.,
        }
    }

    pub fn canvas(
        &mut self,
        f: &mut Frame,
        rect: Rect,
        cell: CellSize,
        placements: &mut Vec<Placement>,
    ) -> String {
        let rect = rect.intersection(f.area());
        if rect.is_empty() {
            return String::new();
        }
        let (cw, ch) = cell.pixels();
        let (iw, ih) = self.size;
        let (aw, ah) = (rect.width as f32, rect.height as f32);
        let fit = (aw * cw / iw).min(ah * ch / ih);
        self.scale = self
            .zoom
            .unwrap_or(fit)
            .clamp((cw / iw).min(ch / ih).min(1.), (aw * cw).min(ah * ch));
        let w = (iw * self.scale / cw).ceil().clamp(1., aw) as u16;
        let h = (ih * self.scale / ch).ceil().clamp(1., ah) as u16;
        let area = Rect::new(
            rect.x + (rect.width - w) / 2,
            rect.y + (rect.height - h) / 2,
            w,
            h,
        );
        let axis = |size: f32, pixels: f32, center: &mut f32| {
            let visible = if self.scale <= fit {
                size
            } else {
                (pixels / self.scale).round().clamp(1., size)
            };
            let start = (*center - visible / 2.).round().clamp(0., size - visible);
            *center = start + visible / 2.;
            (start as u32, visible as u32)
        };
        let (x, width) = axis(iw, aw * cw, &mut self.center.0);
        let (y, height) = axis(ih, ah * ch, &mut self.center.1);
        self.visible = (width as f32, height as f32);
        match &self.picture {
            Picture::Graphic(texture) => {
                texture.place(
                    f,
                    area,
                    Some(Crop {
                        x,
                        y,
                        width,
                        height,
                        actual: self.scale == 1.,
                    }),
                    placements,
                );
            }
            Picture::Blocks(image, mode) => {
                let pixels = image.view(x, y, width, height);
                let thumb = image::imageops::thumbnail(&*pixels, w.into(), u32::from(h) * 2);
                f.render_widget(
                    Paragraph::new(layout::half_blocks(
                        &DynamicImage::ImageRgba8(thumb).into_rgb8(),
                    )),
                    area,
                );
                if *mode == Mode::Mono {
                    crate::graphics::monochrome(f.buffer_mut(), area);
                }
            }
        }
        if self.zoom.is_none() {
            "Fit".to_owned()
        } else {
            format!("{:.0}%", self.scale * 100.)
        }
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn playback_downscales_only_when_needed_and_preserves_geometry() {
        let mut png = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(720, 540)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let data = png.get_ref();
        let frame = |bound| Viewer::frame(data, Mode::Tmux, bound).unwrap();
        assert_eq!(frame(None).size, (720., 540.));
        assert_eq!(frame(Some(800)).size, (720., 540.));
        assert_eq!(frame(Some(320)).size, (320., 240.));
        assert!(matches!(
            Viewer::frame(data, Mode::Blocks, None).unwrap().picture,
            Picture::Blocks(..)
        ));
    }
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;

    #[test]
    fn png_uses_the_current_crop_in_both_terminal_modes() {
        let img = image::RgbImage::from_fn(8, 6, |x, y| image::Rgb([x as u8, y as u8, 0]));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png).unwrap();
        for mode in [Mode::Kitty, Mode::Blocks] {
            let mut view = Viewer::frame(png.get_ref(), mode, None).unwrap();
            view.center = (4.5, 3.);
            view.visible = (3., 2.);
            let shot = image::load_from_memory(&view.png().unwrap())
                .unwrap()
                .to_rgb8();
            assert_eq!(shot.dimensions(), (3, 2));
            assert_eq!(shot.get_pixel(0, 0), img.get_pixel(3, 2));
        }
    }
}
