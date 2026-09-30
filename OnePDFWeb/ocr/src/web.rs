//! The pipeline as JavaScript drives it.
//!
//! An [`OcrPage`] holds one page's pixels and everything learned about them,
//! so the page crosses into the module once; between its steps the caller runs
//! the networks and hands their output back.

use std::collections::HashMap;

use js_sys::{Float32Array, Object, Reflect};
use wasm_bindgen::prelude::*;

use crate::detect::{self, DetectionSettings, TextBox};
use crate::image::RgbImage;
use crate::layout::{self, LineInput};
use crate::recognize::{self, BatchLine, LineCrop, Placement, Reading, RecognitionSettings};

#[wasm_bindgen(start)]
fn start() {
    console_error_panic_hook::set_once();
}

fn error(error: impl std::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}

fn settings<T: serde::de::DeserializeOwned>(value: JsValue, what: &str) -> Result<T, JsError> {
    serde_wasm_bindgen::from_value(value).map_err(|e| JsError::new(&format!("{what}: {e}")))
}

fn set(object: &Object, key: &str, value: &JsValue) {
    // Setting a property on a fresh plain object cannot fail.
    let _ = Reflect::set(object, &key.into(), value);
}

/// A recognition network's identity and character set.
#[wasm_bindgen]
pub struct Recognizer {
    id: String,
    dictionary: Vec<String>,
    language: Option<String>,
}

#[wasm_bindgen]
impl Recognizer {
    /// `dictionary[k]` is class `k + 1`; class 0 is the CTC blank.
    /// `language` is reported on every word it reads, for a network that
    /// reads one language only.
    #[wasm_bindgen(constructor)]
    pub fn new(id: String, dictionary: Vec<String>, language: Option<String>) -> Recognizer {
        Recognizer { id, dictionary, language }
    }

    /// How many of its characters belong to each script, by ISO 15924 code:
    /// `{ Latn: 550, Hani: 15908, … }`.
    pub fn scripts(&self) -> Result<JsValue, JsError> {
        let serializer = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
        serde::Serialize::serialize(&crate::scripts::coverage(&self.dictionary), &serializer).map_err(error)
    }
}

/// One page going through recognition.
#[wasm_bindgen]
pub struct OcrPage {
    page_index: u32,
    image: RgbImage,
    boxes: Vec<TextBox>,
    crops: Vec<LineCrop>,
    readings: Vec<Option<Reading>>,
    /// Recognizer id → the language it reports, for each recognizer that has read.
    languages: HashMap<String, Option<String>>,
}

#[wasm_bindgen]
impl OcrPage {
    /// `rgba` is the page drawn at the size recognition reads it,
    /// `width`×`height`, four bytes a pixel.
    #[wasm_bindgen(constructor)]
    pub fn new(page_index: u32, rgba: &[u8], width: u32, height: u32) -> Result<OcrPage, JsError> {
        Ok(OcrPage {
            page_index,
            image: RgbImage::from_rgba(rgba, width, height).map_err(error)?,
            boxes: Vec::new(),
            crops: Vec::new(),
            readings: Vec::new(),
            languages: HashMap::new(),
        })
    }

    /// The detection network's input: `{ data: Float32Array, width, height }`,
    /// `data` shaped `[1, 3, height, width]`.
    #[wasm_bindgen(js_name = detectionInput)]
    pub fn detection_input(&self, settings: JsValue) -> Result<JsValue, JsError> {
        let settings: DetectionSettings = self::settings(settings, "detection settings")?;
        let input = detect::prepare(&self.image, &settings);
        let out = Object::new();
        set(&out, "data", &Float32Array::from(input.data.as_slice()).into());
        set(&out, "width", &input.width.into());
        set(&out, "height", &input.height.into());
        Ok(out.into())
    }

    /// Read the detection network's output: `map` shaped
    /// `[1, 1, map_height, map_width]`, and cut out every line found.
    /// Returns how many lines there are.
    #[wasm_bindgen(js_name = readDetection)]
    pub fn read_detection(&mut self, map: &[f32], map_width: u32, map_height: u32, settings: JsValue) -> Result<u32, JsError> {
        let settings: DetectionSettings = self::settings(settings, "detection settings")?;
        let boxes = detect::text_boxes(map, map_width, map_height, self.image.width, self.image.height, &settings)
            .map_err(error)?;
        let mut crops = Vec::with_capacity(boxes.len());
        let mut kept = Vec::with_capacity(boxes.len());
        for text_box in boxes {
            // A box too thin to hold a pixel has nothing to read.
            if let Ok(crop) = recognize::crop(&self.image, &text_box) {
                crops.push(crop);
                kept.push(text_box);
            }
        }
        self.readings = vec![None; kept.len()];
        self.boxes = kept;
        self.crops = crops;
        Ok(self.boxes.len() as u32)
    }

    /// Recognition input for `lines` (every line when absent), in batches:
    /// `[{ data: Float32Array, width, height, lines: [{ line, scaledWidth }] }]`,
    /// each `data` shaped `[lines.length, 3, height, width]`. A batch holds at
    /// most `max_lines` lines and `max_values` numbers.
    #[wasm_bindgen(js_name = recognitionBatches)]
    pub fn recognition_batches(
        &self,
        lines: Option<Vec<u32>>,
        settings: JsValue,
        max_lines: u32,
        max_values: f64,
    ) -> Result<js_sys::Array, JsError> {
        let settings: RecognitionSettings = self::settings(settings, "recognition settings")?;
        let chosen: Vec<u32> = match lines {
            Some(lines) => lines,
            None => (0..self.crops.len() as u32).collect(),
        };
        let mut images = Vec::with_capacity(chosen.len());
        for &line in &chosen {
            let crop = self
                .crops
                .get(line as usize)
                .ok_or_else(|| JsError::new(&format!("there is no line {line}")))?;
            images.push(&crop.image);
        }
        let batches = recognize::batches(&images, &settings, max_lines as usize, max_values.max(0.0) as usize);
        let out = js_sys::Array::new();
        for batch in batches {
            let object = Object::new();
            set(&object, "data", &Float32Array::from(batch.data.as_slice()).into());
            set(&object, "width", &batch.width.into());
            set(&object, "height", &batch.height.into());
            let members: Vec<BatchLine> = batch
                .lines
                .iter()
                .map(|member| BatchLine {
                    line: chosen[member.line as usize],
                    scaled_width: member.scaled_width,
                })
                .collect();
            set(&object, "lines", &serde_wasm_bindgen::to_value(&members).map_err(error)?);
            out.push(&object);
        }
        Ok(out)
    }

    /// Read one batch's output: `output` shaped `[lines.length, steps,
    /// classes]`, with `recognizer`. A line already read keeps whichever
    /// reading scores higher.
    #[wasm_bindgen(js_name = readRecognition)]
    pub fn read_recognition(
        &mut self,
        recognizer: &Recognizer,
        output: &[f32],
        steps: u32,
        classes: u32,
        batch_width: u32,
        lines: JsValue,
    ) -> Result<(), JsError> {
        let lines: Vec<BatchLine> = self::settings(lines, "batch lines")?;
        let (steps, classes) = (steps as usize, classes as usize);
        let stride = steps * classes;
        if output.len() != lines.len() * stride {
            return Err(JsError::new(&format!(
                "{} values are not {} lines of {steps}×{classes}",
                output.len(),
                lines.len()
            )));
        }
        for (position, member) in lines.iter().enumerate() {
            let index = member.line as usize;
            let crop = self
                .crops
                .get(index)
                .ok_or_else(|| JsError::new(&format!("there is no line {}", member.line)))?;
            let placement = Placement {
                batch_width,
                scaled_width: member.scaled_width,
                crop_width: crop.image.width,
            };
            let reading = recognize::decode(
                &output[position * stride..][..stride],
                steps,
                classes,
                &recognizer.dictionary,
                placement,
                &recognizer.id,
            )
            .map_err(error)?;
            let better = self.readings[index].as_ref().is_none_or(|current| reading.score > current.score);
            if better {
                self.readings[index] = Some(reading);
            }
        }
        self.languages
            .entry(recognizer.id.clone())
            .or_insert_with(|| recognizer.language.clone());
        Ok(())
    }

    /// Each line's reading score so far; `NaN` for a line not yet read.
    #[wasm_bindgen(js_name = lineScores)]
    pub fn line_scores(&self) -> Vec<f32> {
        self.readings
            .iter()
            .map(|reading| reading.as_ref().map_or(f32::NAN, |reading| reading.score))
            .collect()
    }

    /// Each line's text so far; empty for a line not yet read.
    #[wasm_bindgen(js_name = lineTexts)]
    pub fn line_texts(&self) -> Vec<String> {
        self.readings
            .iter()
            .map(|reading| reading.as_ref().map(Reading::text).unwrap_or_default())
            .collect()
    }

    /// The page as the engine's `applyPdfOcr` takes it. `engine` names the
    /// networks that read it; the page's script is the ISO 15924 code most of
    /// the characters read belong to.
    pub fn result(&self, engine: String) -> Result<JsValue, JsError> {
        let mut inputs = Vec::new();
        let mut read = Vec::new();
        for (crop, reading) in self.crops.iter().zip(&self.readings) {
            let Some(reading) = reading else { continue };
            let language = self.languages.get(&reading.recognizer).cloned().flatten();
            read.extend(reading.characters.iter().map(|c| c.text.clone()));
            inputs.push(LineInput { crop, reading, language });
        }
        let script = crate::scripts::coverage(&read)
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0)))
            .map(|(script, _)| script.to_string());
        let page = layout::page(self.page_index, self.image.width, self.image.height, engine, script, &inputs);
        let serializer = serde_wasm_bindgen::Serializer::new().serialize_missing_as_null(true);
        serde::Serialize::serialize(&page, &serializer).map_err(error)
    }
}
