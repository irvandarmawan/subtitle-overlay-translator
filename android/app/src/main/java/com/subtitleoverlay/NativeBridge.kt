package com.subtitleoverlay

import android.util.Log
import uniffi.subtitle_ffi.FfiSubtitle
import uniffi.subtitle_ffi.SubtitleTranslator

/**
 * Wrapper tipis di atas binding UniFFI dari crate `crates/android-ffi`.
 *
 * Binding Kotlin **tidak** ikut di-commit; ia di-generate oleh `uniffi-bindgen`
 * dari `.so`/library hasil build Rust. Ikuti langkah berikut sebelum build
 * pertama:
 *
 * ```bash
 * # 1. Build .so untuk Android
 * export ANDROID_NDK_HOME=$HOME/Android/Sdk/ndk/<version>
 * cargo ndk -t arm64-v8a -t x86_64 \
 *   -o android/app/src/main/jniLibs \
 *   build --release -p android-ffi
 *
 * # 2. Generate binding Kotlin
 * cargo install uniffi_bindgen --version 0.28
 * # ATAU jalankan via cargo dari source uniffi 0.28:
 * # cargo run --bin uniffi-bindgen -- generate \
 * #   --library android/app/src/main/jniLibs/arm64-v8a/libsubtitle_ffi.so \
 * #   --language kotlin \
 * #   --out-dir android/app/src/main/java
 *
 * # Hasil: android/app/src/main/java/uniffi/subtitle_ffi/subtitle_ffi.kt
 * ```
 *
 * Setelah langkah 2, file ini langsung bisa di-compile di Android Studio.
 * Selama binding belum ada, [isAvailable] = `false` dan UI menampilkan pesan
 * "Native library belum di-build" (tanpa crash).
 */
object NativeBridge {

    private const val TAG = "NativeBridge"

    /**
     * `true` bila binding UniFFI berhasil dimuat.
     *
     * Saat binding belum di-generate, `NoClassDefFoundError` dilempar pada
     * pemanggilan pertama; kita tangkap agar UI tetap bisa tampil.
     */
    val isAvailable: Boolean by lazy {
        try {
            // Memicu pemuatan kelas binding UniFFI secara lazy.
            SubtitleTranslator::class.java.name
            true
        } catch (t: Throwable) {
            Log.w(TAG, "Binding UniFFI belum tersedia: ${t.message}")
            false
        }
    }

    /** Instance penerjemah aktif, atau `null` bila belum diinisialisasi. */
    var translator: SubtitleTranslator? = null

    /**
     * Inisialisasi pipeline offline.
     *
     * @param targetLang kode bahasa tujuan ISO-639-1 (`"id"`, `"en"`, …).
     * @param sourceLang kode bahasa sumber (`"auto"` untuk deteksi otomatis).
     * @param modelDir folder model lokal (mis. `context.filesDir/models`).
     * @return `true` bila [SubtitleTranslator] berhasil dibuat.
     */
    fun init(targetLang: String, sourceLang: String, modelDir: String): Boolean {
        return try {
            // Lepas instance lama lebih dulu agar native resource tidak bocor.
            shutdown()
            translator = SubtitleTranslator(targetLang, sourceLang, modelDir)
            true
        } catch (t: Throwable) {
            Log.e(TAG, "Gagal membuat SubtitleTranslator: ${t.message}", t)
            translator = null
            false
        }
    }

    /**
     * Proses satu frame RGBA (kontigu, tanpa padding) menjadi subtitle.
     *
     * UniFFI memetakan `Vec<u8>` Rust menjadi `List<UByte>` Kotlin, jadi
     * `ByteArray` dikonversi ke `List<UByte>` dengan `toUByte()` agar nilai
     * tetap benar (tanpa memperluas tanda ke negatif).
     *
     * @param pixels byte RGBA mentah sepanjang `width * height * 4`.
     * @param width lebar region dalam piksel.
     * @param height tinggi region dalam piksel.
     * @return [FfiSubtitle] hasil OCR + terjemahan, atau `null` bila gagal.
     */
    fun processFrame(pixels: ByteArray, width: Int, height: Int): FfiSubtitle? {
        val active = translator ?: return null
        return try {
            active.processFrame(
                pixels.toUByteList(),
                width.toUInt(),
                height.toUInt(),
            )
        } catch (t: Throwable) {
            Log.w(TAG, "processFrame error: ${t.message}", t)
            null
        }
    }

    /** Matikan pipeline & lepas resource native. Aman dipanggil berulang. */
    fun shutdown() {
        val active = translator ?: return
        translator = null
        runCatching { active.release() }
            .onFailure { Log.w(TAG, "release error: ${it.message}") }
    }

    /** Konversi cepat `ByteArray` → `List<UByte>` (tanpa interpretasi tanda). */
    private fun ByteArray.toUByteList(): List<UByte> {
        val out = ArrayList<UByte>(size)
        for (b in this) out.add(b.toUByte())
        return out
    }
}
