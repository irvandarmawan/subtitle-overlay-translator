//! Backend OCR **RapidOCR** berbasis ONNX Runtime.
//!
//! Modul ini mengimplementasikan [`RapidOcrEngine`], yaitu backend OCR asli yang
//! menjalankan model rekognisi teks PP-OCRv4 (PaddleOCR) melalui ONNX Runtime
//! (`ort`). Seluruh proses berjalan offline di perangkat.
//!
//! # Tata letak model
//!
//! Mesin ini mencari model rekognisi dan file kamus pada dua lokasi yang
//! mungkin (dicoba berurutan):
//!
//! | Berkas                  | Lokasi utama                     | Fallback                  |
//! |-------------------------|----------------------------------|---------------------------|
//! | Model ONNX rekognisi    | `model_dir/rec/ch_PP-OCRv4_rec.onnx` | `model_dir/rec.onnx`  |
//! | Kamus karakter          | `model_dir/rec/ppocr_keys_v1.txt`    | `model_dir/ppocr_keys_v1.txt` |
//!
//! File kamus `ppocr_keys_v1.txt` berisi sekitar **6624 karakter** (CJK, Latin,
//! digit, dan simbol). Baris ke-*i* pada file tersebut adalah karakter dengan
//! indeks *i* pada output model; indeks `0` disisipkan sebagai *blank* CTC.
//!
//! Tautan unduhan:
//! - Model PP-OCRv4 recognition: <https://github.com/PaddlePaddle/PaddleOCR>
//! - Kamus `ppocr_keys_v1.txt`:
//!   <https://github.com/PaddlePaddle/PaddleOCR/blob/main/ppocr/utils/ppocr_keys_v1.txt>
//!
//! # Catatan implementasi
//!
//! Implementasi ini **melewatkan model deteksi** (`det`) milik PP-OCR. Deteksi
//! garis teks dilakukan dengan *horizontal projection* sederhana, karena pada
//! aplikasi ini region subtitle sudah dipotong ke area 15% bagian bawah layar.
//! Pendekatan ini murah secara komputasi dan cukup akurat untuk teks subtitle
//! yang tersusun horizontal. Model deteksi DB (Differentiable Binarization)
//! dapat ditambahkan kemudian bila dibutuhkan.
//!
//! # Contoh
//!
//! ```no_run
//! # use core_engine::ocr::RapidOcrEngine;
//! # use core_engine::OcrEngine;
//! # fn main() -> Result<(), core_engine::EngineError> {
//! let mut ocr = RapidOcrEngine::new("/path/ke/model")?;
//! // `pixels` adalah buffer RGBA (4 byte per pixel, row-major).
//! let hasil = ocr.recognize(&[], 0, 0)?; // ganti dengan buffer frame nyata
//! # let _ = hasil;
//! # Ok(())
//! # }
//! ```

use std::path::{Path, PathBuf};

use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;

use crate::ocr::OcrEngine;
use crate::types::{EngineError, OcrResult};

/// Tinggi target input model rekognisi PP-OCRv4.
const REC_TARGET_HEIGHT: usize = 48;

/// Lebar minimum input model rekognisi (pixel).
const REC_MIN_WIDTH: usize = 10;

/// Ambang batas variasi baris agar dianggap mengandung teks.
///
/// Threshold variasi minimum (floor) untuk mencegah false positive dari
/// noise halus. Threshold deteksi yang sebenarnya dihitung dinamis sebagai
/// `mean + 0.5 * stdev` dari skor variasi semua baris (lihat
/// [`detect_text_lines`]).
const LINE_VARIANCE_THRESHOLD: f32 = 0.5;

/// Jumlah baris kosong minimal yang memisahkan dua region teks.
const LINE_GAP_MIN: usize = 2;

/// Tinggi minimal sebuah region teks agar layak dikenali (pixel).
const MIN_REGION_HEIGHT: usize = 8;

/// Engine OCR RapidOCR dengan inferensi ONNX Runtime.
///
/// Objek ini memegang satu [`Session`] ONNX Runtime untuk model rekognisi
/// (rec) serta kamus karakter hasil decode CTC. Karena `Session::run`
/// memerlukan `&mut self`, metode [`OcrEngine::recognize`] juga menerima
/// `&mut self`.
#[derive(Debug)]
pub struct RapidOcrEngine {
    /// Sesi ONNX Runtime untuk model rekognisi teks.
    rec_session: Session,
    /// Daftar karakter per indeks kelas; indeks `0` adalah *blank* CTC.
    char_dict: Vec<String>,
    /// Direktori model yang dipakai (disimpan untuk diagnostik).
    model_dir: PathBuf,
}

impl RapidOcrEngine {
    /// Membuat engine OCR baru dari direktori model.
    ///
    /// Langkah yang dilakukan:
    /// 1. Mencari file model rekognisi (`rec/ch_PP-OCRv4_rec.onnx` atau
    ///    `rec.onnx`) dan file kamus (`rec/ppocr_keys_v1.txt` atau
    ///    `ppocr_keys_v1.txt`). Bila tidak ditemukan, mengembalikan
    ///    [`EngineError::ModelNotFound`].
    /// 2. Menginisialisasi environment ONNX Runtime. Bila environment global
    ///    belum ada, ONNX Runtime dimuat secara dinamis dari
    ///    `model_dir/libonnxruntime.so` (fitur `load-dynamic`).
    /// 3. Memuat model rekognisi ke dalam [`Session`] dengan optimasi graf
    ///    level 3.
    /// 4. Membaca kamus karakter dan menyisipkan entri *blank* di indeks 0.
    ///
    /// # Errors
    ///
    /// Mengembalikan [`EngineError::ModelNotFound`] bila berkas model atau
    /// kamus tidak ada, dan [`EngineError::Ocr`] bila ONNX Runtime gagal
    /// dimuat atau kamus tidak dapat dibaca.
    pub fn new(model_dir: impl Into<PathBuf>) -> Result<Self, EngineError> {
        let model_dir = model_dir.into();

        let rec_path = first_existing(&[
            model_dir.join("rec").join("ch_PP-OCRv4_rec.onnx"),
            model_dir.join("rec.onnx"),
        ])
        .ok_or_else(|| {
            EngineError::ModelNotFound(format!(
                "model rekognisi tidak ditemukan; dicari `{}` atau `{}`",
                model_dir.join("rec").join("ch_PP-OCRv4_rec.onnx").display(),
                model_dir.join("rec.onnx").display()
            ))
        })?;

        let dict_path = first_existing(&[
            model_dir.join("rec").join("ppocr_keys_v1.txt"),
            model_dir.join("ppocr_keys_v1.txt"),
        ])
        .ok_or_else(|| {
            EngineError::ModelNotFound(format!(
                "kamus karakter tidak ditemukan; dicari `{}` atau `{}`",
                model_dir.join("rec").join("ppocr_keys_v1.txt").display(),
                model_dir.join("ppocr_keys_v1.txt").display()
            ))
        })?;

        let env = init_environment(&model_dir)
            .map_err(|e| EngineError::Ocr(format!("gagal inisialisasi ONNX Runtime: {e}")))?;

        let rec_session = (|| -> Result<Session, String> {
            let builder = Session::builder(&env).map_err(|e| e.to_string())?;
            let mut builder = builder
                .with_optimization_level(GraphOptimizationLevel::All)
                .map_err(|e| e.to_string())?;
            builder
                .commit_from_file(&rec_path)
                .map_err(|e| e.to_string())
        })()
        .map_err(|e| {
            EngineError::Ocr(format!(
                "gagal memuat model ONNX `{}`: {e}",
                rec_path.display()
            ))
        })?;

        let char_dict = load_char_dict(&dict_path)?;

        Ok(Self {
            rec_session,
            char_dict,
            model_dir,
        })
    }

    /// Direktori model yang dipakai engine ini (untuk logging/diagnostik).
    pub fn model_dir(&self) -> &Path {
        &self.model_dir
    }

    /// Mengenali satu region teks RGB (lebar `width`, tinggi `height`).
    ///
    /// Mengembalikan teks hasil decode CTC dan confidence rata-rata region.
    /// Fungsi ini melakukan preprocessing, inferensi ONNX, dan CTC decode.
    fn recognize_region(
        &mut self,
        rgb: &[u8],
        width: usize,
        height: usize,
    ) -> Result<(String, f32), EngineError> {
        if width == 0 || height == 0 || rgb.len() < width * height * 3 {
            return Err(EngineError::InvalidFrame(format!(
                "region teks tidak valid: {}x{} (buffer {} byte)",
                width,
                height,
                rgb.len()
            )));
        }

        let (data, out_width) = preprocess_rec(rgb, width, height);

        // Input model: (batch=1, channel=3, tinggi=48, lebar=out_width).
        let tensor = Tensor::from_array(([1usize, 3, REC_TARGET_HEIGHT, out_width], data))
            .map_err(|e| EngineError::Ocr(format!("gagal membuat tensor input: {e}")))?;

        let outputs = self
            .rec_session
            .run(ort::inputs![tensor])
            .map_err(|e| EngineError::Ocr(format!("inferensi ONNX gagal: {e}")))?;

        // Output model PP-OCR rec: (1, seq_len, num_classes) atau (seq_len, num_classes).
        let output = &outputs[0];
        let shape: Vec<usize> = output.shape().iter().map(|&d| d as usize).collect();
        let (seq_len, num_classes) = match shape.as_slice() {
            &[batch, seq_len, num_classes] => {
                if batch != 1 {
                    return Err(EngineError::Ocr(format!(
                        "output ONNX tidak didukung: batch = {batch} (harus 1)"
                    )));
                }
                (seq_len, num_classes)
            }
            &[seq_len, num_classes] => (seq_len, num_classes),
            other => {
                return Err(EngineError::Ocr(format!(
                    "bentuk output ONNX tidak dikenali: {other:?}"
                )));
            }
        };

        if seq_len == 0 || num_classes == 0 {
            return Ok((String::new(), 0.0));
        }

        let (_, raw) = output
            .try_extract_tensor::<f32>()
            .map_err(|e| EngineError::Ocr(format!("gagal mengekstrak output ONNX: {e}")))?;
        let probs: Vec<f32> = raw.to_vec();

        if probs.len() < seq_len * num_classes {
            return Err(EngineError::Ocr(format!(
                "ukuran output ONNX tidak sesuai: {} elemen, diharapkan {}",
                probs.len(),
                seq_len * num_classes
            )));
        }

        Ok(ctc_decode(&probs, seq_len, num_classes, &self.char_dict))
    }
}

impl OcrEngine for RapidOcrEngine {
    /// Mengenali teks subtitle pada buffer pixel RGBA.
    ///
    /// Pipeline:
    /// 1. Validasi ukuran buffer (`width * height * 4` byte).
    /// 2. Frame uniform (semua byte identik) dianggap tanpa subtitle.
    /// 3. Deteksi region teks dengan *horizontal projection*.
    /// 4. Untuk setiap region: crop, konversi RGBA → RGB, preprocessing ke
    ///    tensor `(1, 3, 48, W)`, inferensi ONNX, lalu CTC decode.
    /// 5. Menggabungkan hasil semua region dengan spasi dan menghitung
    ///    confidence rata-rata tertimbang panjang teks.
    fn recognize(
        &mut self,
        pixels: &[u8],
        width: u32,
        height: u32,
    ) -> Result<OcrResult, EngineError> {
        let width = width as usize;
        let height = height as usize;

        let expected = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| {
                EngineError::InvalidFrame(format!(
                    "dimensi frame terlalu besar: {}x{}",
                    width, height
                ))
            })?;

        if pixels.len() < expected {
            return Err(EngineError::InvalidFrame(format!(
                "buffer pixel terlalu kecil: butuh {} byte, diterima {} byte ({}x{} RGBA)",
                expected,
                pixels.len(),
                width,
                height
            )));
        }

        if width == 0 || height == 0 {
            return Ok(empty_result());
        }

        // Frame uniform: tidak ada subtitle.
        if let Some(&first) = pixels.first() {
            if pixels.iter().all(|&b| b == first) {
                return Ok(empty_result());
            }
        }

        let gray = rgba_to_grayscale(pixels, width, height);
        let regions = detect_text_lines(&gray, width, height);
        if regions.is_empty() {
            return Ok(empty_result());
        }

        let mut texts: Vec<String> = Vec::with_capacity(regions.len());
        let mut weighted_conf = 0.0_f32;
        let mut weight_total = 0.0_f32;

        for (y_start, y_end) in regions {
            let region_h = y_end.saturating_sub(y_start);
            if region_h == 0 {
                continue;
            }

            let cropped = crop_rgba(pixels, width, y_start, y_end);
            let rgb = rgba_to_rgb(&cropped);

            let (text, confidence) = self.recognize_region(&rgb, width, region_h)?;
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }

            let weight = trimmed.chars().count() as f32;
            weighted_conf += confidence * weight;
            weight_total += weight;
            texts.push(trimmed.to_string());
        }

        if texts.is_empty() {
            return Ok(empty_result());
        }

        let confidence = if weight_total > 0.0 {
            (weighted_conf / weight_total).clamp(0.0, 1.0)
        } else {
            0.0
        };

        Ok(OcrResult {
            text: texts.join(" "),
            confidence,
        })
    }

    fn backend_name(&self) -> &'static str {
        "rapid-ocr"
    }
}

/// Hasil OCR kosong (tidak ada subtitle).
fn empty_result() -> OcrResult {
    OcrResult {
        text: String::new(),
        confidence: 0.0,
    }
}

/// Mengembalikan path pertama yang benar-benar ada dari daftar kandidat.
fn first_existing(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|p| p.is_file()).cloned()
}

/// Menginisialisasi (atau mengambil) environment ONNX Runtime global.
///
/// Bila environment belum pernah dibuat, ONNX Runtime dimuat secara dinamis
/// dari `model_dir/libonnxruntime.so` (default) atau, bila berkas tersebut
/// tidak ada, dari kandidat nama lain yang umum dipakai.
fn init_environment(model_dir: &Path) -> Result<Environment, String> {
    let candidates = [
        model_dir.join("libonnxruntime.so"),
        model_dir.join("libonnxruntime.so.1"),
        model_dir.join("libonnxruntime.dylib"),
        model_dir.join("onnxruntime.dll"),
    ];

    let mut last_error = String::from("tidak ada kandidat pustaka ONNX Runtime");
    for candidate in candidates {
        if !candidate.is_file() {
            continue;
        }
        // `init_from` mengembalikan `LoadDynamicError`, sedangkan `build()`
        // mengembalikan `ort::Error`; keduanya dipetakan ke `String` di sini.
        let builder = ort::init_from(&candidate).map_err(|e| format!("`{}`: {e}", candidate.display()))?;
        match builder.with_execution_providers([]).build() {
            Ok(env) => return Ok(env),
            Err(e) => last_error = format!("`{}`: {e}", candidate.display()),
        }
    }

    Err(format!(
        "ONNX Runtime belum dimuat dan pustaka tidak ditemukan di `{}` ({last_error})",
        model_dir.display()
    ))
}

/// Membaca kamus karakter PaddleOCR.
///
/// Setiap baris file menjadi satu karakter. Entri *blank* untuk CTC
/// disisipkan di indeks 0 sehingga `dict[1]` adalah karakter pertama file.
fn load_char_dict(path: &Path) -> Result<Vec<String>, EngineError> {
    let content = std::fs::read_to_string(path).map_err(|e| {
        EngineError::Ocr(format!("gagal membaca kamus `{}`: {e}", path.display()))
    })?;

    let mut dict = Vec::with_capacity(content.lines().count() + 1);
    // Indeks 0 adalah blank CTC (bukan karakter).
    dict.push(String::new());
    for line in content.lines() {
        // Baris kosong di akhir file tidak dianggap karakter.
        if line.is_empty() {
            continue;
        }
        dict.push(line.to_string());
    }

    if dict.len() < 2 {
        return Err(EngineError::Ocr(format!(
            "kamus `{}` kosong atau tidak valid",
            path.display()
        )));
    }

    Ok(dict)
}

/// Mengonversi pixel RGBA menjadi grayscale (1 kanal).
///
/// Memakai bobot luminansi standar: `gray = 0.299*R + 0.587*G + 0.114*B`.
fn rgba_to_grayscale(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    let count = width * height;
    let mut gray = Vec::with_capacity(count);
    for i in 0..count {
        let base = i * 4;
        if base + 2 >= pixels.len() {
            gray.push(0);
            continue;
        }
        let r = pixels[base] as f32;
        let g = pixels[base + 1] as f32;
        let b = pixels[base + 2] as f32;
        gray.push((0.299 * r + 0.587 * g + 0.114 * b).round().clamp(0.0, 255.0) as u8);
    }
    gray
}

/// Menghitung skor variasi satu baris citra grayscale.
///
/// Skor adalah rata-rata selisih absolut antar pixel bertetangga secara
/// horizontal. Baris yang seluruhnya seragam menghasilkan skor `0.0`.
fn row_variance(gray: &[u8], row_start: usize, width: usize) -> f32 {
    if width < 2 {
        return 0.0;
    }
    let end = row_start + width;
    if end > gray.len() {
        return 0.0;
    }
    let row = &gray[row_start..end];
    let total: u64 = row
        .windows(2)
        .map(|w| (w[0] as i64 - w[1] as i64).unsigned_abs())
        .sum();
    total as f32 / (width - 1) as f32
}

/// Mendeteksi region teks memakai *horizontal projection*.
///
/// Setiap baris diberi skor variasi (lihat [`row_variance`]). Threshold
/// deteksi dihitung dinamis sebagai `mean + 0.5 * stdev` dari skor semua
/// baris, dengan floor [`LINE_VARIANCE_THRESHOLD`]. Pendekatan dinamis
/// menyesuaikan diri dengan lebar frame — pada frame lebar dengan teks
/// sempit, rata-rata variasi mengecil, tetapi threshold juga mengecil
/// sehingga baris teks tetap terdeteksi. Baris yang berurutan kemudian
/// digabung menjadi region, dan celah kecil ([`LINE_GAP_MIN`]) dijembatani
/// agar satu baris teks tidak terpecah. Region dengan tinggi kurang dari
/// [`MIN_REGION_HEIGHT`] dibuang.
///
/// Mengembalikan daftar `(y_start, y_end)` dalam koordinat baris (inklusif
/// untuk `y_start`, eksklusif untuk `y_end`).
fn detect_text_lines(gray: &[u8], width: usize, height: usize) -> Vec<(usize, usize)> {
    if width == 0 || height == 0 || gray.len() < width * height {
        return Vec::new();
    }

    // Skor variasi per baris.
    let variances: Vec<f32> = (0..height)
        .map(|y| row_variance(gray, y * width, width))
        .collect();

    // Threshold dinamis: mean + 0.5 * stdev dari skor variasi semua baris.
    // Pada frame lebar dengan teks sempit, rata-rata variasi mengecil karena
    // selisih pixel terdistribusi ke seluruh lebar, tetapi threshold juga
    // mengecil sehingga baris teks tetap terdeteksi. Floor
    // [`LINE_VARIANCE_THRESHOLD`] mencegah false positive dari noise halus
    // pada frame yang nyaris seragam.
    let mean = variances.iter().sum::<f32>() / height as f32;
    let stdev = {
        let sq_sum: f32 = variances.iter().map(|v| (v - mean).powi(2)).sum();
        (sq_sum / height as f32).sqrt()
    };
    let threshold = (mean + 0.5 * stdev).max(LINE_VARIANCE_THRESHOLD);

    let is_text_row: Vec<bool> = variances.iter().map(|&v| v > threshold).collect();

    if !is_text_row.iter().any(|&b| b) {
        return Vec::new();
    }

    let mut regions: Vec<(usize, usize)> = Vec::new();
    let mut start: Option<usize> = None;

    for y in 0..height {
        match (is_text_row[y], start) {
            (true, None) => start = Some(y),
            (false, Some(s)) => {
                // Jembatani celah kecil: bila masih ada baris teks dalam
                // `LINE_GAP_MIN` baris ke depan, region dilanjutkan.
                let lookahead_end = (y + LINE_GAP_MIN).min(height);
                let next_is_text = (y..lookahead_end).any(|next| is_text_row[next]);
                if next_is_text {
                    continue;
                }
                regions.push((s, y));
                start = None;
            }
            _ => {}
        }
    }

    if let Some(s) = start {
        regions.push((s, height));
    }

    // Perluas sedikit region ke atas/bawah lalu buang yang terlalu kecil.
    let mut result = Vec::with_capacity(regions.len());
    for (start, end) in regions {
        let pad = 2;
        let start = start.saturating_sub(pad);
        let end = (end + pad).min(height);
        if end.saturating_sub(start) >= MIN_REGION_HEIGHT {
            result.push((start, end));
        }
    }
    result
}

/// Memotong region baris `y_start..y_end` dari buffer RGBA.
///
/// Hasil berupa buffer RGBA baru yang dipadatkan (lebar penuh, tinggi
/// `y_end - y_start`).
fn crop_rgba(pixels: &[u8], width: usize, y_start: usize, y_end: usize) -> Vec<u8> {
    let start = y_start * width * 4;
    let end = (y_end * width * 4).min(pixels.len());
    if start >= end {
        return Vec::new();
    }
    pixels[start..end].to_vec()
}

/// Mengonversi buffer RGBA menjadi RGB (membuang kanal alpha).
fn rgba_to_rgb(rgba: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
    for px in rgba.chunks_exact(4) {
        rgb.extend_from_slice(&px[..3]);
    }
    rgb
}

/// Preprocessing citra RGB untuk model rekognisi.
///
/// Langkah:
/// 1. Skala agar tinggi menjadi [`REC_TARGET_HEIGHT`] (48 px), lebar mengikuti
///    rasio aspek dengan minimum [`REC_MIN_WIDTH`] px.
/// 2. Lebar dibulatkan ke atas ke kelipatan 4 (align tensor).
/// 3. Resize *nearest neighbor* (implementasi sendiri, tanpa dependency
///    tambahan).
/// 4. Normalisasi `(pixel / 255 - 0.5) / 0.5` per kanal.
/// 5. Transpose HWC → CHW.
///
/// Mengembalikan `(data CHW, lebar_output)` dengan panjang data
/// `3 * 48 * lebar_output`.
fn preprocess_rec(rgb: &[u8], width: usize, height: usize) -> (Vec<f32>, usize) {
    let src_w = width.max(1);
    let src_h = height.max(1);

    let scale = REC_TARGET_HEIGHT as f32 / src_h as f32;
    let scaled_w = ((src_w as f32) * scale).round().max(REC_MIN_WIDTH as f32) as usize;
    // Pad lebar ke kelipatan 4.
    let out_w = scaled_w.div_ceil(4) * 4;
    let out_h = REC_TARGET_HEIGHT;

    let plane = out_w * out_h;
    let mut data = vec![0.0_f32; plane * 3];

    let available_rows = rgb.len() / 3 / src_w;
    let src_h = src_h.min(available_rows.max(1));

    for oy in 0..out_h {
        // Nearest neighbor: petakan baris output ke baris sumber.
        let sy = (oy * src_h) / out_h;
        let sy = sy.min(src_h.saturating_sub(1));
        for ox in 0..out_w {
            // Bagian padding (di luar lebar hasil skala) diisi nilai kosong
            // (setara pixel hitam) agar menyerupai padding pada PaddleOCR.
            let (r, g, b) = if ox < scaled_w {
                let sx = (ox * src_w) / scaled_w;
                let sx = sx.min(src_w.saturating_sub(1));
                let idx = (sy * src_w + sx) * 3;
                if idx + 2 < rgb.len() {
                    (rgb[idx], rgb[idx + 1], rgb[idx + 2])
                } else {
                    (0, 0, 0)
                }
            } else {
                (0, 0, 0)
            };

            let offset = oy * out_w + ox;
            data[offset] = normalize_channel(r);
            data[plane + offset] = normalize_channel(g);
            data[plane * 2 + offset] = normalize_channel(b);
        }
    }

    (data, out_w)
}

/// Normalisasi kanal: `(pixel / 255.0 - 0.5) / 0.5` → rentang `[-1.0, 1.0]`.
#[inline]
fn normalize_channel(value: u8) -> f32 {
    (value as f32 / 255.0 - 0.5) / 0.5
}

/// Decode CTC dari output model rekognisi.
///
/// `probs` adalah matriks baris-mayor berukuran `seq_len * num_classes` berisi
/// probabilitas (atau logit) tiap kelas per timestep. Karena hanya kelas
/// maksimum yang dipakai, nilai mentah (logit maupun probabilitas) sama-sama
/// dapat dipakai untuk argmax.
///
/// Langkah decode:
/// 1. Untuk tiap timestep, ambil indeks kelas dengan nilai terbesar (argmax).
/// 2. Buang kelas yang sama berurutan (*collapse repeats*).
/// 3. Buang kelas `0` (*blank* CTC).
/// 4. Petakan indeks ke karakter lewat `dict`.
///
/// Confidence dihitung sebagai rata-rata nilai maksimum per timestep, lalu
/// dinormalisasi bila nilainya berupa probabilitas (rentang 0..1). Nilai di
/// luar `[0, 1]` (misalnya logit) hanya di-clamp ke `[0, 1]`.
fn ctc_decode(probs: &[f32], seq_len: usize, num_classes: usize, dict: &[String]) -> (String, f32) {
    if seq_len == 0 || num_classes == 0 || probs.len() < seq_len * num_classes {
        return (String::new(), 0.0);
    }

    let mut text = String::new();
    let mut conf_sum = 0.0_f32;
    let mut prev_index: Option<usize> = None;

    for t in 0..seq_len {
        let row = &probs[t * num_classes..(t + 1) * num_classes];
        let (best_index, best_value) = row
            .iter()
            .enumerate()
            .fold((0usize, f32::NEG_INFINITY), |acc, (i, &v)| {
                if v > acc.1 {
                    (i, v)
                } else {
                    acc
                }
            });

        conf_sum += best_value;

        let is_repeat = prev_index == Some(best_index);
        prev_index = Some(best_index);

        if is_repeat || best_index == 0 {
            // Duplikat berurutan atau blank CTC: tidak menghasilkan karakter.
            continue;
        }

        if let Some(ch) = dict.get(best_index) {
            text.push_str(ch);
        }
    }

    let confidence = (conf_sum / seq_len as f32).clamp(0.0, 1.0);
    let decoded = text.trim().to_string();
    (decoded, confidence)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgba_to_grayscale() {
        // 2x2 RGBA image: red, green, blue, white
        let pixels = [
            255, 0, 0, 255, // red
            0, 255, 0, 255, // green
            0, 0, 255, 255, // blue
            255, 255, 255, 255, // white
        ];
        let gray = rgba_to_grayscale(&pixels, 2, 2);
        assert_eq!(gray.len(), 4);
        // Red: 0.299*255 ≈ 76
        assert!((gray[0] as f32 - 76.245).abs() < 1.0);
        // Green: 0.587*255 ≈ 150
        assert!((gray[1] as f32 - 149.685).abs() < 1.0);
        // Blue: 0.114*255 ≈ 29
        assert!((gray[2] as f32 - 29.07).abs() < 1.0);
        // White: 255
        assert_eq!(gray[3], 255);
    }

    #[test]
    fn test_detect_text_lines_empty() {
        // Uniform frame = tidak ada teks
        let gray = vec![128u8; 100 * 50]; // 100x50 uniform
        let lines = detect_text_lines(&gray, 100, 50);
        assert!(lines.is_empty());
    }

    #[test]
    fn test_ctc_decode_basic() {
        // Mock probabilities: 3 timesteps, 5 classes
        // Timestep 0: class 1 (highest prob)
        // Timestep 1: class 1 (duplicate)
        // Timestep 2: class 2 (highest prob)
        let probs = vec![
            0.1, 0.9, 0.0, 0.0, 0.0, // timestep 0: class 1
            0.1, 0.9, 0.0, 0.0, 0.0, // timestep 1: class 1 (duplicate)
            0.0, 0.0, 0.9, 0.1, 0.0, // timestep 2: class 2
        ];
        let dict = vec![
            "".to_string(),
            "H".to_string(),
            "i".to_string(),
            "!".to_string(),
        ];
        let (text, conf) = ctc_decode(&probs, 3, 5, &dict);
        assert_eq!(text, "Hi");
        assert!(conf > 0.8);
    }

    #[test]
    fn test_ctc_decode_with_blank() {
        // Timesteps: class 1, blank(0), class 1 → harus tetap "HH" (blank memisahkan duplicate)
        let probs = vec![
            0.1, 0.9, 0.0, // class 1
            0.9, 0.1, 0.0, // blank (class 0)
            0.1, 0.9, 0.0, // class 1
        ];
        let dict = vec!["".to_string(), "A".to_string()];
        let (text, _) = ctc_decode(&probs, 3, 3, &dict);
        assert_eq!(text, "AA"); // blank memisahkan, jadi dua A tidak di-collapse
    }

    #[test]
    fn test_ctc_decode_empty() {
        let (text, conf) = ctc_decode(&[], 0, 0, &[]);
        assert_eq!(text, "");
        assert_eq!(conf, 0.0);

        // Semua blank → teks kosong.
        let probs = vec![0.9, 0.1, 0.9, 0.1];
        let dict = vec!["".to_string(), "A".to_string()];
        let (text, _) = ctc_decode(&probs, 2, 2, &dict);
        assert_eq!(text, "");
    }

    #[test]
    fn test_detect_text_lines_single_region() {
        // Buat frame 40x40: baris 10..20 berisi pola bergaris (teks).
        let (w, h) = (40usize, 40usize);
        let mut gray = vec![0u8; w * h];
        for y in 10..20 {
            for x in 0..w {
                gray[y * w + x] = if x % 2 == 0 { 255 } else { 0 };
            }
        }

        let lines = detect_text_lines(&gray, w, h);
        assert_eq!(lines.len(), 1, "hanya boleh terdeteksi satu region teks");
        let (start, end) = lines[0];
        assert!(start <= 10, "region harus mencakup baris 10 (start={start})");
        assert!(end >= 20, "region harus mencakup baris 20 (end={end})");
        assert!(end - start >= MIN_REGION_HEIGHT);
    }

    #[test]
    fn test_detect_text_lines_two_regions() {
        // Dua blok teks terpisah jauh (celah lebih dari LINE_GAP_MIN + padding).
        let (w, h) = (40usize, 60usize);
        let mut gray = vec![0u8; w * h];
        for y in 5..13 {
            for x in 0..w {
                gray[y * w + x] = if x % 2 == 0 { 255 } else { 0 };
            }
        }
        for y in 40..48 {
            for x in 0..w {
                gray[y * w + x] = if x % 3 == 0 { 200 } else { 10 };
            }
        }

        let lines = detect_text_lines(&gray, w, h);
        assert_eq!(lines.len(), 2, "dua blok teks harus jadi dua region");
    }

    #[test]
    fn test_crop_rgba() {
        // Frame 2x3 RGBA (lebar 2, tinggi 3), tiap baris berisi nilai berbeda.
        let mut pixels = Vec::new();
        for y in 0..3u8 {
            for _x in 0..2u8 {
                pixels.extend_from_slice(&[y, y, y, 255]);
            }
        }
        let cropped = crop_rgba(&pixels, 2, 1, 3);
        assert_eq!(cropped.len(), 2 * 2 * 4);
        assert_eq!(cropped[0], 1, "crop harus mulai dari baris 1");
        assert_eq!(*cropped.last().unwrap(), 255);
    }

    #[test]
    fn test_rgba_to_rgb() {
        let rgba = [1u8, 2, 3, 255, 4, 5, 6, 128];
        let rgb = rgba_to_rgb(&rgba);
        assert_eq!(rgb, vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn test_preprocess_rec_shape_and_range() {
        // Citra 20x24 RGB berisi gradien.
        let (w, h) = (20usize, 24usize);
        let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i % 256) as u8).collect();

        let (data, out_w) = preprocess_rec(&rgb, w, h);

        assert_eq!(out_w % 4, 0, "lebar keluaran harus kelipatan 4");
        assert_eq!(data.len(), 3 * REC_TARGET_HEIGHT * out_w);
        assert!(
            data.iter().all(|&v| (-1.0..=1.0).contains(&v)),
            "semua nilai harus ternormalisasi ke [-1, 1]"
        );

        // Rasio aspek dipertahankan: 20 * (48/24) = 40.
        assert_eq!(out_w, 40);
    }

    #[test]
    fn test_preprocess_rec_small_image_min_width() {
        // Citra sangat sempit: lebar harus tetap >= REC_MIN_WIDTH dan kelipatan 4.
        let (w, h) = (1usize, 48usize);
        let rgb = vec![128u8; w * h * 3];
        let (data, out_w) = preprocess_rec(&rgb, w, h);
        assert!(out_w >= REC_MIN_WIDTH);
        assert_eq!(out_w % 4, 0);
        assert_eq!(data.len(), 3 * REC_TARGET_HEIGHT * out_w);
    }

    #[test]
    fn test_normalize_channel() {
        assert!((normalize_channel(0) - (-1.0)).abs() < 1e-6);
        assert!(normalize_channel(128).abs() < 0.01);
        assert!((normalize_channel(255) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_new_missing_model_returns_model_not_found() {
        let err = RapidOcrEngine::new("/tidak/ada/direktori/model").unwrap_err();
        match err {
            EngineError::ModelNotFound(msg) => assert!(msg.contains("model rekognisi")),
            other => panic!("error yang diharapkan ModelNotFound, didapat {other:?}"),
        }
    }

    #[test]
    fn test_load_char_dict_inserts_blank() {
        let dir = std::env::temp_dir().join(format!(
            "core-engine-dict-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).expect("buat direktori sementara");
        let path = dir.join("ppocr_keys_v1.txt");
        std::fs::write(&path, "A\nB\nC\n").expect("tulis kamus");

        let dict = load_char_dict(&path).expect("kamus valid");
        assert_eq!(dict.len(), 4);
        assert_eq!(dict[0], "", "indeks 0 harus blank CTC");
        assert_eq!(dict[1], "A");
        assert_eq!(dict[3], "C");

        std::fs::remove_dir_all(&dir).ok();
    }
}
