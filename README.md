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
│   │   ├── examples/
│   │   │   └── ocr_demo.rs         # demo OCR end-to-end (--features rapid-ocr)
│   │   └── src/
│   │       ├── lib.rs              # re-exports + forbid(unsafe_code)
│   │       ├── types.rs            # SubtitleResult, OcrResult, EngineError
│   │       ├── config.rs           # EngineConfig
│   │       ├── ocr/mod.rs          # trait OcrEngine + MockOcrEngine
│   │       ├── ocr/rapid.rs        # RapidOcrEngine: ort + CTC decode + horizontal projection
│   │       ├── translate/mod.rs    # trait TranslatorEngine + Mock + translate_if_needed
│   │       ├── translate/ct2.rs    # CTranslate2Translator: ct2rs + OPUS-MT
│   │       ├── cache.rs            # SubtitleCache: pixel-hash + text dedup
│   │       └── pipeline.rs         # Pipeline: frame → SubtitleResult
│   └── android-ffi/                # UniFFI binding untuk Kotlin
│       └── src/lib.rs              # FfiSubtitle + SubtitleTranslator
├── scripts/
│   └── download_models.sh         # download PP-OCRv4 + dictionary + ONNX Runtime
├── tests/                         # gambar uji PNG untuk demo OCR
├── models/                         # model .onnx + .so (tidak di-commit, via download_models.sh)
├── android/                        # app Android (Kotlin)
│   ├── app/
│   │   ├── build.gradle.kts        # namespace com.subtitleoverlay, minSdk 29
│   │   ├── proguard-rules.pro      # keep JNA + uniffi.subtitle_ffi
│   │   └── src/main/
│   │       ├── AndroidManifest.xml # FOREGROUND_SERVICE_MEDIA_PROJECTION + SYSTEM_ALERT_WINDOW
│   │       ├── java/com/subtitleoverlay/
│   │       │   ├── MainActivity.kt          # UI: pilih bahasa, start/stop
│   │       │   ├── ScreenCaptureService.kt  # MediaProjection + ImageReader + crop 15%
│   │       │   ├── OverlayService.kt        # blur subtitle asli + render terjemahan
│   │       │   ├── NativeBridge.kt          # wrapper UniFFI + doc generate binding
│   │       │   └── IntentKeys.kt            # konstanta Intent antar service
│   │       └── res/values/themes.xml
│   ├── settings.gradle.kts
│   ├── build.gradle.kts
│   └── gradle/wrapper/gradle-wrapper.properties
└── models/                         # model .onnx (tidak di-commit)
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
- Android NDK + `cargo-ndk` (untuk build `.so` ARM64/x86_64)

### Setup Windows (untuk build Android)

```powershell
# 1. Install Rust (stable) + target Android
rustup target add aarch64-linux-android x86_64-linux-android

# 2. Install cargo-ndk
cargo install cargo-ndk

# 3. Install Android NDK r27b+ via SDK Manager (Android Studio → SDK Tools)
#    atau pakai: sdkmanager --install "ndk;27.2.12479018"
#    Set variabel lingkungan (contoh via setx):
setx ANDROID_NDK_HOME "C:\Users\%USERNAME%\AppData\Local\Android\sdk\ndk\27.2.12479018"
setx ANDROID_NDK "C:\Users\%USERNAME%\AppData\Local\Android\sdk\ndk\27.2.12479018"
setx ANDROID_NDK_ROOT "C:\Users\%USERNAME%\AppData\Local\Android\sdk\ndk\27.2.12479018"
setx ANDROID_HOME "C:\Users\%USERNAME%\AppData\Local\Android\sdk"

# 4. (Jika perlu) Perbaiki symlink clang/clang++ di NDK agar tidak "Exec format error"
#    jalankan di PowerShell sebagai Administrator di folder:
#    %ANDROID_NDK_HOME%\toolchains\llvm\prebuilt\windows-x86_64\bin\
#    Remove-Item clang, clang++
#    New-Item -ItemType SymbolicLink -Path clang -Target aarch64-linux-android30-clang
#    New-Item -ItemType SymbolicLink -Path clang++ -Target aarch64-linux-android30-clang++

# 5. Build .so untuk kedua ABI (arm64-v8a + x86_64), fitur rapid-ocr,local-translate
#    Jalankan di root repo:
$env:CMAKE_GENERATOR = "MinGW Makefiles"
$env:CMAKE_MAKE_PROGRAM = "C:\MinGW\bin\mingw32-make.exe"
$env:CMAKE_TOOLCHAIN_FILE = "$env:ANDROID_NDK_HOME\build\cmake\android.toolchain.cmake"

cargo ndk -t arm64-v8a -P 21 -o android/src/main/jniLibs build -p android-ffi --features rapid-ocr,local-translate
cargo ndk -t x86_64 -P 21 -o android/src/main/jniLibs build -p android-ffi --features rapid-ocr,local-translate

# Hasil:
#   android/src/main/jniLibs/arm64-v8a/libsubtitle_ffi.so
#   android/src/main/jniLibs/x86_64/libsubtitle_ffi.so

# 6. Generate binding Kotlin UniFFI (butuh uniffi-bindgen v0.28.3)
#    Dari source uniffi-rs tag v0.28.3, build CLI lalu:
uniffi-bindgen generate src:android-ffi --language kotlin --out-dir android/app/src/main/java/uniffi --features rapid-ocr,local-translate --metadata-no-deps
# Hasil: android/app/src/main/java/uniffi/uniffi/subtitle_ffi/subtitle_ffi.kt

# 7. Buat android/local.properties (jika belum ada) dengan path SDK:
#    sdk.dir=C:/Users/<USERNAME>/AppData/Local/Android/sdk

# 8. Build APK debug:
cd android
./gradlew assembleDebug
# Hasil APK: android/app/build/outputs/apk/debug/app-debug.apk

# 9. (Opsional) Commit & push semua perbaikan build:
git commit -m "Fix Android build"
git push origin main
```

> **Catatan Windows:** `cargo-ndk` / `cmake` di Windows perlu `CMAKE_GENERATOR="MinGW Makefiles"` dan `CMAKE_MAKE_PROGRAM` yang menunjuk ke `mingw32-make.exe`. Jika build gagal karena `/EHsc` flag dari clang++, pastikan patch di `ct2rs-0.9.22/build.rs` hanya menerapkan `/EHsc` saat `CARGO_CFG_TARGET_ENV=="msvc"`.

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

> **Catatan:** `local-translate` butuh `cmake` terinstall (`ct2rs` → `sentencepiece-sys`).
> Install dengan `sudo apt install cmake` sebelum build.

## Demo OCR End-to-End

Validasi pipeline OCR dengan model PP-OCRv4 asli pada gambar uji:

```bash
# 1. Download model + ONNX Runtime (~27MB total)
./scripts/download_models.sh

# 2. Jalankan demo pada gambar uji
cargo run --example ocr_demo --features rapid-ocr -- tests/test_frame.png models
```

Output:

```
Image:   tests/test_frame.png (1280x720)
Crop:    1280x108 (bottom 15%)
OCR:     "HelloWorld"  confidence=0.9254
Timing:  init=130ms  ocr=269ms  total=399ms
```

Hasil pengujian pada semua gambar uji:

| Gambar | Ukuran | Hasil OCR | Confidence |
|---|---|---|---|
| test_text.png | 640x100 | `HelloWorld` ✅ | 0.9563 |
| test_wide640.png | 640x108 | `HelloWorld` ✅ | 0.9497 |
| test_wide.png | 1280x108 | `HelloWorld` ✅ | 0.9254 |
| test_frame.png | 1280x720 (crop 108) | `HelloWorld` ✅ | 0.9254 |

> Threshold deteksi teks bersifat **dinamis** (`mean + 0.5×stdev` dari skor
> variasi semua baris), menyesuaikan diri dengan lebar frame. Threshold fixed
> sebelumnya gagal pada gambar lebar (1280px) karena rata-rata variance
> ter-dilute oleh banyak pixel background.

## Demo Translasi End-to-End (EN→ID)

Setelah mengunduh model OPUS‑MT, pipeline dapat mengubah teks OCR menjadi bahasa Indonesia.

```bash
# 1. Unduh model terjemahan (~78 MB)
./scripts/download_translation_model.sh

# 2. Jalankan demo OCR + terjemahan (aktifkan fitur local-translate)
cargo run --example ocr_demo --features rapid-ocr,local-translate -- tests/test_frame.png models
```

Output contoh (terjemahan dapat bervariasi):

```
Image:   tests/test_frame.png (1280x720)
Crop:    1280x108 (bottom 15%)
OCR:     "HelloWorld"  confidence=0.9254
Translate: "Halo dunia"  confidence=0.88
Timing:  init=130ms  ocr=269ms  translate=85ms  total=484ms
```

> **Catatan:** `local-translate` membutuhkan `cmake` (sudah terpasang) dan model
> terjemahan di folder `models/translate`. Jika folder belum ada, jalankan
> `scripts/download_translation_model.sh` sebelum build.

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

## App Android

```
android/
├── settings.gradle.kts             rootProject.name = "SubtitleOverlayTranslator"
├── build.gradle.kts                AGP 8.5.2 + Kotlin 1.9.24
├── gradle.properties
├── gradle/wrapper/gradle-wrapper.properties   Gradle 8.7
└── app/
    ├── build.gradle.kts            namespace com.subtitleoverlay, minSdk 29, arm64-v8a + x86_64
    ├── proguard-rules.pro          keep JNA + uniffi.subtitle_ffi
    └── src/main/
        ├── AndroidManifest.xml     FOREGROUND_SERVICE_MEDIA_PROJECTION + SYSTEM_ALERT_WINDOW (tanpa RECORD_AUDIO)
        ├── java/com/subtitleoverlay/
        │   ├── IntentKeys.kt       konstanta Intent antar service
        │   ├── MainActivity.kt     UI programmatik: spinner bahasa, start/stop, cek izin
        │   ├── ScreenCaptureService.kt   MediaProjection → ImageReader RGBA_8888 → crop 15% bawah → NativeBridge
        │   ├── OverlayService.kt   overlay #CC000000 + TextView putih, TYPE_APPLICATION_OVERLAY
        │   └── NativeBridge.kt     wrapper UniFFI + doc cara generate binding
        └── res/values/themes.xml
```

### Build app

```bash
# 1. Build .so untuk Android (butuh NDK + cargo-ndk)
export ANDROID_NDK_HOME=$HOME/Android/Sdk/ndk/<version>
cargo ndk -t arm64-v8a -t x86_64 \
  -o android/app/src/main/jniLibs \
  build --release -p android-ffi

# 2. Generate binding Kotlin (lihat doc comment di NativeBridge.kt)
cargo run --bin uniffi-bindgen -- generate \
  --library android/app/src/main/jniLibs/arm64-v8a/libsubtitle_ffi.so \
  --language kotlin \
  --out-dir android/app/src/main/java

# 3. Buka folder android/ di Android Studio → Sync → Run
```

## Roadmap

- [x] Scaffold Rust core (pipeline, cache, mock backend)
- [x] UniFFI bindings untuk Kotlin
- [x] App Android (Kotlin): MediaProjection + Overlay + ScreenCaptureService
- [x] Implementasi RapidOCR backend (`ort` + ONNX) — CTC decode, horizontal projection
- [x] Implementasi OPUS-MT backend (`ct2rs`) — CTranslate2 translate_batch
- [x] Validasi end-to-end OCR — PP-OCRv4, 4 gambar uji, dynamic threshold fix
- [ ] Profiling performa di device ARM64
- [ ] Auto-detect subtitle region (opsional)

## Lisensi

MIT OR Apache-2.0
