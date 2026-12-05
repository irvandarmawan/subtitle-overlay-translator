//! Jembatan UniFFI untuk Kotlin (Android).
//!
//! Menyediakan tipe [`FfiSubtitle`] dan objek [`SubtitleTranslator`] yang bisa
//! dipanggil langsung dari Kotlin melalui binding UniFFI (proc-macro mode).

use std::sync::Mutex;

use std::fmt;

use core_engine::{EngineConfig, Pipeline, SubtitleResult};

uniffi::setup_scaffolding!();

/// Error tipe yang bisa dilewatkan UniFFI ke Kotlin.
#[derive(Debug, uniffi::Error)]
pub enum FfiError {
    Internal(String),
    MutexPoisoned,
}

impl fmt::Display for FfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FfiError::Internal(msg) => write!(f, "{}", msg),
            FfiError::MutexPoisoned => write!(f, "mutex pipeline terkunci (poisoned)"),
        }
    }
}

/// Hasil subtitle yang dikirim ke sisi Kotlin.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiSubtitle {
    /// Apakah teks subtitle berubah dibanding frame sebelumnya.
    pub changed: bool,
    /// Teks asli hasil OCR.
    pub original_text: String,
    /// Teks terjemahan (atau teks asli bila dilewati).
    pub translated_text: String,
    /// Tingkat keyakinan OCR (0.0 - 1.0).
    pub confidence: f32,
    /// Apakah langkah terjemahan dilewati.
    pub is_skipped_translation: bool,
}

impl From<SubtitleResult> for FfiSubtitle {
    fn from(value: SubtitleResult) -> Self {
        Self {
            changed: value.changed,
            original_text: value.original_text,
            translated_text: value.translated_text,
            confidence: value.confidence,
            is_skipped_translation: value.is_skipped_translation,
        }
    }
}

/// Objek penerjemah subtitle yang dipegang oleh Kotlin.
///
/// Membungkus [`Pipeline`] di dalam [`Mutex`] agar aman dipanggil dari
/// beberapa thread.
#[derive(Debug, uniffi::Object)]
pub struct SubtitleTranslator {
    inner: Mutex<Pipeline>,
}

#[uniffi::export]
impl SubtitleTranslator {
    /// Membuat penerjemah baru dengan bahasa tujuan, bahasa sumber, dan
    /// direktori model tertentu.
    #[uniffi::constructor]
    pub fn new(
        target_lang: String,
        source_lang: String,
        model_dir: String,
    ) -> Result<Self, FfiError> {
        let config = EngineConfig {
            target_lang,
            source_lang,
            model_dir: model_dir.into(),
            ..EngineConfig::default()
        };
        Ok(Self {
            inner: Mutex::new(Pipeline::new(config)),
        })
    }

    /// Memproses satu frame RGBA dan mengembalikan subtitle terjemahan.
    pub fn process_frame(
        &self,
        pixels: Vec<u8>,
        width: u32,
        height: u32,
    ) -> Result<FfiSubtitle, FfiError> {
        let mut pipeline = self
            .inner
            .lock()
            .map_err(|_| FfiError::MutexPoisoned)?;
        pipeline
            .process_frame(&pixels, width, height)
            .map(FfiSubtitle::from)
            .map_err(|e| FfiError::Internal(e.to_string()))
    }

    /// Melepaskan sumber daya pipeline.
    pub fn release(&self) -> Result<(), FfiError> {
        let mut pipeline = self
            .inner
            .lock()
            .map_err(|_| FfiError::MutexPoisoned)?;
        pipeline.shutdown();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ffi_roundtrip() {
        let translator = SubtitleTranslator::new("id".to_string(), "en".to_string(), "models".to_string())
            .expect("konstruktor berhasil");
        let pixels: Vec<u8> = (0..(4 * 4 * 4u32)).map(|i| (i * 7 % 251) as u8).collect();
        let result = translator
            .process_frame(pixels, 4, 4)
            .expect("proses frame berhasil");
        assert!(result.changed);
        assert!(!result.is_skipped_translation);
        translator.release().expect("release berhasil");
    }
}
