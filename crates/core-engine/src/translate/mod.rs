//! Antarmuka mesin terjemahan dan implementasi mock.
//!
//! Modul ini menyediakan trait [`TranslatorEngine`] serta helper
//! [`translate_if_needed`] yang memutuskan kapan terjemahan boleh dilewati.
//! Backend terjemahan asli ([`CTranslate2Translator`]) tersedia bila fitur
//! `local-translate` diaktifkan.

#[cfg(feature = "local-translate")]
mod ct2;

#[cfg(feature = "local-translate")]
pub use ct2::CTranslate2Translator;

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
