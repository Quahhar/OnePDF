//! Text recognition with PP-OCR's CTC networks: cutting each detected line
//! out of the page, batching lines for the network, and decoding its output:
//! keeping where along the line each character was read, which is what word
//! boxes are made from.

use serde::{Deserialize, Serialize};

use crate::detect::TextBox;
use crate::geometry::{Homography, Point, Quad};
use crate::image::{Normalization, RgbImage};
use crate::Error;

/// How a recognition network wants its lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecognitionSettings {
    /// Every line is scaled to this height.
    pub image_height: u32,
    /// A line narrower than this, once scaled, is padded to it.
    pub base_width: u32,
    /// No line is wider than this once scaled.
    pub max_width: u32,
}

/// PaddleOCR normalises recognition input to [−1, 1].
const NORMALIZATION: Normalization = Normalization {
    mean: [0.5; 3],
    std: [0.5; 3],
    scale: 1.0 / 255.0,
};

/// A line cut out of the page, upright.
#[derive(Debug, Clone)]
pub struct LineCrop {
    /// The line as the network reads it.
    pub image: RgbImage,
    /// Crop coordinates before any quarter turn → page-image coordinates.
    pub to_page: Homography,
    /// Whether `image` was turned a quarter turn to read a vertical line.
    pub turned: bool,
}

impl LineCrop {
    /// Width and height before any quarter turn.
    pub fn upright_size(&self) -> (u32, u32) {
        if self.turned {
            (self.image.height, self.image.width)
        } else {
            (self.image.width, self.image.height)
        }
    }

    /// A point in `image` coordinates, in page-image coordinates.
    pub fn page_point(&self, x: f64, y: f64) -> Point {
        let upright = if self.turned {
            // Turning anticlockwise sent (u, v) to (v, width − u).
            let (width, _) = self.upright_size();
            Point::new(f64::from(width) - y, x)
        } else {
            Point::new(x, y)
        };
        self.to_page.apply(upright)
    }
}

/// Cut `line` out of `page`, straightened: PaddleOCR's
/// `get_rotate_crop_image`. A line much taller than wide is read as vertical
/// text and turned a quarter turn anticlockwise.
pub fn crop(page: &RgbImage, line: &TextBox) -> Result<LineCrop, Error> {
    let quad = &line.quad;
    let width = quad[0].distance(quad[1]).max(quad[3].distance(quad[2])).floor().max(1.0);
    let height = quad[0].distance(quad[3]).max(quad[1].distance(quad[2])).floor().max(1.0);
    let target: Quad = [
        Point::new(0.0, 0.0),
        Point::new(width, 0.0),
        Point::new(width, height),
        Point::new(0.0, height),
    ];
    let to_page = Homography::between(&target, quad).ok_or_else(|| Error::new("a text box has no area"))?;
    let image = page.warped(&to_page, width as u32, height as u32);
    let turned = height / width >= 1.5;
    Ok(LineCrop {
        image: if turned { image.rotated_anticlockwise() } else { image },
        to_page,
        turned,
    })
}

/// Lines prepared for one network run.
pub struct RecognitionBatch {
    /// Shape `[lines.len(), 3, height, width]`.
    pub data: Vec<f32>,
    pub width: u32,
    pub height: u32,
    pub lines: Vec<BatchLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchLine {
    /// The line's index in the list batched.
    pub line: u32,
    /// How wide the line was scaled; the rest of the batch width is padding.
    pub scaled_width: u32,
}

/// The width a line is scaled to, and the width it occupies in a batch.
fn widths(crop: &RgbImage, settings: &RecognitionSettings) -> (u32, u32) {
    let height = f64::from(settings.image_height);
    let ratio = f64::from(crop.width) / f64::from(crop.height.max(1));
    let slot = ((height * (f64::from(settings.base_width) / height).max(ratio)) as u32).clamp(1, settings.max_width);
    let scaled = ((height * ratio).ceil() as u32).clamp(1, slot);
    (scaled, slot)
}

/// Group lines into network runs.
///
/// Lines are sorted by width first, as PaddleOCR does, so each batch is
/// padded as little as possible. A batch closes at `max_lines` lines or when
/// its tensor would pass `max_values` numbers: the cap that keeps one long
/// page from asking the runtime for more memory than a browser tab has.
pub fn batches(
    crops: &[&RgbImage],
    settings: &RecognitionSettings,
    max_lines: usize,
    max_values: usize,
) -> Vec<RecognitionBatch> {
    let mut order: Vec<(usize, u32, u32)> = crops
        .iter()
        .enumerate()
        .map(|(index, crop)| {
            let (scaled, slot) = widths(crop, settings);
            (index, scaled, slot)
        })
        .collect();
    // By width once scaled, the aspect ratio, as PaddleOCR sorts.
    order.sort_by_key(|&(index, scaled, _)| (scaled, index));

    let height = settings.image_height;
    let per_row = 3 * height as usize;
    let mut groups: Vec<Vec<(usize, u32, u32)>> = Vec::new();
    for entry in order {
        let fits = groups.last().is_some_and(|group| {
            // Slots grow with scaled widths, so the entry being added is the widest.
            group.len() < max_lines.max(1) && (group.len() + 1) * per_row * entry.2 as usize <= max_values
        });
        if fits {
            groups.last_mut().expect("checked").push(entry);
        } else {
            groups.push(vec![entry]);
        }
    }

    groups
        .into_iter()
        .map(|group| {
            let width = group.iter().map(|&(_, _, slot)| slot).max().unwrap_or(1);
            let plane = 3 * height as usize * width as usize;
            let mut data = vec![0.0f32; group.len() * plane];
            let mut lines = Vec::with_capacity(group.len());
            for (position, &(index, scaled, _)) in group.iter().enumerate() {
                let resized = crops[index].resized(scaled, height);
                NORMALIZATION.write_planar(&resized, &mut data[position * plane..][..plane], width as usize);
                lines.push(BatchLine {
                    line: index as u32,
                    scaled_width: scaled,
                });
            }
            RecognitionBatch {
                data,
                width,
                height,
                lines,
            }
        })
        .collect()
}

/// A character the network read, and where along the line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadCharacter {
    pub text: String,
    /// Left and right edge of the time steps it was read at, in pixels of
    /// the crop as read (after any quarter turn). CTC fires on a character's middle more than its edges, so
    /// these are where to look, not where the ink is.
    pub start: f64,
    pub end: f64,
    pub probability: f32,
}

/// What a network read on one line, characters in the order read: left to
/// right across the crop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub characters: Vec<ReadCharacter>,
    /// Mean probability of the characters read, PaddleOCR's line score.
    pub score: f32,
    /// Crop pixels one network step covers: how far a character's place
    /// can be from its ink.
    pub pixels_per_step: f64,
    /// The recognizer that read it.
    pub recognizer: String,
}

impl Reading {
    pub fn text(&self) -> String {
        self.characters.iter().map(|c| c.text.as_str()).collect()
    }
}

/// Where a line sat in the network run that read it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The batch's width, padding included.
    pub batch_width: u32,
    /// How wide the line was scaled within it.
    pub scaled_width: u32,
    /// How wide the line's crop is.
    pub crop_width: u32,
}

/// Greedy CTC decoding of one line: the likeliest class at each step, repeats
/// merged, blanks (class 0) dropped. `probabilities` is the line's
/// `steps`×`classes` slice of the network output; class `k` is
/// `dictionary[k − 1]`.
pub fn decode(
    probabilities: &[f32],
    steps: usize,
    classes: usize,
    dictionary: &[String],
    placement: Placement,
    recognizer: &str,
) -> Result<Reading, Error> {
    if probabilities.len() != steps * classes {
        return Err(Error::new(format!(
            "{} recognition values are not {steps} steps of {classes} classes",
            probabilities.len()
        )));
    }
    if classes != dictionary.len() + 1 {
        return Err(Error::new(format!(
            "the network has {classes} classes but its dictionary has {} characters (plus the blank)",
            dictionary.len()
        )));
    }
    // A step covers `batch_width / steps` input pixels; the line's own pixels
    // are the first `scaled_width` of them, stretched from `crop_width`.
    let Placement {
        batch_width,
        scaled_width,
        crop_width,
    } = placement;
    let pixels_per_step = f64::from(batch_width) / steps as f64 * f64::from(crop_width) / f64::from(scaled_width.max(1));

    let mut characters: Vec<ReadCharacter> = Vec::new();
    let mut previous = 0usize;
    for step in 0..steps {
        let row = &probabilities[step * classes..][..classes];
        let (best, probability) = row
            .iter()
            .copied()
            .enumerate()
            .fold((0usize, f32::NEG_INFINITY), |acc, (class, p)| if p > acc.1 { (class, p) } else { acc });
        let end = (step + 1) as f64 * pixels_per_step;
        if best != 0 && best == previous {
            if let Some(last) = characters.last_mut() {
                last.end = end;
            }
        } else if best != 0 {
            characters.push(ReadCharacter {
                text: dictionary[best - 1].clone(),
                start: step as f64 * pixels_per_step,
                end,
                probability,
            });
        }
        previous = best;
    }
    let crop_width = f64::from(crop_width);
    for character in &mut characters {
        character.start = character.start.min(crop_width);
        character.end = character.end.min(crop_width);
    }
    let score = if characters.is_empty() {
        0.0
    } else {
        characters.iter().map(|c| c.probability).sum::<f32>() / characters.len() as f32
    };
    Ok(Reading {
        characters,
        score,
        pixels_per_step,
        recognizer: recognizer.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> RecognitionSettings {
        RecognitionSettings {
            image_height: 48,
            base_width: 320,
            max_width: 3200,
        }
    }

    fn blank(width: u32, height: u32) -> RgbImage {
        RgbImage {
            width,
            height,
            data: vec![255; (width * height * 3) as usize],
        }
    }

    #[test]
    fn a_tilted_box_is_cropped_straight() {
        let mut page = blank(100, 100);
        // A dark 40×10 bar, drawn upright; the box around it is given tilted
        // by its corner order only, which must not matter.
        for y in 30..40 {
            for x in 20..60 {
                let at = (y * 100 + x) * 3;
                page.data[at..at + 3].copy_from_slice(&[0, 0, 0]);
            }
        }
        let line = TextBox {
            quad: [Point::new(20.0, 30.0), Point::new(60.0, 30.0), Point::new(60.0, 40.0), Point::new(20.0, 40.0)],
            score: 1.0,
        };
        let crop = crop(&page, &line).unwrap();
        assert_eq!((crop.image.width, crop.image.height), (40, 10));
        assert!(!crop.turned);
        assert!(crop.image.data.iter().all(|&v| v < 128), "the crop is all bar");
        let corner = crop.page_point(40.0, 10.0);
        assert!((corner.x - 60.0).abs() < 1e-6 && (corner.y - 40.0).abs() < 1e-6);
    }

    #[test]
    fn a_tall_box_is_read_turned() {
        let page = blank(50, 200);
        let line = TextBox {
            quad: [Point::new(10.0, 10.0), Point::new(30.0, 10.0), Point::new(30.0, 110.0), Point::new(10.0, 110.0)],
            score: 1.0,
        };
        let crop = crop(&page, &line).unwrap();
        assert!(crop.turned);
        assert_eq!((crop.image.width, crop.image.height), (100, 20));
        assert_eq!(crop.upright_size(), (20, 100));
        // The turned crop's top-left is the upright crop's top-right.
        let point = crop.page_point(0.0, 0.0);
        assert!((point.x - 30.0).abs() < 1e-6 && (point.y - 10.0).abs() < 1e-6, "{point:?}");
    }

    #[test]
    fn batches_pad_to_their_widest_line_and_respect_caps() {
        let crops = [blank(100, 48), blank(1000, 48), blank(400, 48), blank(50, 48)];
        let refs: Vec<&RgbImage> = crops.iter().collect();
        let batches = batches(&refs, &settings(), 2, usize::MAX);
        assert_eq!(batches.len(), 2);
        // 50 and 100 are padded to the 320 base; 400 and 1000 go together.
        assert_eq!(batches[0].width, 320);
        assert_eq!(batches[0].lines.iter().map(|l| l.line).collect::<Vec<_>>(), [3, 0]);
        assert_eq!(batches[0].lines[0].scaled_width, 50);
        assert_eq!(batches[1].width, 1000);
        assert_eq!(batches[1].data.len(), 2 * 3 * 48 * 1000);
        // Padding stays zero: mid-grey once normalised, as PaddleOCR pads.
        assert_eq!(batches[0].data[48 * 320 - 1], 0.0);

        // Room for two 400-wide lines: the two narrow ones fit together, each
        // wider one stands alone, and a line past the cap still gets a batch.
        let capped = super::batches(&refs, &settings(), 10, 2 * 3 * 48 * 400);
        assert_eq!(capped.iter().map(|b| b.lines.len()).collect::<Vec<_>>(), [2, 1, 1]);
    }

    #[test]
    fn ctc_merges_repeats_and_places_characters() {
        let dictionary: Vec<String> = ["a", "b", " "].iter().map(|s| s.to_string()).collect();
        // Steps: a a _ a b b _ " ": classes: blank, a, b, space.
        let classes_at = [1, 1, 0, 1, 2, 2, 0, 3];
        let mut probabilities = vec![0.0f32; classes_at.len() * 4];
        for (step, &class) in classes_at.iter().enumerate() {
            probabilities[step * 4 + class] = 0.8;
        }
        // 8 steps over a 160-wide batch → 20 input pixels a step; the line is
        // 80 of them, stretched from a 40-pixel crop → 10 crop pixels a step.
        let placement = Placement {
            batch_width: 160,
            scaled_width: 80,
            crop_width: 40,
        };
        let reading = decode(&probabilities, 8, 4, &dictionary, placement, "test").unwrap();
        assert_eq!(reading.text(), "aab ");
        let spans: Vec<(f64, f64)> = reading.characters.iter().map(|c| (c.start, c.end)).collect();
        assert_eq!(spans, [(0.0, 20.0), (30.0, 40.0), (40.0, 40.0), (40.0, 40.0)], "clamped to the crop");
        assert!((reading.score - 0.8).abs() < 1e-6);
    }

    #[test]
    fn a_dictionary_that_does_not_fit_is_refused() {
        let placement = Placement {
            batch_width: 10,
            scaled_width: 10,
            crop_width: 10,
        };
        assert!(decode(&[0.0; 6], 2, 3, &["a".to_string()], placement, "t").is_err());
    }
}
