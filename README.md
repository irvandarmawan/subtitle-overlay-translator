# Subtitle Overlay Translator 📺→🔍→🌐

Penerjemah subtitle **realtime 100% offline** untuk Android. Menangkap frame layar, membaca teks subtitle hardcoded via OCR, menerjemahkan secara lokal, lalu menumpulkan (blur) subtitle asli dan menampilkan terjemahan di atasnya.

```
Frame layar (MediaProjection)
  │  crop bottom 10-15%
  ▼
┌─────────────┐   pixel-hash    ┌───────┐   text-dedup   ┌───────────┐
│ Pixel Cache  │ ──sama? skip──▶ │  OCR  │ ──sama? skip─▶ │ Translate │
└─────────────┘                 └───────┘                └───────────┘
                                                                  │
                                            SubtitleResult ◀──────┘
                                            (changed, original, translated)
```

## Kenapa bukan audio?

Project sebelumnya ([`rust-live-translator`](https://github.com/irvandarmawan/rust-live-translator)) memakai pipeline audio → VAD → STT → translate. Bottleneck STT (Whisper/SenseVoice) menyebabkan latensi 500ms–2s di Android.

Project ini mengganti stage terberat dengan **OCR pada region kecil** (bawah 10-15% frame), yang 10–100x lebih cepat. Ditambah **caching dua tingkat** (pixel hash + text dedup), latensi praktis nol setelah first frame per subtitle.

| Aspek | Audio (lama) | Image (ini) |
|---|---|---|
| Bottleneck | STT (500ms+) | OCR region kecil (~15-30ms) |
| Caching | Tidak bisa | Pixel hash + text dedup |
| Model size | 31–570 MB | ~10–50 MB |
| Akurasi input | STT pada noise = sulit | OCR pada teks subtitle = >95% |

## Struktur Workspace

```
subtitle-overlay-translator/
├── Cargo.toml                      # workspace root (resolver = "2")
├── crates/
│   ├── core-engine/                # mesin inti Rust
│   │   └── src/
│   │       ├── lib.rs              # re-exports + doc pipeline
│   │       ├── types.rs            # SubtitleResult, OcrResult, EngineError
│   │       ├── config.rs           # EngineConfig
│   │       ├── ocr/mod.rs          # trait OcrEngine + MockOcrEngine
│   │       ├── translate/mod.rs    # trait TranslatorEngine + Mock + translate_if_needed
│   │       ├── cache.rs            # SubtitleCache: pixel-hash + text dedup
│   │       └── pipeline.rs         # Pipeline: frame → SubtitleResult
│   └── android-ffi/                # UniFFI binding untuk Kotlin
│       └── src/lib.rs              # FfiSubtitle + SubtitleTranslator
├── models/                         # model .onnx (tidak di-commit)
└── android/                        # app Android (Kotlin) — fase berikutnya
```

## Arsitektur Pipeline

### Two-Level Cache

| Level | Cek | Skip | Efek |
|---|---|---|---|
| 1. Pixel hash | `compute_pixel_hash(pixels)` vs cache | Frame identik → skip OCR + translate | ~1ms per frame |
| 2. Text dedup | OCR text vs cache | Text sama (frame bedah tapi text sama) → skip translate | Hemat inferensi terjemahan |

### Alur `process_frame()`

1. Hitung pixel hash (sampling-based, ~1ms)
2. **Level 1:** hash sama? → return cache, skip semua
3. Frame berubah → jalankan OCR
4. Confidence < minimum atau text kosong? → update cache kosong, return
5. **Level 2:** text berubah? → translate
6. Text tidak berubah? → reuse translation cache
7. Update cache, return `SubtitleResult`

### Estimasi performa (Android)

| Tahap | First frame per subtitle | Frame berikutnya (cache hit) |
|---|---|---|
| Screen capture (Kotlin) | ~50ms | ~50ms |
| Pixel diff (Rust) | ~1ms | ~1ms |
| OCR (RapidOCR via `ort`) | ~15-30ms | skip |
| Translate (OPUS-MT via `ct2rs`) | ~50-100ms | skip |
| **Total** | **~115-180ms** | **~51ms** |

## Prasyarat

- **Rust** stable 1.80+: <https://rustup.rs>
- Android NDK + `cargo-ndk` (untuk build `.so` ARM64)

## Setup Cepat

```bash
git clone https://github.com/irvandarmawan/subtitle-overlay-translator.git
cd subtitle-overlay-translator

# Build & test default (mock backend, tanpa model)
cargo build
cargo test
```

### Pilih Feature

Semua backend AI bersifat **opsional**. Default hanya `mock-ai`.

| Feature | Backend | Dependensi |
|---|---|---|
| `mock-ai` (default) | OCR/terjemahan dummy | — |
| `rapid-ocr` | RapidOCR via ONNX Runtime | `ort` |
| `local-translate` | OPUS-MT / NLLB via CTranslate2 | `ct2rs` |

```bash
# OCR RapidOCR + terjemahan lokal
cargo build --features rapid-ocr,local-translate
```

## API Rust (core-engine)

```rust
use core_engine::{EngineConfig, Pipeline};

let config = EngineConfig {
    target_lang: "id".into(),
    source_lang: "en".into(),
    ..Default::default()
};

let mut pipeline = Pipeline::new(config);

// pixels = RGBA, 4 bytes/pixel, row-major
let result = pipeline.process_frame(&pixels, width, height)?;

if result.changed {
    println!("Original: {}", result.original_text);
    println!("Translated: {}", result.translated_text);
}
```

## API UniFFI (untuk Kotlin)

```kotlin
val translator = SubtitleTranslator(
    targetLang = "id",
    sourceLang = "en",
    modelDir = filesDir.absolutePath + "/models"
)

val result = translator.processFrame(pixels, width, height)

if (result.changed) {
    overlayService.blurSubtitleRegion()
    overlayService.renderText(result.translatedText)
}
```

## Roadmap

- [x] Scaffold Rust core (pipeline, cache, mock backend)
- [x] UniFFI bindings untuk Kotlin
- [ ] Implementasi RapidOCR backend (`ort` + ONNX)
- [ ] Implementasi OPUS-MT backend (`ct2rs`)
- [ ] App Android (Kotlin): MediaProjection + Overlay
- [ ] Profiling performa di device ARM64
- [ ] Auto-detect subtitle region (opsional)

## Lisensi

MIT OR Apache-2.0
