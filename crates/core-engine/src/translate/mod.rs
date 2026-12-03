//! Antarmuka mesin terjemahan dan implementasi mock.
//!
//! Modul ini menyediakan trait [`TranslatorEngine`] serta helper
//! [`translate_if_needed`] yang memutuskan kapan terjemahan boleh dilewati.

use crate::types::EngineError;

/// Trait untuk mesin penerjemah teks.
pub trait TranslatorEngine: Send {
    /// Menerjemahkan `text` dari `source_lang` ke `target_lang`.
    fn translate(
        &mut self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<String, EngineError>;

    /// Nama backend yang digunakan, untuk keperluan logging/diagnostik.
    fn backend_name(&self) -> &'static str;
}

/// Implementasi penerjemah tiruan (mock) untuk pengujian tanpa model AI.
///
/// Hasil terjemahan berupa penanda arah bahasa yang diikuti teks asli,
/// misalnya `"[en→id] Hello"`.
#[derive(Debug, Clone, Default)]
pub struct MockTranslatorEngine;

impl MockTranslatorEngine {
    /// Membuat instance baru `MockTranslatorEngine`.
    pub fn new() -> Self {
        Self
    }
}

impl TranslatorEngine for MockTranslatorEngine {
    fn translate(
        &mut self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<String, EngineError> {
        Ok(format!("[{}→{}] {}", source_lang, target_lang, text))
    }

    fn backend_name(&self) -> &'static str {
        "mock"
    }
}

/// Menerjemahkan teks hanya bila diperlukan.
///
/// Mengembalikan pasangan `(teks_hasil, dilewati)`:
/// - `(teks, true)` bila teks kosong atau bahasa sumber sama dengan tujuan.
/// - `(teks_terjemahan, false)` setelah memanggil `translator` untuk kasus
///   lainnya. Bahasa `"auto"`/`"und"` tetap diterjemahkan.
pub fn translate_if_needed(
    translator: &mut dyn TranslatorEngine,
    text: &str,
    source_lang: &str,
    target_lang: &str,
) -> Result<(String, bool), EngineError> {
    if text.trim().is_empty() {
        return Ok((text.to_string(), true));
    }

    if source_lang.eq_ignore_ascii_case(target_lang) {
        return Ok((text.to_string(), true));
    }

    // "auto" dan "und" (undetermined) dianggap bukan bahasa yang sama, sehingga
    // tetap perlu diterjemahkan.
    let result = translator.translate(text, source_lang, target_lang)?;
    Ok((result, false))
}

/// Stub penerjemah CTranslate2 (OPUS-MT / NLLB).
///
/// Placeholder untuk fase berikutnya; semua operasi mengembalikan
/// [`EngineError::BackendUnavailable`].
#[cfg(feature = "local-translate")]
#[derive(Debug, Clone)]
pub struct CTranslate2Translator {
    /// Direktori model CTranslate2 (belum dipakai pada stub ini).
    pub model_dir: std::path::PathBuf,
}

#[cfg(feature = "local-translate")]
impl CTranslate2Translator {
    /// Membuat instance stub dengan direktori model tertentu.
    pub fn new(model_dir: impl Into<std::path::PathBuf>) -> Self {
        Self {
            model_dir: model_dir.into(),
        }
    }
}

#[cfg(feature = "local-translate")]
impl TranslatorEngine for CTranslate2Translator {
    fn translate(
        &mut self,
        _text: &str,
        _source_lang: &str,
        _target_lang: &str,
    ) -> Result<String, EngineError> {
        Err(EngineError::BackendUnavailable(
            "CTranslate2 not yet implemented".to_string(),
        ))
    }

    fn backend_name(&self) -> &'static str {
        "ctranslate2"
    }
}
