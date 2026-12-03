//! Pipeline pemrosesan frame menjadi subtitle terjemahan.
//!
//! Alur: `Frame (RGBA) → [Pixel Cache] → [OCR] → [Text Cache] → [Translate] → SubtitleResult`.
//! Cache dua tingkat menghindari OCR berulang untuk frame identik dan
//! menghindari terjemahan berulang untuk teks identik.

use crate::cache::SubtitleCache;
use crate::config::EngineConfig;
use crate::ocr::{MockOcrEngine, OcrEngine};
use crate::translate::{translate_if_needed, MockTranslatorEngine, TranslatorEngine};
use crate::types::{EngineError, SubtitleResult};

/// Pipeline utama pengubah frame menjadi [`SubtitleResult`].
pub struct Pipeline {
    ocr: Box<dyn OcrEngine>,
    translator: Box<dyn TranslatorEngine>,
    cache: SubtitleCache,
    config: EngineConfig,
}

impl std::fmt::Debug for Pipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pipeline")
            .field("ocr", &self.ocr.backend_name())
            .field("translator", &self.translator.backend_name())
            .field("cache", &self.cache)
            .field("config", &self.config)
            .finish()
    }
}

impl Pipeline {
    /// Membuat pipeline dengan backend mock bawaan.
    pub fn new(config: EngineConfig) -> Self {
        Self::with_backends(
            Box::new(MockOcrEngine::new()),
            Box::new(MockTranslatorEngine::new()),
            config,
        )
    }

    /// Membuat pipeline dengan backend kustom (berguna untuk pengujian).
    pub fn with_backends(
        ocr: Box<dyn OcrEngine>,
        translator: Box<dyn TranslatorEngine>,
        config: EngineConfig,
    ) -> Self {
        Self {
            ocr,
            translator,
            cache: SubtitleCache::new(),
            config,
        }
    }

    /// Memproses satu frame RGBA dan mengembalikan hasil subtitle.
    ///
    /// `pixels` berformat RGBA, 4 byte per pixel, row-major.
    pub fn process_frame(
        &mut self,
        pixels: &[u8],
        width: u32,
        height: u32,
    ) -> Result<SubtitleResult, EngineError> {
        let pixel_hash = SubtitleCache::compute_pixel_hash(pixels);

        // Level 1: cache pixel — frame identik, lewati OCR + terjemahan.
        if !self.cache.is_frame_changed(pixel_hash) {
            return Ok(SubtitleResult {
                changed: false,
                original_text: self.cache.last_text().to_string(),
                translated_text: self.cache.last_translation().to_string(),
                confidence: 1.0,
                is_skipped_translation: !self.config.translate_enabled
                    || self.cache.last_text().trim().is_empty()
                    || self
                        .config
                        .source_lang
                        .eq_ignore_ascii_case(&self.config.target_lang),
            });
        }

        // Frame berubah: jalankan OCR.
        let ocr_result = self.ocr.recognize(pixels, width, height)?;

        // Hasil OCR tidak layak pakai: perlakukan sebagai frame tanpa subtitle.
        if ocr_result.confidence < self.config.ocr_confidence_min
            || ocr_result.text.trim().is_empty()
        {
            let was_empty = self.cache.last_text().is_empty();
            self.cache.update("", "", pixel_hash);
            return Ok(SubtitleResult {
                changed: !was_empty,
                original_text: String::new(),
                translated_text: String::new(),
                confidence: ocr_result.confidence,
                is_skipped_translation: true,
            });
        }

        let text = ocr_result.text;
        // Level 2: cache teks — teks sama, pakai terjemahan lama.
        let text_changed = self.cache.is_text_changed(&text);

        let (translation, skipped) = if text_changed {
            if self.config.translate_enabled {
                translate_if_needed(
                    self.translator.as_mut(),
                    &text,
                    &self.config.source_lang,
                    &self.config.target_lang,
                )?
            } else {
                (text.clone(), true)
            }
        } else {
            (self.cache.last_translation().to_string(), false)
        };

        self.cache.update(&text, &translation, pixel_hash);

        Ok(SubtitleResult {
            changed: text_changed,
            original_text: text,
            translated_text: translation,
            confidence: ocr_result.confidence,
            is_skipped_translation: skipped,
        })
    }

    /// Mematikan pipeline dan melepaskan sumber daya backend.
    ///
    /// Saat ini hanya no-op karena backend mock tidak memegang sumber daya
    /// eksternal.
    pub fn shutdown(&mut self) {
        // Tidak ada sumber daya yang perlu dilepas pada fase scaffold.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::OcrResult;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Lebar frame uji (pixel).
    const W: u32 = 8;
    /// Tinggi frame uji (pixel).
    const H: u32 = 8;

    /// Membuat buffer frame RGBA uniform dengan nilai byte tertentu.
    fn uniform_frame(value: u8) -> Vec<u8> {
        vec![value; (W * H * 4) as usize]
    }

    /// Membuat buffer frame RGBA dengan pola variasi berdasarkan nilai awal.
    fn patterned_frame(seed: u8) -> Vec<u8> {
        let len = (W * H * 4) as usize;
        (0..len)
            .map(|i| seed.wrapping_add((i as u8).wrapping_mul(3)))
            .collect()
    }

    #[test]
    fn test_first_frame_always_changed() {
        let mut pipeline = Pipeline::new(EngineConfig::default());
        let result = pipeline
            .process_frame(&patterned_frame(10), W, H)
            .expect("frame pertama harus berhasil");
        assert!(result.changed, "frame pertama harus changed = true");
        assert!(!result.original_text.is_empty());
    }

    #[test]
    fn test_same_frame_returns_cache() {
        let mut pipeline = Pipeline::new(EngineConfig::default());
        let frame = patterned_frame(42);

        let first = pipeline.process_frame(&frame, W, H).expect("frame pertama");
        assert!(first.changed);

        let second = pipeline.process_frame(&frame, W, H).expect("frame kedua");
        assert!(!second.changed, "frame identik harus changed = false");
        assert_eq!(second.original_text, first.original_text);
        assert_eq!(second.translated_text, first.translated_text);
    }

    #[test]
    fn test_different_frame_runs_ocr() {
        let mut pipeline = Pipeline::new(EngineConfig::default());

        // Dua frame non-uniform dengan distribusi nilai berbeda (255 vs 128).
        let mut frame_a = uniform_frame(255);
        frame_a[0] = 0;
        let mut frame_b = uniform_frame(128);
        frame_b[0] = 0;

        let first = pipeline.process_frame(&frame_a, W, H).expect("frame a");
        let second = pipeline.process_frame(&frame_b, W, H).expect("frame b");

        assert!(!first.original_text.is_empty());
        assert!(!second.original_text.is_empty());
        assert_ne!(
            first.original_text, second.original_text,
            "frame berbeda harus menghasilkan teks OCR berbeda"
        );
    }

    #[test]
    fn test_uniform_frame_empty_text() {
        let mut pipeline = Pipeline::new(EngineConfig::default());

        let zeros = pipeline
            .process_frame(&uniform_frame(0), W, H)
            .expect("frame 0");
        assert!(zeros.original_text.is_empty());

        let mut pipeline = Pipeline::new(EngineConfig::default());
        let ones = pipeline
            .process_frame(&uniform_frame(255), W, H)
            .expect("frame 255");
        assert!(ones.original_text.is_empty());
    }

    #[test]
    fn test_same_lang_skips_translation() {
        let config = EngineConfig {
            source_lang: "id".to_string(),
            target_lang: "id".to_string(),
            ..EngineConfig::default()
        };
        let mut pipeline = Pipeline::new(config);

        let result = pipeline
            .process_frame(&patterned_frame(1), W, H)
            .expect("frame valid");
        assert!(
            result.is_skipped_translation,
            "bahasa sama harus melewati terjemahan"
        );
        assert_eq!(result.translated_text, result.original_text);
    }

    #[test]
    fn test_different_lang_translates() {
        let config = EngineConfig {
            source_lang: "en".to_string(),
            target_lang: "id".to_string(),
            ..EngineConfig::default()
        };
        let mut pipeline = Pipeline::new(config);

        let result = pipeline
            .process_frame(&patterned_frame(3), W, H)
            .expect("frame valid");
        assert!(
            !result.is_skipped_translation,
            "bahasa berbeda harus diterjemahkan"
        );
        assert_ne!(result.translated_text, result.original_text);
    }

    #[test]
    fn test_pixel_cache_skips_ocr() {
        /// OCR mock yang menghitung berapa kali `recognize` dipanggil.
        #[derive(Debug)]
        struct CountingOcr {
            calls: Arc<AtomicUsize>,
        }

        impl OcrEngine for CountingOcr {
            fn recognize(
                &mut self,
                _pixels: &[u8],
                _width: u32,
                _height: u32,
            ) -> Result<OcrResult, EngineError> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(OcrResult {
                    text: "Halo dunia".to_string(),
                    confidence: 0.99,
                })
            }

            fn backend_name(&self) -> &'static str {
                "counting"
            }
        }

        let calls = Arc::new(AtomicUsize::new(0));
        let ocr = Box::new(CountingOcr {
            calls: Arc::clone(&calls),
        });
        let mut pipeline = Pipeline::with_backends(
            ocr,
            Box::new(MockTranslatorEngine::new()),
            EngineConfig::default(),
        );

        let frame = patterned_frame(99);
        pipeline.process_frame(&frame, W, H).expect("frame pertama");
        pipeline.process_frame(&frame, W, H).expect("frame kedua");

        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "OCR hanya boleh dipanggil sekali untuk frame identik"
        );
    }
}
