//! Antarmuka mesin OCR dan implementasi mock.
//!
//! Modul ini menyediakan trait [`OcrEngine`] yang diabstraksi dari backend
//! nyata. Untuk fase scaffold, [`MockOcrEngine`] digunakan agar pipeline bisa
//! diuji tanpa model AI.

pub use crate::types::OcrResult;

use crate::types::EngineError;

/// Trait untuk mesin pengenal teks (OCR).
///
/// Input pixel berformat **RGBA, 4 byte per pixel, row-major** dengan panjang
/// minimal `width * height * 4` byte.
pub trait OcrEngine: Send {
    /// Mengenali teks dari buffer pixel RGBA.
    ///
    /// Mengembalikan [`OcrResult`] dengan teks kosong bila tidak ada subtitle
    /// yang terdeteksi.
    fn recognize(
        &mut self,
        pixels: &[u8],
        width: u32,
        height: u32,
    ) -> Result<OcrResult, EngineError>;

    /// Nama backend yang digunakan, untuk keperluan logging/diagnostik.
    fn backend_name(&self) -> &'static str;
}

/// Implementasi OCR tiruan (mock) untuk pengujian tanpa model AI.
///
/// Perilaku:
/// - Memvalidasi ukuran buffer pixel; buffer terlalu kecil menghasilkan
///   [`EngineError::InvalidFrame`].
/// - Frame uniform (semua byte identik) dianggap tidak memiliki subtitle.
/// - Frame non-uniform menghasilkan teks deterministik berbasis checksum.
#[derive(Debug, Clone, Default)]
pub struct MockOcrEngine;

impl MockOcrEngine {
    /// Membuat instance baru `MockOcrEngine`.
    pub fn new() -> Self {
        Self
    }
}

impl OcrEngine for MockOcrEngine {
    fn recognize(
        &mut self,
        pixels: &[u8],
        width: u32,
        height: u32,
    ) -> Result<OcrResult, EngineError> {
        let expected = (width as usize)
            .checked_mul(height as usize)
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

        let Some(&first) = pixels.first() else {
            // Frame tanpa pixel: tidak ada subtitle.
            return Ok(OcrResult {
                text: String::new(),
                confidence: 0.0,
            });
        };

        // Deteksi frame uniform: tidak ada variasi pixel berarti tanpa subtitle.
        if pixels.iter().all(|&b| b == first) {
            return Ok(OcrResult {
                text: String::new(),
                confidence: 0.0,
            });
        }

        let checksum: u64 = pixels.iter().map(|&b| b as u64).sum();
        Ok(OcrResult {
            text: format!("Mock subtitle {:016x}", checksum),
            confidence: 0.90,
        })
    }

    fn backend_name(&self) -> &'static str {
        "mock"
    }
}

/// Stub backend RapidOCR berbasis ONNX Runtime.
///
/// Placeholder untuk fase berikutnya; semua operasi mengembalikan
/// [`EngineError::BackendUnavailable`].
#[cfg(feature = "rapid-ocr")]
#[derive(Debug, Clone)]
pub struct RapidOcrEngine {
    /// Direktori model ONNX (belum dipakai pada stub ini).
    pub model_dir: std::path::PathBuf,
}

#[cfg(feature = "rapid-ocr")]
impl RapidOcrEngine {
    /// Membuat instance stub dengan direktori model tertentu.
    pub fn new(model_dir: impl Into<std::path::PathBuf>) -> Self {
        Self {
            model_dir: model_dir.into(),
        }
    }
}

#[cfg(feature = "rapid-ocr")]
impl OcrEngine for RapidOcrEngine {
    fn recognize(
        &mut self,
        _pixels: &[u8],
        _width: u32,
        _height: u32,
    ) -> Result<OcrResult, EngineError> {
        Err(EngineError::BackendUnavailable(
            "RapidOCR not yet implemented".to_string(),
        ))
    }

    fn backend_name(&self) -> &'static str {
        "rapid-ocr"
    }
}
