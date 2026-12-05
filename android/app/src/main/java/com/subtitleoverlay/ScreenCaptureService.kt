package com.subtitleoverlay

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.util.DisplayMetrics
import android.util.Log
import android.view.WindowManager
import androidx.core.app.NotificationCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import java.io.File

/**
 * Foreground service penangkap layar (MediaProjection) dan penggerak pipeline
 * terjemahan offline berbasis gambar.
 *
 * Alur:
 *  1. `MediaProjection` (dari Activity) → `VirtualDisplay` yang mencerminkan
 *     layar ke `Surface` milik [ImageReader] (RGBA_8888).
 *  2. Tiap frame tersedia, `acquireLatestImage()` mengambil frame terbaru.
 *  3. Region subtitle (15% bawah layar) di-*crop* lalu diekstrak menjadi
 *     `ByteArray` RGBA kontigu (padding `rowStride` dibuang).
 *  4. Region dikirim ke [NativeBridge.processFrame] (thread handler, bukan
 *     main thread).
 *  5. Bila teks berubah, broadcast `IntentKeys.ACTION_SUBTITLE` dikirim ke
 *     [OverlayService].
 *
 * Catatan: callback [ImageReader] berjalan di `HandlerThread` tersendiri agar
 * pemrosesan berat tidak memblokir main thread.
 */
class ScreenCaptureService : Service() {

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private var mediaProjection: MediaProjection? = null
    private var virtualDisplay: VirtualDisplay? = null
    private var imageReader: ImageReader? = null
    private var handlerThread: HandlerThread? = null
    private var captureHandler: Handler? = null

    private var targetLang = DEFAULT_TARGET_LANG
    private var sourceLang = DEFAULT_SOURCE_LANG

    private var screenWidth = 0
    private var screenHeight = 0
    private var screenDensity = 0

    /** Guard agar `stopEverything` idempoten. */
    @Volatile
    private var running = false

    override fun onBind(intent: Intent?): IBinder? = null

    @Suppress("DEPRECATION")
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == IntentKeys.ACTION_STOP) {
            stopEverything()
            return START_NOT_STICKY
        }

        val projectionData: Intent? = intent?.getParcelableExtra(IntentKeys.EXTRA_RESULT_DATA)
        val resultCode =
            intent?.getIntExtra(IntentKeys.EXTRA_RESULT_CODE, android.app.Activity.RESULT_CANCELED)
                ?: android.app.Activity.RESULT_CANCELED
        if (projectionData == null || resultCode != android.app.Activity.RESULT_OK) {
            Log.e(TAG, "Data proyeksi kosong/invalid")
            stopSelf()
            return START_NOT_STICKY
        }

        targetLang = intent.getStringExtra(IntentKeys.EXTRA_TARGET_LANG) ?: DEFAULT_TARGET_LANG
        sourceLang = intent.getStringExtra(IntentKeys.EXTRA_SOURCE_LANG) ?: DEFAULT_SOURCE_LANG

        // Foreground lebih dulu: Android 14 mewajibkan startForeground sebelum
        // MediaProjection dibuat.
        startForegroundCompat()

        val projectionManager =
            getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
        val projection = projectionManager.getMediaProjection(resultCode, projectionData)
        if (projection == null) {
            Log.e(TAG, "MediaProjection tidak tersedia")
            stopEverything()
            return START_NOT_STICKY
        }

        startCapture(projection)
        return START_NOT_STICKY
    }

    // =========================================================================
    // Penangkapan layar
    // =========================================================================

    private fun startCapture(projection: MediaProjection) {
        if (running) return
        running = true
        mediaProjection = projection

        // Hentikan bila sistem mencabut izin proyeksi (mis. user menekan "Stop").
        projection.registerCallback(
            object : MediaProjection.Callback() {
                override fun onStop() {
                    stopEverything()
                }
            },
            null,
        )

        // --- 1. Inisialisasi engine (I/O berat) di thread background. ---
        // VirtualDisplay hanya dibuat setelah engine siap, agar tidak ada frame
        // yang terbuang saat model masih dimuat.
        serviceScope.launch(Dispatchers.IO) {
            val modelDir = File(filesDir, "models").apply { mkdirs() }
            val initialized = NativeBridge.init(
                targetLang = targetLang,
                sourceLang = sourceLang,
                modelDir = modelDir.absolutePath,
            )
            if (!initialized) {
                stopWithError("Gagal inisialisasi pipeline native")
                return@launch
            }
            if (!running) {
                // Dihentikan pengguna selagi init berjalan.
                runCatching { NativeBridge.shutdown() }
                return@launch
            }

            // --- 2. Siapkan ImageReader + VirtualDisplay. ---
            if (!createVirtualDisplay(projection)) {
                stopWithError("Gagal membuat VirtualDisplay")
            }
        }
    }

    /** Mengukur layar, membuat [ImageReader] & [VirtualDisplay] yang mencerminkan layar. */
    private fun createVirtualDisplay(projection: MediaProjection): Boolean {
        val metrics = currentDisplayMetrics()
        screenWidth = metrics.widthPixels
        screenHeight = metrics.heightPixels
        screenDensity = metrics.densityDpi

        // maxImages = 2 (hemat memori) — kita hanya butuh frame terbaru.
        val reader = ImageReader.newInstance(
            screenWidth,
            screenHeight,
            PixelFormat.RGBA_8888,
            MAX_IMAGES,
        )
        imageReader = reader

        // Callback ImageReader WAJIB di thread non-main.
        val thread = HandlerThread("ScreenCapture-Images").apply { start() }
        handlerThread = thread
        val handler = Handler(thread.looper)
        captureHandler = handler

        reader.setOnImageAvailableListener({ onFrameAvailable(it) }, handler)

        val display = projection.createVirtualDisplay(
            VIRTUAL_DISPLAY_NAME,
            screenWidth,
            screenHeight,
            screenDensity,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            reader.surface,
            null,
            handler,
        )
        if (display == null) return false
        virtualDisplay = display
        return true
    }

    /**
     * Dipanggil di handler thread setiap ada frame baru.
     *
     * Crop 15% bawah layar (area subtitle), ekstrak RGBA kontigu, lalu kirim
     * ke pipeline native.
     */
    private fun onFrameAvailable(reader: ImageReader) {
        if (!running) {
            // Tetap buang frame agar buffer ImageReader tidak menumpuk.
            runCatching { reader.acquireLatestImage()?.close() }
            return
        }

        val image = try {
            reader.acquireLatestImage()
        } catch (t: Throwable) {
            Log.w(TAG, "acquireLatestImage error: ${t.message}")
            null
        } ?: return

        try {
            val width = screenWidth
            val height = screenHeight
            if (width <= 0 || height <= 0) return

            val plane = image.planes[0]
            val buffer = plane.buffer
            val pixelStride = plane.pixelStride // harusnya 4 untuk RGBA_8888
            val rowStride = plane.rowStride
            // Padding di ujung tiap baris (rowStride lebih lebar dari lebar logis).
            val rowPadding = rowStride - pixelStride * width

            // Crop bottom 15%: area tempat subtitle biasanya berada.
            val regionHeight = (height * REGION_HEIGHT_RATIO).toInt().coerceAtLeast(1)
            val regionStartY = (height - regionHeight).coerceAtLeast(0)
            val regionRowBytes = width * pixelStride

            // Ekstrak region ke ByteArray kontigu (padding dibuang).
            val regionPixels = ByteArray(regionRowBytes * regionHeight)
            var dstPos = 0
            for (row in 0 until regionHeight) {
                val srcPos = (regionStartY + row) * rowStride
                // Jaga-jaga bila buffer lebih pendek dari perkiraan (frame rusak).
                if (srcPos + regionRowBytes > buffer.limit()) break
                buffer.position(srcPos)
                buffer.get(regionPixels, dstPos, regionRowBytes)
                dstPos += regionRowBytes
            }

            // Bila ekstraksi terpotong, lewati frame ini.
            if (dstPos == 0) return
            val validHeight = dstPos / regionRowBytes
            if (validHeight <= 0) return

            val result = NativeBridge.processFrame(regionPixels, width, validHeight) ?: return
            if (result.changed && result.translatedText.isNotEmpty()) {
                broadcastSubtitle(result)
            }

            if (rowPadding < 0) Log.w(TAG, "rowPadding negatif: $rowPadding")
        } catch (t: Throwable) {
            Log.w(TAG, "Pemrosesan frame gagal: ${t.message}", t)
        } finally {
            runCatching { image.close() }
        }
    }

    // =========================================================================
    // Broadcast → overlay
    // =========================================================================

    private fun broadcastSubtitle(sub: uniffi.subtitle_ffi.FfiSubtitle) {
        val intent = Intent(IntentKeys.ACTION_SUBTITLE).apply {
            setPackage(packageName)
            putExtra(IntentKeys.EXTRA_TRANSLATED, sub.translatedText)
            putExtra(IntentKeys.EXTRA_CONFIDENCE, sub.confidence)
            putExtra(IntentKeys.EXTRA_REGION_HEIGHT_RATIO, REGION_HEIGHT_RATIO)
        }
        sendBroadcast(intent)
    }

    // =========================================================================
    // Foreground notification
    // =========================================================================

    private fun startForegroundCompat() {
        createChannel()
        val notification = buildNotification()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                NOTIF_ID_CAPTURE,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION,
            )
        } else {
            startForeground(NOTIF_ID_CAPTURE, notification)
        }
    }

    private fun buildNotification(): Notification {
        val openApp = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stopIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, ScreenCaptureService::class.java).setAction(IntentKeys.ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        return NotificationCompat.Builder(this, NOTIF_CHANNEL_ID)
            .setContentTitle("Subtitle Overlay Aktif")
            .setContentText("Menangkap layar & menerjemahkan subtitle…")
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setOngoing(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setContentIntent(openApp)
            .addAction(android.R.drawable.ic_menu_close_clear_cancel, "Stop", stopIntent)
            .build()
    }

    private fun createChannel() {
        val manager = getSystemService(NotificationManager::class.java)
        val channel = NotificationChannel(
            NOTIF_CHANNEL_ID,
            "Penangkapan Layar",
            NotificationManager.IMPORTANCE_LOW,
        ).apply { description = "Status penerjemah subtitle overlay" }
        manager.createNotificationChannel(channel)
    }

    // =========================================================================
    // Lifecycle / cleanup
    // =========================================================================

    private fun stopWithError(message: String) {
        Log.e(TAG, message)
        stopEverything()
    }

    /** Hentikan semuanya secara idempoten. */
    private fun stopEverything() {
        if (!running) return
        running = false

        // Lepas ImageReader & display lebih dulu agar tak ada frame baru.
        captureHandler?.let { handler ->
            runCatching { imageReader?.setOnImageAvailableListener(null, handler) }
        }
        captureHandler = null

        runCatching { virtualDisplay?.release() }
        virtualDisplay = null

        runCatching { imageReader?.close() }
        imageReader = null

        handlerThread?.let { thread ->
            runCatching { thread.quitSafely() }
        }
        handlerThread = null

        runCatching { mediaProjection?.stop() }
        mediaProjection = null

        runCatching { NativeBridge.shutdown() }

        sendBroadcast(
            Intent(IntentKeys.ACTION_CAPTURE_STOPPED).setPackage(packageName),
        )

        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        // Pastikan resource dilepas walau sistem mematikan service.
        running = false
        runCatching { imageReader?.setOnImageAvailableListener(null, null) }
        runCatching { virtualDisplay?.release() }
        virtualDisplay = null
        runCatching { imageReader?.close() }
        imageReader = null
        handlerThread?.let { thread -> runCatching { thread.quitSafely() } }
        handlerThread = null
        captureHandler = null
        runCatching { mediaProjection?.stop() }
        mediaProjection = null
        runCatching { NativeBridge.shutdown() }
        serviceScope.cancel()
        super.onDestroy()
    }

    /** Ukuran layar saat ini (fallback ke `displayMetrics` bila perlu). */
    private fun currentDisplayMetrics(): DisplayMetrics {
        val windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        windowManager.defaultDisplay.getRealMetrics(metrics)
        if (metrics.widthPixels <= 0 || metrics.heightPixels <= 0) {
            // Fallback untuk layar lipat / display sekunder.
            @Suppress("DEPRECATION")
            metrics.setTo(resources.displayMetrics)
        }
        return metrics
    }

    companion object {
        private const val TAG = "ScreenCaptureService"

        /** Nama VirtualDisplay (terlihat di `dumpsys display`). */
        private const val VIRTUAL_DISPLAY_NAME = "SubtitleOverlayCapture"

        /** Jumlah image buffer ImageReader (hemat memori). */
        private const val MAX_IMAGES = 2

        /** Proporsi tinggi layar yang dipakai sebagai region subtitle (15% bawah). */
        private const val REGION_HEIGHT_RATIO = 0.15f

        private const val DEFAULT_TARGET_LANG = "id"
        private const val DEFAULT_SOURCE_LANG = "auto"

        // Notifikasi foreground.
        private const val NOTIF_CHANNEL_ID = "subtitle_capture"
        private const val NOTIF_ID_CAPTURE = 2001

        /**
         * Helper membuat Intent untuk memulai service dari Activity.
         *
         * @param resultCode hasil dialog izin MediaProjection (harus `RESULT_OK`).
         * @param projectionData `Intent` dari `createScreenCaptureIntent()`.
         */
        fun newStartIntent(
            context: Context,
            resultCode: Int,
            projectionData: Intent,
            targetLang: String,
            sourceLang: String,
        ): Intent =
            Intent(context, ScreenCaptureService::class.java).apply {
                putExtra(IntentKeys.EXTRA_RESULT_CODE, resultCode)
                putExtra(IntentKeys.EXTRA_RESULT_DATA, projectionData)
                putExtra(IntentKeys.EXTRA_TARGET_LANG, targetLang)
                putExtra(IntentKeys.EXTRA_SOURCE_LANG, sourceLang)
            }
    }
}
