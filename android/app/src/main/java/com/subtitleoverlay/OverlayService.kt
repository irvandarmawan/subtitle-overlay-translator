package com.subtitleoverlay

import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.os.IBinder
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.content.ContextCompat

/**
 * Service yang menampilkan subtitle terjemahan mengapung (floating) selalu di
 * atas aplikasi lain menggunakan `WindowManager` + `TYPE_APPLICATION_OVERLAY`.
 *
 * Struktur overlay: sebuah blok hitam semi-transparan yang menutupi subtitle
 * asli (efek "blur"), dengan [TextView] terjemahan di atasnya.
 *
 * Subtitle diterima dari [ScreenCaptureService] lewat broadcast
 * (`IntentKeys.ACTION_SUBTITLE`). Overlay bersifat *non-interaktif*
 * (`FLAG_NOT_FOCUSABLE | FLAG_NOT_TOUCHABLE`) sehingga tidak mencuri sentuhan.
 */
class OverlayService : Service() {

    private lateinit var windowManager: WindowManager
    private var overlayView: View? = null

    private var receiverRegistered = false

    /** Container vertikal: blok penutup subtitle asli + teks terjemahan. */
    private val overlayContainer = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setBackgroundColor(Color.parseColor("#CC000000")) // semi-transparan hitam
        setPadding(dp(16), dp(8), dp(16), dp(8))
        gravity = Gravity.CENTER_HORIZONTAL
    }

    /** Teks terjemahan (putih, center, maksimal 3 baris). */
    private val translatedTextView = TextView(this).apply {
        setTextColor(Color.WHITE)
        textSize = 16f
        typeface = Typeface.SANS_SERIF
        gravity = Gravity.CENTER
        maxLines = 3
        setPadding(dp(8), dp(8), dp(8), dp(8))
        setShadowLayer(4f, 0f, 2f, Color.BLACK)
    }

    private val subtitleReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            when (intent?.action) {
                IntentKeys.ACTION_SUBTITLE -> {
                    val translated = intent.getStringExtra(IntentKeys.EXTRA_TRANSLATED).orEmpty()
                    showSubtitle(translated)
                }
                IntentKeys.ACTION_CAPTURE_STOPPED -> hideOverlay()
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        addOverlayView()

        val filter = IntentFilter().apply {
            addAction(IntentKeys.ACTION_SUBTITLE)
            addAction(IntentKeys.ACTION_CAPTURE_STOPPED)
        }
        ContextCompat.registerReceiver(
            this,
            subtitleReceiver,
            filter,
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        receiverRegistered = true
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int = START_STICKY

    // =========================================================================
    // View overlay
    // =========================================================================

    private fun addOverlayView() {
        if (overlayView != null) return

        overlayContainer.addView(
            translatedTextView,
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            ),
        )

        // minSdk 29 → TYPE_APPLICATION_OVERLAY selalu tersedia.
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.MATCH_PARENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            // Non-fokus & non-touch: sentuhan tembus ke aplikasi di bawahnya.
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE,
            PixelFormat.TRANSLUCENT,
        ).apply {
            // Menempel di bawah layar agar menutupi posisi subtitle asli.
            gravity = Gravity.BOTTOM
        }

        try {
            windowManager.addView(overlayContainer, params)
            overlayView = overlayContainer
            // Overlay default tersembunyi; muncul saat subtitle pertama tiba.
            overlayContainer.visibility = View.GONE
        } catch (t: Throwable) {
            // Umumnya `BadTokenException` bila izin overlay belum diberikan.
            android.util.Log.e(TAG, "Gagal menambah overlay: ${t.message}")
            stopSelf()
        }
    }

    /** Tampilkan teks terjemahan; sembunyikan overlay bila kosong. */
    private fun showSubtitle(translated: String) {
        val container = overlayView ?: return
        if (translated.isBlank()) {
            container.visibility = View.GONE
            return
        }
        translatedTextView.text = translated
        container.visibility = View.VISIBLE
    }

    private fun hideOverlay() {
        overlayView?.visibility = View.GONE
    }

    private fun dp(value: Int): Int =
        TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP,
            value.toFloat(),
            resources.displayMetrics,
        ).toInt()

    // =========================================================================
    // Lifecycle
    // =========================================================================

    override fun onDestroy() {
        if (receiverRegistered) {
            runCatching { unregisterReceiver(subtitleReceiver) }
            receiverRegistered = false
        }
        overlayView?.let { view ->
            runCatching { windowManager.removeView(view) }
        }
        overlayView = null
        super.onDestroy()
    }

    companion object {
        private const val TAG = "OverlayService"

        /** Mulai menampilkan overlay (service biasa, bukan foreground). */
        fun start(context: Context) {
            context.startService(Intent(context, OverlayService::class.java))
        }

        /** Hentikan overlay & lepas tampilan. */
        fun stop(context: Context) {
            context.stopService(Intent(context, OverlayService::class.java))
        }
    }
}
