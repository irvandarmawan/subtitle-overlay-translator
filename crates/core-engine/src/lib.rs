//! # core-engine
//!
//! Mesin inti penerjemah subtitle gambar realtime 100% offline untuk Android.
//! Konsep: ambil area subtitle dari frame video, kenali teksnya dengan OCR,
//! terjemahkan, lalu kirim hasilnya ke lapisan overlay (blur + teks).
//!
//! ## Alur pipeline
//!
//! ```text
//! Frame (RGBA) → [Pixel Cache] → [OCR] → [Text Cache] → [Translate] → SubtitleResult
//! ```
//!
//! - **Pixel Cache** melewati OCR sepenuhnya bila frame tidak berubah.
//! - **Text Cache** memakai ulang terjemahan bila teks OCR sama.
//! - **Translate** dilewati untuk teks kosong atau bahasa sumber = tujuan.
//!
//! Pada fase scaffold ini, backend OCR dan terjemahan masih berupa mock.
//! Backend nyata (RapidOCR, CTranslate2) disediakan sebagai stub di balik
//! feature flag `rapid-ocr` dan `local-translate`.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod cache;
pub mod config;
pub mod ocr;
pub mod pipeline;
pub mod translate;
pub mod types;

pub use config::EngineConfig;
pub use ocr::{MockOcrEngine, OcrEngine, OcrResult};
pub use pipeline::Pipeline;
pub use translate::{translate_if_needed, MockTranslatorEngine, TranslatorEngine};
pub use types::{EngineError, SubtitleResult};

/// Versi crate ini, diambil dari metadata `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
