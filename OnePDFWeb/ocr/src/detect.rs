//! Text detection with PP-OCR's DB networks: preparing a page for the
//! network, and reading text boxes out of the probability map it returns.
//!
//! This follows PaddleOCR's `DetResizeForTest` and `DBPostProcess` step for
//! step; where it departs, it says why.

use serde::{Deserialize, Serialize};

use crate::geometry::{convex_hull, order_quad, Quad, RotatedRect};
use crate::image::{Normalization, RgbImage};
use crate::Error;

/// Which side `limit_side_len` bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LimitType {
    /// The shorter side is brought up to at least the limit.
    Min,
    /// The longer side is brought down to at most the limit.
    Max,
}

/// How a page is prepared for a detection network and how its output is read.
/// The values come from the model's own `inference.yml`, with the pipeline's
/// sizing where the model leaves it open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectionSettings {
    pub limit_side_len: u32,
    pub limit_type: LimitType,
    /// No side of the network input is longer than this.
    pub max_side_limit: u32,
    /// Probability above which a map pixel counts as text.
    pub thresh: f32,
    /// Mean probability inside a box for the box to be kept.
    pub box_thresh: f32,
    /// How far a box grows back out: the network is trained to mark a shrunk
    /// core of each line, and this undoes the shrink.
    pub unclip_ratio: f64,
    /// At most this many regions are examined on one page.
    pub max_candidates: usize,
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub scale: f32,
}

/// A detection network's input: one planar BGR image.
pub struct DetectionInput {
    /// Shape `[1, 3, height, width]`.
    pub data: Vec<f32>,
    pub width: u32,
    pub height: u32,
}

/// A line of text found on the page, in page-image pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextBox {
    pub quad: Quad,
    /// Mean text probability inside the box.
    pub score: f32,
}

/// The network's input stride: DB downsamples five times.
const STRIDE: f64 = 32.0;

/// Regions whose shorter side is under this many map pixels are noise:
/// PaddleOCR's `min_size`. A kept box must also clear it by two pixels once
/// grown, as there.
const MIN_BOX_SIDE: f64 = 3.0;

/// The network input size for a `width`×`height` page, exactly as
/// PaddleOCR's `DetResizeForTest` works it out.
pub fn input_size(width: u32, height: u32, settings: &DetectionSettings) -> (u32, u32) {
    let (w, h) = (f64::from(width), f64::from(height));
    let limit = f64::from(settings.limit_side_len.max(STRIDE as u32));
    let max_side = f64::from(settings.max_side_limit.max(STRIDE as u32));
    let scale = match settings.limit_type {
        LimitType::Max if w.max(h) > limit => limit / w.max(h),
        LimitType::Min if w.min(h) < limit => limit / w.min(h).max(1.0),
        _ => 1.0,
    };
    let snap = |value: f64| ((value / STRIDE).round() * STRIDE).max(STRIDE);
    let (mut dw, mut dh) = (snap(w * scale), snap(h * scale));
    if dw.max(dh) > max_side {
        let shrink = max_side / dw.max(dh);
        dw = (dw * shrink).floor().max(STRIDE);
        dh = (dh * shrink).floor().max(STRIDE);
    }
    let dw = snap(dw.clamp(STRIDE, max_side));
    let dh = snap(dh.clamp(STRIDE, max_side));
    (dw as u32, dh as u32)
}

pub fn prepare(image: &RgbImage, settings: &DetectionSettings) -> DetectionInput {
    let (width, height) = input_size(image.width, image.height, settings);
    let resized = image.resized(width, height);
    let mut data = vec![0.0; 3 * width as usize * height as usize];
    Normalization {
        mean: settings.mean,
        std: settings.std,
        scale: settings.scale,
    }
    .write_planar(&resized, &mut data, width as usize);
    DetectionInput { data, width, height }
}

/// The text lines in a detection map, in page-image pixels, top to bottom.
///
/// `map` is the network's `[1, 1, map_height, map_width]` output, the same
/// size as its input; `image_width`×`image_height` is the page it was
/// prepared from.
pub fn text_boxes(
    map: &[f32],
    map_width: u32,
    map_height: u32,
    image_width: u32,
    image_height: u32,
    settings: &DetectionSettings,
) -> Result<Vec<TextBox>, Error> {
    let (mw, mh) = (map_width as usize, map_height as usize);
    if mw == 0 || mh == 0 || map.len() != mw * mh {
        return Err(Error::new(format!(
            "a detection map of {} values is not {map_width}×{map_height}",
            map.len()
        )));
    }
    let text: Vec<bool> = map.iter().map(|&p| p > settings.thresh).collect();
    let mut seen = vec![false; text.len()];
    let mut boxes = Vec::new();
    let mut candidates = 0usize;
    let mut stack = Vec::new();
    let mut boundary = Vec::new();

    for start in 0..text.len() {
        if !text[start] || seen[start] {
            continue;
        }
        if candidates == settings.max_candidates {
            break;
        }
        candidates += 1;

        // One 8-connected region, keeping the pixels on its edge.
        boundary.clear();
        stack.push(start);
        seen[start] = true;
        while let Some(at) = stack.pop() {
            let (x, y) = (at % mw, at / mw);
            let mut edge = false;
            for (dx, dy) in NEIGHBOURS {
                let (nx, ny) = (x as isize + dx, y as isize + dy);
                if nx < 0 || ny < 0 || nx >= mw as isize || ny >= mh as isize {
                    edge |= dx == 0 || dy == 0;
                    continue;
                }
                let neighbour = ny as usize * mw + nx as usize;
                if !text[neighbour] {
                    edge |= dx == 0 || dy == 0;
                    continue;
                }
                if !seen[neighbour] {
                    seen[neighbour] = true;
                    stack.push(neighbour);
                }
            }
            if edge {
                boundary.push((x as i32, y as i32));
            }
        }

        let hull = convex_hull(&mut boundary);
        let Some(core) = RotatedRect::enclosing(&hull) else { continue };
        if core.shorter_side() < MIN_BOX_SIDE {
            continue;
        }
        let score = mean_inside(map, mw, mh, &core.corners());
        if score < settings.box_thresh {
            continue;
        }
        // PaddleOCR grows the core with a polygon offset (round joins) and
        // takes the smallest rectangle around the result. For a rectangle that
        // is the same rectangle `distance` larger on every side, so it is done
        // directly rather than through a polygon clipper.
        let perimeter = 2.0 * (core.width + core.height);
        if perimeter <= 0.0 {
            continue;
        }
        let distance = core.width * core.height * settings.unclip_ratio / perimeter;
        let grown = core.grown(distance);
        if grown.shorter_side() < MIN_BOX_SIDE + 2.0 {
            continue;
        }
        let (sx, sy) = (
            f64::from(image_width) / f64::from(map_width),
            f64::from(image_height) / f64::from(map_height),
        );
        let corners = grown.corners().map(|corner| {
            crate::geometry::Point::new(
                (corner.x * sx).clamp(0.0, f64::from(image_width)),
                (corner.y * sy).clamp(0.0, f64::from(image_height)),
            )
        });
        boxes.push(TextBox {
            quad: order_quad(corners),
            score,
        });
    }

    boxes.sort_by(|a, b| a.quad[0].y.total_cmp(&b.quad[0].y).then(a.quad[0].x.total_cmp(&b.quad[0].x)));
    Ok(boxes)
}

const NEIGHBOURS: [(isize, isize); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];

/// Mean probability over the map pixels inside `quad`, edge pixels included:
/// PaddleOCR's `box_score_fast`.
fn mean_inside(map: &[f32], width: usize, height: usize, quad: &[crate::geometry::Point; 4]) -> f32 {
    let rect = crate::geometry::Rect::around(quad);
    let x0 = rect.left.floor().clamp(0.0, (width - 1) as f64) as usize;
    let x1 = rect.right.ceil().clamp(0.0, (width - 1) as f64) as usize;
    let y0 = rect.top.floor().clamp(0.0, (height - 1) as f64) as usize;
    let y1 = rect.bottom.ceil().clamp(0.0, (height - 1) as f64) as usize;
    let edges: Vec<(crate::geometry::Point, f64, f64, f64)> = (0..4)
        .map(|i| {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            let length = a.distance(b).max(f64::EPSILON);
            (a, b.x - a.x, b.y - a.y, length)
        })
        .collect();
    // The corners wind one way or the other; a pixel is inside when it is on
    // the inner side of every edge, allowing half a pixel for the edge itself.
    let winding = {
        let (a, b, c) = (quad[0], quad[1], quad[2]);
        ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).signum()
    };
    let (mut sum, mut count) = (0.0f64, 0usize);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let inside = edges.iter().all(|&(a, dx, dy, length)| {
                let cross = dx * (y as f64 - a.y) - dy * (x as f64 - a.x);
                cross * winding / length >= -0.5
            });
            if inside {
                sum += f64::from(map[y * width + x]);
                count += 1;
            }
        }
    }
    if count == 0 {
        0.0
    } else {
        (sum / count as f64) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> DetectionSettings {
        DetectionSettings {
            limit_side_len: 64,
            limit_type: LimitType::Min,
            max_side_limit: 4000,
            thresh: 0.3,
            box_thresh: 0.6,
            unclip_ratio: 1.5,
            max_candidates: 1000,
            mean: [0.485, 0.456, 0.406],
            std: [0.229, 0.224, 0.225],
            scale: 1.0 / 255.0,
        }
    }

    #[test]
    fn sizes_snap_to_the_stride() {
        let s = settings();
        assert_eq!(input_size(1836, 2376, &s), (1824, 2368));
        assert_eq!(input_size(20, 10, &s), (128, 64), "the shorter side is raised to the limit");
        assert_eq!(input_size(9000, 3000, &s), (4000, 1344), "the longer side is capped");
        let max = DetectionSettings {
            limit_side_len: 960,
            limit_type: LimitType::Max,
            ..s
        };
        assert_eq!(input_size(1920, 1080, &max), (960, 544));
    }

    #[test]
    fn finds_two_lines_and_grows_them() {
        let (w, h) = (200usize, 100usize);
        let mut map = vec![0.0f32; w * h];
        for (top, bottom, left, right) in [(20, 26, 30, 170), (60, 66, 50, 120)] {
            for y in top..bottom {
                for x in left..right {
                    map[y * w + x] = 0.9;
                }
            }
        }
        // A speck that must not become a line.
        map[90 * w + 5] = 0.99;

        // The page is twice the map's size.
        let boxes = text_boxes(&map, w as u32, h as u32, 400, 200, &settings()).unwrap();
        assert_eq!(boxes.len(), 2, "{boxes:?}");
        let first = crate::geometry::Rect::around(&boxes[0].quad);
        // Core 139×5 (pixel centres), grown by 139·5·1.5 / 288 ≈ 3.6 a side.
        assert!((first.left - 2.0 * (30.0 - 3.62)).abs() < 0.5, "{first:?}");
        assert!((first.top - 2.0 * (20.0 - 3.62)).abs() < 0.5, "{first:?}");
        assert!((first.right - 2.0 * (169.0 + 3.62)).abs() < 0.5, "{first:?}");
        assert!((boxes[0].score - 0.9).abs() < 1e-4);
        assert!(boxes[1].quad[0].y > boxes[0].quad[0].y, "top to bottom");
    }

    #[test]
    fn faint_regions_are_dropped() {
        let (w, h) = (100usize, 40usize);
        let mut map = vec![0.0f32; w * h];
        for y in 10..20 {
            for x in 10..90 {
                map[y * w + x] = 0.4;
            }
        }
        assert!(text_boxes(&map, w as u32, h as u32, 100, 40, &settings()).unwrap().is_empty());
    }

    #[test]
    fn a_map_of_the_wrong_size_is_refused() {
        assert!(text_boxes(&[0.0; 5], 2, 2, 2, 2, &settings()).is_err());
    }
}
