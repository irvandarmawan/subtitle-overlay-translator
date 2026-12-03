// =============================================================================
// Subtitle Overlay Translator — Module :app
// -----------------------------------------------------------------------------
// Aplikasi pembungkus untuk engine offline di `crates/android-ffi`.
//
// Library native `libsubtitle_ffi.so` (dibangun via `cargo ndk`, lihat
// NativeBridge.kt) harus tersedia di `src/main/jniLibs/<abi>/`. JNA memuatnya
// secara otomatis lewat kode yang di-generate UniFFI.
// =============================================================================

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.subtitleoverlay"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.subtitleoverlay"
        // Android 10+ dibutuhkan untuk MediaProjection capture.
        minSdk = 29
        targetSdk = 34
        versionCode = 1
        versionName = "0.1.0"

        // Hanya ABI yang di-build oleh `cargo ndk` yang ikut terpaket:
        // arm64 untuk device, x86_64 untuk emulator.
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    // Jangan kompres library native (.so) — dibutuhkan JNA saat runtime.
    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

dependencies {
    val coroutinesVersion = "1.8.1"

    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("com.google.android.material:material:1.12.0")

    // JNA: dibutuhkan oleh binding UniFFI (mode `aar` agar .so JNA ikut terpaket).
    implementation("net.java.dev.jna:jna:5.14.0@aar")

    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:$coroutinesVersion")
}
