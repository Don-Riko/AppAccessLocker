//! Detección de manos y gestos con los dedos.
//!
//! Pipeline de MediaPipe con los modelos ONNX de opencv_zoo (Apache 2.0):
//! 1. detector de palma (entrada 192x192, 2016 anclas SSD) que da la caja y 7 puntos;
//! 2. recorte rotado para dejar la mano vertical y regresor de 21 puntos (224x224).
//!
//! La inferencia es con `tract-onnx`, como el resto de la visión. Solo se atiende
//! una mano: la de mayor confianza. El pulgar no se evalúa (con puntos monoculares su
//! estado es ambiguo); los gestos se definen con los cuatro dedos largos.

use super::{sample_bilinear, VisionError};
use crate::config::settings::HAND_MODELS;
use image::RgbImage;
use std::path::Path;
use std::sync::Arc;
use tract_onnx::prelude::*;

type Model = Arc<TypedRunnableModel>;

const PALM_SIZE: usize = 192;
const POSE_SIZE: usize = 224;
/// Confianza mínima del detector de palma (tras la sigmoide).
const PALM_SCORE_MIN: f32 = 0.6;
/// Confianza mínima de que lo recortado es realmente una mano.
const HAND_CONF_MIN: f32 = 0.8;
/// Desplazamiento del centro del recorte hacia los dedos, relativo al alto de la palma.
const ROI_SHIFT_Y: f32 = -0.4;
/// Lado del recorte respecto al mayor lado de la caja de la palma.
const ROI_ENLARGE: f32 = 3.0;

/// Un dedo largo está extendido si la punta queda al menos este múltiplo más lejos
/// de la muñeca que su articulación media (PIP). Plegado, la punta vuelve hacia la palma.
const FINGER_EXTENDED_RATIO: f32 = 1.25;

/// Las 2016 anclas SSD del detector de palma: 24x24 celdas con 2 anclas y
/// 12x12 con 6, centradas en cada celda (comprobadas contra la tabla de referencia).
fn palm_anchors() -> Vec<[f32; 2]> {
    let mut anchors = Vec::with_capacity(2016);
    for (cells, per_cell) in [(24usize, 2usize), (12, 6)] {
        for y in 0..cells {
            for x in 0..cells {
                for _ in 0..per_cell {
                    anchors.push([(x as f32 + 0.5) / cells as f32, (y as f32 + 0.5) / cells as f32]);
                }
            }
        }
    }
    anchors
}

/// Gestos que se piden en el candado de confirmación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandGesture {
    /// Cuatro dedos largos extendidos.
    OpenPalm,
    /// Ningún dedo largo extendido.
    Fist,
    /// Solo el índice.
    One,
    /// Índice y corazón.
    Two,
    /// Índice, corazón y anular.
    Three,
}

impl HandGesture {
    pub const ALL: [HandGesture; 5] = [
        HandGesture::OpenPalm,
        HandGesture::Fist,
        HandGesture::One,
        HandGesture::Two,
        HandGesture::Three,
    ];

    pub fn instruction(self) -> &'static str {
        match self {
            HandGesture::OpenPalm => "Muestra la palma abierta, con los dedos extendidos",
            HandGesture::Fist => "Cierra la mano en un puño",
            HandGesture::One => "Muestra solo el dedo índice",
            HandGesture::Two => "Muestra dos dedos: índice y corazón",
            HandGesture::Three => "Muestra tres dedos: índice, corazón y anular",
        }
    }
}

/// Estado de los cuatro dedos largos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingers {
    pub index: bool,
    pub middle: bool,
    pub ring: bool,
    pub pinky: bool,
}

impl Fingers {
    pub fn matches(self, gesture: HandGesture) -> bool {
        let Fingers { index, middle, ring, pinky } = self;
        match gesture {
            HandGesture::OpenPalm => index && middle && ring && pinky,
            HandGesture::Fist => !(index || middle || ring || pinky),
            HandGesture::One => index && !middle && !ring && !pinky,
            HandGesture::Two => index && middle && !ring && !pinky,
            HandGesture::Three => index && middle && ring && !pinky,
        }
    }
}

/// Mano detectada: 21 puntos (x, y en píxeles de la imagen; z relativa a la muñeca,
/// en la misma escala).
#[derive(Debug, Clone)]
pub struct HandPose {
    pub landmarks: [[f32; 3]; 21],
    pub confidence: f32,
}

impl HandPose {
    fn dist(&self, a: usize, b: usize) -> f32 {
        let (p, q) = (self.landmarks[a], self.landmarks[b]);
        ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
    }

    /// Para cada dedo largo (índice, corazón, anular, meñique): distancia muñeca-punta
    /// dividida por muñeca-PIP. Por encima de ~1,25 el dedo está extendido.
    pub fn extension_ratios(&self) -> [f32; 4] {
        // (PIP, punta) de cada dedo en la numeración de MediaPipe.
        const FINGERS: [(usize, usize); 4] = [(6, 8), (10, 12), (14, 16), (18, 20)];
        FINGERS.map(|(pip, tip)| self.dist(0, tip) / self.dist(0, pip).max(1e-3))
    }

    pub fn fingers(&self) -> Fingers {
        let [index, middle, ring, pinky] = self.extension_ratios().map(|r| r > FINGER_EXTENDED_RATIO);
        Fingers { index, middle, ring, pinky }
    }
}

/// Palma detectada: sus 7 puntos clave en píxeles de la imagen original.
struct Palm {
    kps: [[f32; 2]; 7],
}

pub struct HandEngine {
    palm: Model,
    pose: Model,
    anchors: Vec<[f32; 2]>,
}

impl HandEngine {
    /// Carga y optimiza los dos modelos desde `models_dir`.
    pub fn load(models_dir: &Path) -> Result<Self, VisionError> {
        let paths = HAND_MODELS.map(|f| models_dir.join(f));
        if paths.iter().any(|p| !p.exists()) {
            return Err(VisionError::ModelsMissing(models_dir.display().to_string()));
        }
        let build = |path: &Path, size: usize| -> Result<Model, VisionError> {
            tract_onnx::onnx()
                .model_for_path(path)
                .and_then(|m| m.with_input_fact(0, f32::fact([1, size, size, 3]).into()))
                .and_then(|m| m.into_optimized())
                .and_then(|m| m.into_runnable())
                .map_err(|e| VisionError::Model(e.to_string()))
        };
        Ok(Self { palm: build(&paths[0], PALM_SIZE)?, pose: build(&paths[1], POSE_SIZE)?, anchors: palm_anchors() })
    }

    /// Detecta la mano más clara de la imagen y sus 21 puntos.
    pub fn detect(&self, img: &RgbImage) -> Result<Option<HandPose>, VisionError> {
        match self.detect_palm(img)? {
            Some(palm) => self.estimate(img, &palm),
            None => Ok(None),
        }
    }

    fn detect_palm(&self, img: &RgbImage) -> Result<Option<Palm>, VisionError> {
        let (w, h) = (img.width() as f32, img.height() as f32);
        // Letterbox a 192x192 conservando la proporción.
        let ratio = PALM_SIZE as f32 / w.max(h);
        let (nw, nh) = ((w * ratio).round() as u32, (h * ratio).round() as u32);
        let small = image::imageops::resize(img, nw, nh, image::imageops::FilterType::Triangle);
        let (pad_x, pad_y) = ((PALM_SIZE as u32 - nw) / 2, (PALM_SIZE as u32 - nh) / 2);
        let mut input = tract_ndarray::Array4::<f32>::zeros((1, PALM_SIZE, PALM_SIZE, 3));
        for (x, y, p) in small.enumerate_pixels() {
            for c in 0..3 {
                input[[0, (y + pad_y) as usize, (x + pad_x) as usize, c]] = p[c] as f32 / 255.0;
            }
        }
        let outs = self
            .palm
            .run(tvec!(input.into_tensor().into()))
            .map_err(|e| VisionError::Inference(e.to_string()))?;

        // Dos salidas: desplazamientos [1,N,18] (caja + 7 puntos) y logits [1,N,1].
        let mut deltas = None;
        let mut scores = None;
        for o in outs.iter() {
            match o.shape() {
                [1, _, 18] => deltas = Some(o),
                [1, _, 1] => scores = Some(o),
                _ => {}
            }
        }
        let (Some(deltas), Some(scores)) = (deltas, scores) else {
            return Err(VisionError::Inference("salidas inesperadas del detector de palma".into()));
        };
        let deltas = deltas.to_plain_array_view::<f32>().map_err(|e| VisionError::Inference(e.to_string()))?;
        let scores = scores.to_plain_array_view::<f32>().map_err(|e| VisionError::Inference(e.to_string()))?;

        let mut best: Option<(usize, f32)> = None;
        for i in 0..self.anchors.len().min(scores.shape()[1]) {
            let s = 1.0 / (1.0 + (-scores[[0, i, 0]]).exp());
            if s >= PALM_SCORE_MIN && best.map_or(true, |(_, bs)| s > bs) {
                best = Some((i, s));
            }
        }
        let Some((i, _)) = best else { return Ok(None) };

        let [ax, ay] = self.anchors[i];
        let mut kps = [[0f32; 2]; 7];
        for (k, kp) in kps.iter_mut().enumerate() {
            // Normalizado sobre el cuadrado de 192 con relleno -> píxeles de la imagen original.
            let nx = deltas[[0, i, 4 + 2 * k]] / PALM_SIZE as f32 + ax;
            let ny = deltas[[0, i, 5 + 2 * k]] / PALM_SIZE as f32 + ay;
            *kp = [(nx * PALM_SIZE as f32 - pad_x as f32) / ratio, (ny * PALM_SIZE as f32 - pad_y as f32) / ratio];
        }
        Ok(Some(Palm { kps }))
    }

    /// Recorta la mano girada para que quede vertical y obtiene sus 21 puntos.
    fn estimate(&self, img: &RgbImage, palm: &Palm) -> Result<Option<HandPose>, VisionError> {
        // Giro que lleva el vector muñeca -> base del dedo corazón hacia arriba.
        let (wrist, middle) = (palm.kps[0], palm.kps[2]);
        let alpha = -std::f32::consts::FRAC_PI_2 - (middle[1] - wrist[1]).atan2(middle[0] - wrist[0]);
        let (sa, ca) = alpha.sin_cos();

        // Puntos de la palma en el marco "mano vertical", con origen en la muñeca.
        let upright: Vec<[f32; 2]> = palm
            .kps
            .iter()
            .map(|p| {
                let (x, y) = (p[0] - wrist[0], p[1] - wrist[1]);
                [x * ca - y * sa, x * sa + y * ca]
            })
            .collect();
        let (min_x, max_x) = upright.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        let (min_y, max_y) = upright.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
        let (bw, bh) = (max_x - min_x, max_y - min_y);
        let side = (ROI_ENLARGE * bw.max(bh)).max(16.0);
        let (cx, cy) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0 + ROI_SHIFT_Y * bh);

        // Marco vertical -> píxeles de la imagen original.
        let to_src = |ux: f32, uy: f32| [wrist[0] + ux * ca + uy * sa, wrist[1] - ux * sa + uy * ca];

        let n = POSE_SIZE;
        let mut input = tract_ndarray::Array4::<f32>::zeros((1, n, n, 3));
        for v in 0..n {
            for u in 0..n {
                let lx = ((u as f32 + 0.5) / n as f32 - 0.5) * side;
                let ly = ((v as f32 + 0.5) / n as f32 - 0.5) * side;
                let [sx, sy] = to_src(cx + lx, cy + ly);
                let px = sample_bilinear(img, sx, sy);
                for c in 0..3 {
                    input[[0, v, u, c]] = px[c] as f32 / 255.0;
                }
            }
        }
        let outs = self
            .pose
            .run(tvec!(input.into_tensor().into()))
            .map_err(|e| VisionError::Inference(e.to_string()))?;

        // Orden de salidas: puntos [1,63], confianza [1,1], lateralidad [1,1], puntos 3D [1,63].
        let conf = outs[1].to_plain_array_view::<f32>().map_err(|e| VisionError::Inference(e.to_string()))?[[0, 0]];
        if conf < HAND_CONF_MIN {
            return Ok(None);
        }
        let raw = outs[0].to_plain_array_view::<f32>().map_err(|e| VisionError::Inference(e.to_string()))?;
        let scale = side / n as f32;
        let mut landmarks = [[0f32; 3]; 21];
        for (i, lm) in landmarks.iter_mut().enumerate() {
            let (px, py, pz) = (raw[[0, 3 * i]], raw[[0, 3 * i + 1]], raw[[0, 3 * i + 2]]);
            let [sx, sy] = to_src(cx + (px - n as f32 / 2.0) * scale, cy + (py - n as f32 / 2.0) * scale);
            *lm = [sx, sy, pz * scale];
        }
        Ok(Some(HandPose { landmarks, confidence: conf }))
    }
}
