//! Tipe data bersama untuk mesin inti.
//!
//! Berisi hasil pemrosesan subtitle ([`SubtitleResult`]), hasil OCR mentah
//! ([`OcrResult`]), dan error terpadu ([`EngineError`]) yang dipakai oleh
//! seluruh modul di crate ini.

/// Hasil akhir pemrosesan satu frame subtitle.
///
/// `changed` menandakan apakah ada perubahan teks yang perlu dirender ulang
/// oleh lapisan UI. Bila `changed == false`, pemanggil boleh mempertahankan
/// overlay yang sudah ada.
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleResult {
    /// Apakah teks subtitle berubah dibanding frame sebelumnya.
    pub changed: bool,
    /// Teks asli hasil OCR.
    pub original_text: String,
    /// Teks terjemahan (atau teks asli bila terjemahan dilewati).
    pub translated_text: String,
    /// Tingkat keyakinan OCR (0.0 - 1.0).
    pub confidence: f32,
    /// Apakah langkah terjemahan dilewati (teks kosong / bahasa sama / nonaktif).
    pub is_skipped_translation: bool,
}

/// Hasil mentah dari mesin OCR untuk satu frame.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrResult {
    /// Teks yang dikenali. String kosong berarti tidak ada subtitle.
    pub text: String,
    /// Tingkat keyakinan pengenalan (0.0 - 1.0).
    pub confidence: f32,
}

/// Error terpadu untuk seluruh operasi mesin inti.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    /// Kegagalan pada tahap OCR.
    #[error("kesalahan OCR: {0}")]
    Ocr(String),

    /// Kegagalan pada tahap terjemahan.
    #[error("kesalahan terjemahan: {0}")]
    Translate(String),

    /// Data frame tidak valid (misal ukuran buffer pixel tidak sesuai).
    #[error("frame tidak valid: {0}")]
    InvalidFrame(String),

    /// Berkas model AI (ONNX / CTranslate2) atau kamus pendukungnya tidak
    /// ditemukan pada direktori yang diberikan.
    #[error("berkas model tidak ditemukan: {0}")]
    ModelNotFound(String),

    /// Backend AI belum tersedia / belum diimplementasikan.
    #[error("backend tidak tersedia: {0}")]
    BackendUnavailable(String),
}
