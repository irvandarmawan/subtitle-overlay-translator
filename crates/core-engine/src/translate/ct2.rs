//! Backend terjemahan **CTranslate2** berbasis crate `ct2rs`.
//!
//! Modul ini mengimplementasikan [`CTranslate2Translator`], yaitu backend
//! terjemahan neural asli yang menjalankan model hasil konversi CTranslate2
//! (misalnya OPUS-MT atau NLLB) langsung di perangkat. Seluruh proses berjalan
//! offline.
//!
//! # Tata letak model
//!
//! `model_dir` harus berupa direktori model CTranslate2 yang berisi:
//!
//! ```text
//! model_dir/
//! ├── model.bin                 # bobot model hasil konversi
//! ├── config.json               # konfigurasi model (wajib oleh CTranslate2)
//! ├── source.spm                # tokenizer SentencePiece sisi sumber (OPUS-MT)
//! ├── target.spm                # tokenizer SentencePiece sisi target (OPUS-MT)
//! └── tokenizer_config.json     # konfigurasi tokenizer
//! ```
//!
//! # Cara mengonversi model
//!
//! Model Hugging Face (mis. OPUS-MT) perlu dikonversi lebih dulu ke format
//! CTranslate2:
//!
//! ```text
//! ct2-transformers-model --model Helsinki-NLP/opus-mt-en-id --output_dir model_dir/
//! ```
//!
//! # Catatan build
//!
//! `ct2rs` membungkus pustaka C++ CTranslate2 sehingga **memerlukan `cmake`**
//! saat kompilasi (dan toolchain C++ yang sesuai). Fitur `local-translate`
//! karenanya hanya dapat di-build pada mesin yang memiliki `cmake`.

use std::path::PathBuf;

use ct2rs::tokenizers::auto::Tokenizer;
use ct2rs::{Config, TranslationOptions, Translator};

use crate::translate::TranslatorEngine;
use crate::types::EngineError;

/// Penerjemah berbasis CTranslate2.
///
/// Objek ini memegang [`Translator`] `ct2rs` beserta tokenizer otomatis yang
/// dipilih dari isi direktori model (`source.spm`/`target.spm`,
/// `tokenizer_config.json`, atau `vocab.json`).
///
/// `translate_batch` pada `ct2rs` hanya memerlukan `&self`, sehingga trait
/// [`TranslatorEngine`] tetap dapat diimplementasikan dengan `&mut self`.
#[derive(Debug)]
pub struct CTranslate2Translator {
    /// Translator `ct2rs` yang sudah dimuat.
    translator: Translator<Tokenizer>,
    /// Direktori model yang dipakai (disimpan untuk diagnostik).
    model_dir: PathBuf,
}

impl CTranslate2Translator {
    /// Memuat model CTranslate2 dari `model_dir`.
    ///
    /// Langkah yang dilakukan:
    /// 1. Memastikan direktori ada dan berisi berkas `model.bin`. Bila tidak,
    ///    mengembalikan [`EngineError::ModelNotFound`].
    /// 2. Memuat model melalui [`Translator::new`] dengan [`Config`] default
    ///    (device CPU, `compute_type` default, satu replika).
    ///
    /// # Errors
    ///
    /// - [`EngineError::ModelNotFound`] bila `model.bin` tidak ditemukan.
    /// - [`EngineError::Translate`] bila CTranslate2 gagal memuat model atau
    ///   tokenizer.
    pub fn new(model_dir: impl Into<PathBuf>) -> Result<Self, EngineError> {
        let model_dir = model_dir.into();

        if !model_dir.is_dir() {
            return Err(EngineError::ModelNotFound(format!(
                "direktori model CTranslate2 tidak ditemukan: `{}`",
                model_dir.display()
            )));
        }

        let model_bin = model_dir.join("model.bin");
        if !model_bin.is_file() {
            return Err(EngineError::ModelNotFound(format!(
                "berkas `{}` tidak ditemukan (direktori model CTranslate2 harus berisi model.bin)",
                model_bin.display()
            )));
        }

        let translator = Translator::new(&model_dir, &Config::default()).map_err(|e| {
            EngineError::Translate(format!(
                "gagal memuat model CTranslate2 dari `{}`: {e}",
                model_dir.display()
            ))
        })?;

        Ok(Self {
            translator,
            model_dir,
        })
    }

    /// Direktori model yang dipakai penerjemah ini (untuk diagnostik).
    pub fn model_dir(&self) -> &std::path::Path {
        &self.model_dir
    }
}

impl TranslatorEngine for CTranslate2Translator {
    /// Menerjemahkan satu potong teks subtitle.
    ///
    /// `source_lang` dan `target_lang` tidak dipakai untuk memilih model,
    /// karena satu direktori model CTranslate2 sudah terikat pada satu pasangan
    /// bahasa (mis. `en→id`). Pemilihan pasangan bahasa dilakukan di sisi
    /// konfigurasi dengan memilih `model_dir` yang sesuai.
    fn translate(
        &mut self,
        text: &str,
        _source_lang: &str,
        _target_lang: &str,
    ) -> Result<String, EngineError> {
        if text.trim().is_empty() {
            return Ok(String::new());
        }

        let sources = [text];
        let results = self
            .translator
            .translate_batch(&sources, &TranslationOptions::default(), None)
            .map_err(|e| EngineError::Translate(e.to_string()))?;

        results
            .into_iter()
            .next()
            .map(|(translated, _score)| translated)
            .ok_or_else(|| {
                EngineError::Translate("CTranslate2 tidak mengembalikan hasil terjemahan".to_string())
            })
    }

    fn backend_name(&self) -> &'static str {
        "ctranslate2"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_missing_directory_returns_model_not_found() {
        let err = CTranslate2Translator::new("/tidak/ada/direktori/model").unwrap_err();
        match err {
            EngineError::ModelNotFound(msg) => assert!(msg.contains("direktori model")),
            other => panic!("error yang diharapkan ModelNotFound, didapat {other:?}"),
        }
    }

    #[test]
    fn test_new_missing_model_bin_returns_model_not_found() {
        let dir = std::env::temp_dir().join(format!(
            "core-engine-ct2-empty-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).expect("buat direktori sementara");

        let err = CTranslate2Translator::new(&dir).unwrap_err();
        match err {
            EngineError::ModelNotFound(msg) => assert!(msg.contains("model.bin")),
            other => panic!("error yang diharapkan ModelNotFound, didapat {other:?}"),
        }

        std::fs::remove_dir_all(&dir).ok();
    }
}
