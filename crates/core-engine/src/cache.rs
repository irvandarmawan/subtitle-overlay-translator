//! Cache dua tingkat untuk subtitle.
//!
//! [`SubtitleCache`] menyimpan teks, terjemahan, dan hash pixel terakhir agar
//! frame duplikat dapat dilewati tanpa menjalankan OCR maupun terjemahan.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// Jumlah maksimum sampel byte yang diambil saat menghitung hash pixel.
const MAX_SAMPLES: usize = 4096;

/// Cache hasil pemrosesan subtitle terakhir.
#[derive(Debug, Clone, Default)]
pub struct SubtitleCache {
    last_text: String,
    last_translation: String,
    last_pixel_hash: u64,
    initialized: bool,
}

impl SubtitleCache {
    /// Membuat cache kosong dengan status belum terinisialisasi.
    pub fn new() -> Self {
        Self {
            last_text: String::new(),
            last_translation: String::new(),
            last_pixel_hash: 0,
            initialized: false,
        }
    }

    /// Menghitung hash pixel berbasis sampling untuk kecepatan.
    ///
    /// Setiap byte ke-`N` diambil dengan `N = max(1, pixels.len() / 4096)`,
    /// lalu di-hash menggunakan [`DefaultHasher`].
    pub fn compute_pixel_hash(pixels: &[u8]) -> u64 {
        let step = std::cmp::max(1, pixels.len() / MAX_SAMPLES);
        let mut hasher = DefaultHasher::new();
        pixels.iter().step_by(step).for_each(|b| b.hash(&mut hasher));
        hasher.finish()
    }

    /// Menentukan apakah frame berubah dibanding hash terakhir.
    ///
    /// Selalu `true` bila cache belum terinisialisasi.
    pub fn is_frame_changed(&self, pixel_hash: u64) -> bool {
        !self.initialized || self.last_pixel_hash != pixel_hash
    }

    /// Menentukan apakah teks berbeda dibanding teks terakhir.
    ///
    /// Selalu `true` bila cache belum terinisialisasi.
    pub fn is_text_changed(&self, new_text: &str) -> bool {
        !self.initialized || self.last_text != new_text
    }

    /// Memperbarui seluruh isi cache dan menandainya terinisialisasi.
    pub fn update(&mut self, text: &str, translation: &str, pixel_hash: u64) {
        self.last_text = text.to_string();
        self.last_translation = translation.to_string();
        self.last_pixel_hash = pixel_hash;
        self.initialized = true;
    }

    /// Teks asli terakhir yang tersimpan di cache.
    pub fn last_text(&self) -> &str {
        &self.last_text
    }

    /// Teks terjemahan terakhir yang tersimpan di cache.
    pub fn last_translation(&self) -> &str {
        &self.last_translation
    }
}
