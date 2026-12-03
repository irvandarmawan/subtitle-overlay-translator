package com.subtitleoverlay

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.util.TypedValue
import android.view.View
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Spinner
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat

/**
 * Activity utama:
 *  - minta izin `SYSTEM_ALERT_WINDOW` & `POST_NOTIFICATIONS`;
 *  - minta izin `MediaProjection` (dialog sistem) saat Start ditekan;
 *  - pilih bahasa target (`id`/`en`/`ja`/`ko`/`zh`) dan sumber
 *    (`auto`/`en`/`ja`/`ko`/`zh`);
 *  - tombol Start/Stop yang mengendalikan [ScreenCaptureService]
 *    (+ [OverlayService]).
 *
 * UI dibuat secara programatik (tanpa layout XML) agar kerangka proyek ringkas.
 */
class MainActivity : AppCompatActivity() {

    // Kode bahasa target — HARUS cocok dengan kode ISO-639-1 yang dipahami engine.
    private val targetLanguages = listOf("id", "en", "ja", "ko", "zh")

    // Kode bahasa sumber; `auto` = deteksi otomatis.
    private val sourceLanguages = listOf("auto", "en", "ja", "ko", "zh")

    private lateinit var targetSpinner: Spinner
    private lateinit var sourceSpinner: Spinner
    private lateinit var startButton: Button
    private lateinit var permissionStatus: TextView

    @Volatile
    private var capturing = false

    // --- MediaProjection consent -------------------------------------------------
    private val projectionLauncher =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            val data = result.data
            if (result.resultCode == Activity.RESULT_OK && data != null) {
                launchServices(result.resultCode, data)
            }
        }

    // --- Runtime permission (POST_NOTIFICATIONS) ----------------------------------
    private val permissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            refreshPermissionStatus()
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(buildContentView())
        refreshPermissionStatus()

        if (!NativeBridge.isAvailable) {
            // Binding UniFFI belum di-generate — beri tahu developer, jangan crash.
            permissionStatus.text =
                "⚠️ Native library belum di-build. Jalankan uniffi-bindgen (lihat NativeBridge.kt)."
        }
    }

    // =========================================================================
    // UI programatik
    // =========================================================================

    private fun buildContentView(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(32), dp(24), dp(24))
        }

        root.addView(
            TextView(this).apply {
                text = "Subtitle Overlay"
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 24f)
            },
        )
        root.addView(
            TextView(this).apply {
                text = "Terjemahan subtitle realtime dari layar — 100% offline."
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                setPadding(0, dp(4), 0, dp(24))
            },
        )

        root.addView(TextView(this).apply { text = "Bahasa tujuan:" })
        targetSpinner = Spinner(this).apply {
            adapter = ArrayAdapter(
                this@MainActivity,
                android.R.layout.simple_spinner_dropdown_item,
                targetLanguages,
            )
            setPadding(0, dp(8), 0, dp(16))
        }
        root.addView(targetSpinner, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT,
        ))

        root.addView(TextView(this).apply { text = "Bahasa sumber:" })
        sourceSpinner = Spinner(this).apply {
            adapter = ArrayAdapter(
                this@MainActivity,
                android.R.layout.simple_spinner_dropdown_item,
                sourceLanguages,
            )
            setPadding(0, dp(8), 0, dp(16))
        }
        root.addView(sourceSpinner, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT,
        ))

        permissionStatus = TextView(this).apply {
            setPadding(0, dp(12), 0, dp(12))
        }
        root.addView(permissionStatus)

        root.addView(Button(this).apply {
            text = "Beri Izin Overlay"
            setOnClickListener { requestOverlayPermission() }
        })
        root.addView(Button(this).apply {
            text = "Beri Izin Notifikasi"
            setOnClickListener { requestRuntimePermissions() }
        })

        startButton = Button(this).apply {
            text = "Start"
            setOnClickListener {
                if (capturing) stopCapture() else requestMediaProjection()
            }
        }
        root.addView(startButton)

        return ScrollView(this).apply { addView(root) }
    }

    // =========================================================================
    // Izin
    // =========================================================================

    private fun requestOverlayPermission() {
        if (canDrawOverlay()) {
            refreshPermissionStatus()
            return
        }
        // Membuka layar setelan "Draw over other apps" untuk paket ini.
        startActivity(
            Intent(
                Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                Uri.parse("package:$packageName"),
            ),
        )
    }

    private fun requestRuntimePermissions() {
        // Tidak ada RECORD_AUDIO — aplikasi ini hanya menangkap gambar layar.
        val perms = mutableListOf<String>()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            perms += Manifest.permission.POST_NOTIFICATIONS
        }
        if (perms.isNotEmpty()) {
            permissionLauncher.launch(perms.toTypedArray())
        } else {
            refreshPermissionStatus()
        }
    }

    private fun canDrawOverlay(): Boolean = Settings.canDrawOverlays(this)

    private fun hasPermission(permission: String): Boolean =
        ContextCompat.checkSelfPermission(this, permission) == PackageManager.PERMISSION_GRANTED

    private fun refreshPermissionStatus() {
        val overlay = canDrawOverlay()
        val notifOk =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
                hasPermission(Manifest.permission.POST_NOTIFICATIONS)
        val native = NativeBridge.isAvailable

        permissionStatus.text = buildString {
            append(if (overlay) "✅" else "❌").append(" Overlay\n")
            append(if (notifOk) "✅" else "❌").append(" Notifikasi\n")
            append(if (native) "✅" else "❌").append(" Native library")
        }
    }

    // =========================================================================
    // Start / Stop
    // =========================================================================

    private fun requestMediaProjection() {
        // 1. Prasyarat: izin overlay. Bila kurang, arahkan user dulu.
        if (!canDrawOverlay()) {
            refreshPermissionStatus()
            requestOverlayPermission()
            return
        }

        // 2. Native library harus tersedia sebelum menangkap layar.
        if (!NativeBridge.isAvailable) {
            permissionStatus.text =
                "⚠️ Native library belum di-build. Jalankan uniffi-bindgen (lihat NativeBridge.kt)."
            return
        }

        // 3. Minta izin MediaProjection lewat dialog sistem.
        val manager = getSystemService(MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
        projectionLauncher.launch(manager.createScreenCaptureIntent())
    }

    private fun launchServices(resultCode: Int, projectionData: Intent) {
        val targetLang = targetSpinner.selectedItem as String
        val sourceLang = sourceSpinner.selectedItem as String

        // 1. Tampilkan overlay lebih dulu agar subtitle langsung terlihat.
        OverlayService.start(this)

        // 2. Jalankan foreground service penangkap layar + pipeline.
        val startIntent = ScreenCaptureService.newStartIntent(
            this,
            resultCode,
            projectionData,
            targetLang,
            sourceLang,
        )
        ContextCompat.startForegroundService(this, startIntent)

        capturing = true
        startButton.text = "Stop"
    }

    private fun stopCapture() {
        // Kirim action STOP agar `stopEverything()` (lepas VirtualDisplay/
        // ImageReader/MediaProjection/engine) benar-benar berjalan;
        // `stopService` biasa akan melewatinya.
        val stopIntent = Intent(this, ScreenCaptureService::class.java)
            .setAction(IntentKeys.ACTION_STOP)
        runCatching { startService(stopIntent) }
            .onFailure { stopService(Intent(this, ScreenCaptureService::class.java)) }
        OverlayService.stop(this)
        NativeBridge.shutdown()
        capturing = false
        startButton.text = "Start"
        refreshPermissionStatus()
    }

    override fun onResume() {
        super.onResume()
        // Status overlay bisa berubah setelah kembali dari layar setelan.
        if (::permissionStatus.isInitialized) refreshPermissionStatus()
    }

    private fun dp(value: Int): Int =
        TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP,
            value.toFloat(),
            resources.displayMetrics,
        ).toInt()
}
