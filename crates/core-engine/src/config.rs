//! Konfigurasi mesin inti.
//!
//! [`EngineConfig`] mengatur bahasa sumber/tujuan, area subtitle, ambang
//! keyakinan OCR, serta lokasi direktori model.

use std::path::PathBuf;

/// Konfigurasi lengkap untuk [`crate::Pipeline`].
///
/// Semua field memiliki nilai default yang masuk akal untuk pemakaian di
/// perangkat Android dengan mode 100% offline.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineConfig {
    /// Kode bahasa tujuan terjemahan (default `"id"`).
    pub target_lang: String,
    /// Kode bahasa sumber; `"auto"` berarti deteksi otomatis (default `"auto"`).
    pub source_lang: String,
    /// Tinggi area subtitle sebagai fraksi tinggi frame, dihitung dari bawah
    /// (default `0.15` — 15% bagian bawah frame).
    pub subtitle_region_height: f32,
    /// Ambang perbedaan pixel untuk deteksi perubahan frame
    /// (default `0.02`). Tidak dipakai langsung oleh pipeline mock, tetapi
    /// disediakan untuk konfigurasi backend nyata.
    pub pixel_diff_threshold: f32,
    /// Ambang keyakinan OCR minimum; hasil di bawah nilai ini dianggap kosong
    /// (default `0.5`).
    pub ocr_confidence_min: f32,
    /// Apakah tahap terjemahan diaktifkan (default `true`).
    pub translate_enabled: bool,
    /// Direktori tempat model AI disimpan (default `"models"`).
    pub model_dir: PathBuf,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            target_lang: "id".to_string(),
            source_lang: "auto".to_string(),
            subtitle_region_height: 0.15,
            pixel_diff_threshold: 0.02,
            ocr_confidence_min: 0.5,
            translate_enabled: true,
            model_dir: PathBuf::from("models"),
        }
    }
}
