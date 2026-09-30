//! 8-bit RGB images and the resampling recognition needs.
//!
//! Resampling follows OpenCV's conventions: pixel centres at half-integers
//! for resizing, integer coordinates for warping, because PaddleOCR's models
//! were trained on images OpenCV prepared, and a half-pixel shift is a shift
//! the networks never saw.

use crate::geometry::Homography;
use crate::Error;

#[derive(Debug, Clone, PartialEq)]
pub struct RgbImage {
    pub width: u32,
    pub height: u32,
    /// Three bytes a pixel, rows from the top.
    pub data: Vec<u8>,
}

impl RgbImage {
    pub fn new(width: u32, height: u32) -> RgbImage {
        RgbImage {
            width,
            height,
            data: vec![0; width as usize * height as usize * 3],
        }
    }

    /// An RGBA canvas as RGB, composited over white: a transparent pixel on a
    /// page is paper, not ink.
    pub fn from_rgba(rgba: &[u8], width: u32, height: u32) -> Result<RgbImage, Error> {
        let pixels = width as usize * height as usize;
        if width == 0 || height == 0 {
            return Err(Error::new("the image is empty"));
        }
        if rgba.len() != pixels * 4 {
            return Err(Error::new(format!(
                "{} bytes is not a {width}×{height} RGBA image",
                rgba.len()
            )));
        }
        let mut data = Vec::with_capacity(pixels * 3);
        for pixel in rgba.chunks_exact(4) {
            let alpha = u32::from(pixel[3]);
            for &channel in &pixel[..3] {
                let blended = (u32::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255;
                data.push(blended as u8);
            }
        }
        Ok(RgbImage { width, height, data })
    }

    #[inline]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let at = (y as usize * self.width as usize + x as usize) * 3;
        [self.data[at], self.data[at + 1], self.data[at + 2]]
    }

    /// Bilinear resize, as `cv::resize(.., INTER_LINEAR)`.
    pub fn resized(&self, width: u32, height: u32) -> RgbImage {
        let mut out = RgbImage::new(width, height);
        if width == 0 || height == 0 {
            return out;
        }
        let axis = |source: u32, target: u32| -> Vec<(usize, usize, f32)> {
            let scale = f64::from(source) / f64::from(target);
            (0..target)
                .map(|i| {
                    let position = ((f64::from(i) + 0.5) * scale - 0.5).max(0.0);
                    let lower = (position.floor() as usize).min(source as usize - 1);
                    let upper = (lower + 1).min(source as usize - 1);
                    (lower, upper, (position - lower as f64) as f32)
                })
                .collect()
        };
        let xs = axis(self.width, width);
        let ys = axis(self.height, height);
        let stride = self.width as usize * 3;
        for (row, &(y0, y1, fy)) in ys.iter().enumerate() {
            let (top, bottom) = (&self.data[y0 * stride..][..stride], &self.data[y1 * stride..][..stride]);
            let out_row = &mut out.data[row * width as usize * 3..][..width as usize * 3];
            for (column, &(x0, x1, fx)) in xs.iter().enumerate() {
                for channel in 0..3 {
                    let a = f32::from(top[x0 * 3 + channel]);
                    let b = f32::from(top[x1 * 3 + channel]);
                    let c = f32::from(bottom[x0 * 3 + channel]);
                    let d = f32::from(bottom[x1 * 3 + channel]);
                    let upper = a + (b - a) * fx;
                    let lower = c + (d - c) * fx;
                    out_row[column * 3 + channel] = (upper + (lower - upper) * fy).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        out
    }

    /// A `width`×`height` image whose pixel (x, y) is this image sampled at
    /// `to_source(x, y)`: bicubic, with edge pixels repeated beyond the border,
    /// as `cv::warpPerspective(.., INTER_CUBIC, BORDER_REPLICATE)`.
    pub fn warped(&self, to_source: &Homography, width: u32, height: u32) -> RgbImage {
        let mut out = RgbImage::new(width, height);
        for y in 0..height {
            for x in 0..width {
                let source = to_source.apply(crate::geometry::Point::new(f64::from(x), f64::from(y)));
                let sample = self.bicubic(source.x, source.y);
                let at = (y as usize * width as usize + x as usize) * 3;
                out.data[at..at + 3].copy_from_slice(&sample);
            }
        }
        out
    }

    fn bicubic(&self, x: f64, y: f64) -> [u8; 3] {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
        let wx = cubic_weights(fx);
        let wy = cubic_weights(fy);
        let clamp = |value: f64, limit: u32| value.clamp(0.0, f64::from(limit - 1)) as u32;
        let mut result = [0u8; 3];
        for (channel, slot) in result.iter_mut().enumerate() {
            let mut sum = 0.0f32;
            for (j, weight_y) in wy.iter().enumerate() {
                let sy = clamp(y0 + j as f64 - 1.0, self.height);
                for (i, weight_x) in wx.iter().enumerate() {
                    let sx = clamp(x0 + i as f64 - 1.0, self.width);
                    sum += weight_x * weight_y * f32::from(self.pixel(sx, sy)[channel]);
                }
            }
            *slot = sum.round().clamp(0.0, 255.0) as u8;
        }
        result
    }

    /// Turned a quarter turn anticlockwise, as `cv::rotate(.., ROTATE_90_COUNTERCLOCKWISE)`.
    pub fn rotated_anticlockwise(&self) -> RgbImage {
        let mut out = RgbImage::new(self.height, self.width);
        for y in 0..self.height {
            for x in 0..self.width {
                let at = ((self.width - 1 - x) as usize * out.width as usize + y as usize) * 3;
                out.data[at..at + 3].copy_from_slice(&self.pixel(x, y));
            }
        }
        out
    }

    /// Luma (BT.601), one byte a pixel.
    pub fn luma(&self) -> Vec<u8> {
        self.data
            .chunks_exact(3)
            .map(|p| ((299 * u32::from(p[0]) + 587 * u32::from(p[1]) + 114 * u32::from(p[2]) + 500) / 1000) as u8)
            .collect()
    }
}

/// OpenCV's cubic convolution weights (a = −0.75) for the four taps around a
/// sample `t` past the second tap.
fn cubic_weights(t: f32) -> [f32; 4] {
    const A: f32 = -0.75;
    let w0 = ((A * (t + 1.0) - 5.0 * A) * (t + 1.0) + 8.0 * A) * (t + 1.0) - 4.0 * A;
    let w1 = ((A + 2.0) * t - (A + 3.0)) * t * t + 1.0;
    let w2 = ((A + 2.0) * (1.0 - t) - (A + 3.0)) * (1.0 - t) * (1.0 - t) + 1.0;
    [w0, w1, w2, 1.0 - w0 - w1 - w2]
}

/// How pixels become network input: `(value · scale − mean) / std` per
/// channel, channels in blue, green, red order: PaddleOCR reads images with
/// OpenCV, which stores them that way, and normalises them as stored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Normalization {
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub scale: f32,
}

impl Normalization {
    /// Write `image` into a planar (channels, rows, columns) tensor whose rows
    /// are `row_width` long; columns past the image stay as they are.
    pub fn write_planar(&self, image: &RgbImage, out: &mut [f32], row_width: usize) {
        let plane = image.height as usize * row_width;
        debug_assert!(out.len() >= plane * 3);
        for y in 0..image.height as usize {
            for x in 0..image.width as usize {
                let at = (y * image.width as usize + x) * 3;
                let target = y * row_width + x;
                // Blue, green, red.
                for (channel, source) in [2usize, 1, 0].into_iter().enumerate() {
                    let value = f32::from(image.data[at + source]) * self.scale;
                    out[channel * plane + target] = (value - self.mean[channel]) / self.std[channel];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Point, Quad};

    fn gradient(width: u32, height: u32) -> RgbImage {
        let mut image = RgbImage::new(width, height);
        for y in 0..height {
            for x in 0..width {
                let at = (y * width + x) as usize * 3;
                image.data[at] = (x * 10) as u8;
                image.data[at + 1] = (y * 10) as u8;
                image.data[at + 2] = 7;
            }
        }
        image
    }

    #[test]
    fn transparency_is_paper() {
        let image = RgbImage::from_rgba(&[0, 0, 0, 0, 0, 0, 0, 255, 200, 100, 0, 128], 3, 1).unwrap();
        // 200 · 128/255 + 255 · 127/255 = 227.4.
        assert_eq!(image.data, [255, 255, 255, 0, 0, 0, 227, 177, 127]);
    }

    #[test]
    fn resizing_to_the_same_size_changes_nothing() {
        let image = gradient(7, 5);
        assert_eq!(image.resized(7, 5), image);
    }

    #[test]
    fn halving_averages_neighbours() {
        let image = gradient(4, 2);
        let half = image.resized(2, 1);
        // Centres at 0.5 and 2.5 in the source: halfway between 0,10 and 20,30.
        assert_eq!(half.pixel(0, 0)[0], 5);
        assert_eq!(half.pixel(1, 0)[0], 25);
    }

    #[test]
    fn an_identity_warp_is_the_image() {
        let image = gradient(6, 4);
        let quad: Quad = [Point::new(0.0, 0.0), Point::new(6.0, 0.0), Point::new(6.0, 4.0), Point::new(0.0, 4.0)];
        let identity = Homography::between(&quad, &quad).unwrap();
        assert_eq!(image.warped(&identity, 6, 4), image);
    }

    #[test]
    fn quarter_turn_moves_the_top_right_to_the_top_left() {
        let image = gradient(3, 2);
        let turned = image.rotated_anticlockwise();
        assert_eq!((turned.width, turned.height), (2, 3));
        assert_eq!(turned.pixel(0, 0), image.pixel(2, 0));
        assert_eq!(turned.pixel(1, 2), image.pixel(0, 1));
    }

    #[test]
    fn normalization_is_planar_bgr() {
        let mut image = RgbImage::new(1, 1);
        image.data = vec![255, 0, 51];
        let normalization = Normalization {
            mean: [0.5; 3],
            std: [0.5; 3],
            scale: 1.0 / 255.0,
        };
        let mut out = vec![9.0; 6];
        normalization.write_planar(&image, &mut out, 2);
        let expected = [-0.6, 9.0, -1.0, 9.0, 1.0, 9.0];
        for (value, expected) in out.iter().zip(expected) {
            assert!((value - expected).abs() < 1e-5, "{out:?}");
        }
    }
}
