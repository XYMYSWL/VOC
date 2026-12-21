package io.github.xymyswl.voc

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.MediaCodec
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.util.Log
import android.util.Range
import android.util.Size
import android.view.WindowManager
import kotlin.math.max
import kotlin.math.min

/** 开始共享的结果：给 Dart 的画面参数，或者出错原因 */
data class ShareInfo(
    val width: Int,
    val height: Int,
    val fps: Int,
    val bps: Int,
    val camera: Boolean,
    val sensor: Int = 0,
    val front: Boolean = false,
    /** 摄像头出的原始尺寸（自己的小画面按它和传感器方向转） */
    val camWidth: Int = 0,
    val camHeight: Int = 0,
    /** 共享屏幕时同时录到了手机的声音（第 106 项） */
    val audio: Boolean = false,
)

/**
 * 手机上的屏幕共享 / 摄像头（第 100 项）：系统采集（MediaProjection / Camera2）→ 硬件编码（VideoEncoder）→ Rust 层发送。
 * 由 VoiceService 在前台服务里启动（Android 14 起录屏、后台用摄像头都必须在对应类型的前台服务里）。
 */
object ShareController {
    private const val FPS = 30
    private var encoder: VideoEncoder? = null
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var camera: CameraShare? = null
    private var audio: PlaybackAudio? = null
    private var displays: DisplayManager.DisplayListener? = null
    private val main = Handler(Looper.getMainLooper())

    /** 开始了（或失败了：null + 原因） */
    var onStarted: ((ShareInfo?, String?) -> Unit)? = null
    /** 用户从系统通知 / 下拉菜单停止了录屏 */
    var onStopped: (() -> Unit)? = null
    /** 摄像头自己的小画面（第 104 项）：Activity 给一个 Flutter 纹理的 Surface（按摄像头出的尺寸），没有就不预览 */
    var previewSurface: ((Size) -> android.view.Surface?)? = null

    val active get() = encoder != null || camera != null

    /** 码率：按像素数和帧率估，和电脑版「标准」画质差不多 */
    private fun bitrate(w: Int, h: Int) = (w.toLong() * h * FPS / 10).coerceIn(800_000, 6_000_000).toInt()

    fun startScreen(ctx: Context, resultCode: Int, data: Intent) {
        stop()
        try {
            val mpm = ctx.getSystemService(MediaProjectionManager::class.java)
            val p = mpm.getMediaProjection(resultCode, data) ?: throw IllegalStateException("no projection")
            p.registerCallback(object : MediaProjection.Callback() {
                override fun onStop() {
                    main.post {
                        if (projection === p) {
                            stop()
                            onStopped?.invoke()
                        }
                    }
                }
            }, main)
            val (w, h) = screenSize(ctx)
            val bps = bitrate(w, h)
            val enc = VideoEncoder(w, h, FPS, bps)
            val dpi = ctx.resources.displayMetrics.densityDpi
            val vd = p.createVirtualDisplay("VOC", w, h, dpi, DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, enc.inputSurface, null, null)
                ?: throw IllegalStateException("no virtual display")
            display = vd
            projection = p
            encoder = enc
            // 手机的声音（第 106 项）：Android 10 起才能录；没麦克风权限、系统不给就只共享画面
            audio = try {
                if (Build.VERSION.SDK_INT >= 29) PlaybackAudio.start(ctx, p) else null
            } catch (e: Exception) {
                Log.w("VOC", "share audio: $e")
                null
            }
            // 共享中转了屏幕（横 / 竖切换）：换一个对应宽高的编码器，虚拟屏幕跟着改尺寸（第 106 项）
            val dm = ctx.getSystemService(DisplayManager::class.java)
            val l = object : DisplayManager.DisplayListener {
                override fun onDisplayAdded(id: Int) {}
                override fun onDisplayRemoved(id: Int) {}
                override fun onDisplayChanged(id: Int) {
                    if (id != android.view.Display.DEFAULT_DISPLAY || display !== vd) return
                    val (nw, nh) = try { screenSize(ctx) } catch (_: Exception) { return }
                    val old = encoder ?: return
                    if (nw == old.width && nh == old.height) return
                    try {
                        val ne = VideoEncoder(nw, nh, FPS, bitrate(nw, nh))
                        vd.resize(nw, nh, dpi)
                        vd.surface = ne.inputSurface
                        encoder = ne
                        old.stop()
                        Log.i("VOC", "screen share resized ${nw}x$nh")
                    } catch (e: Exception) {
                        Log.w("VOC", "screen share resize: $e")
                    }
                }
            }
            dm.registerDisplayListener(l, main)
            displays = l
            appContext = ctx.applicationContext
            onStarted?.invoke(ShareInfo(w, h, FPS, bps, false, audio = audio != null), null)
        } catch (e: Exception) {
            Log.w("VOC", "screen share: $e")
            stop()
            onStarted?.invoke(null, e.toString())
        }
    }

    /** 摄像头（第 105 项起经过 OpenGL 转正，见 CameraShare）；在主线程调用 */
    fun startCamera(ctx: Context, front: Boolean) {
        stop()
        val cs = CameraShare(ctx.applicationContext, front, FPS, ::bitrate, previewSurface)
        camera = cs
        cs.start { info, err ->
            if (camera !== cs) return@start
            if (err != null) {
                Log.w("VOC", "camera: $err")
                stop()
                onStarted?.invoke(null, err)
            } else {
                onStarted?.invoke(info, null)
            }
        }
    }

    /** 共享不停，翻转前后摄像头（第 105 项）；结果在主线程回调 */
    fun flipCamera(done: (ShareInfo?, String?) -> Unit) {
        val cs = camera ?: return done(null, "not sharing camera")
        cs.flip(done)
    }

    private var appContext: Context? = null

    /** 屏幕按比例缩到长边不超过 1280，宽高取 16 的倍数（硬件编码器的要求） */
    private fun screenSize(ctx: Context): Pair<Int, Int> {
        val wm = ctx.getSystemService(WindowManager::class.java)
        val (sw, sh) = if (Build.VERSION.SDK_INT >= 30) {
            wm.currentWindowMetrics.bounds.let { it.width() to it.height() }
        } else {
            @Suppress("DEPRECATION")
            val m = android.util.DisplayMetrics().also { wm.defaultDisplay.getRealMetrics(it) }
            m.widthPixels to m.heightPixels
        }
        val scale = min(1f, 1280f / max(sw, sh))
        return max(16, (sw * scale).toInt() / 16 * 16) to max(16, (sh * scale).toInt() / 16 * 16)
    }

    fun stop() {
        displays?.let { l -> appContext?.getSystemService(DisplayManager::class.java)?.unregisterDisplayListener(l) }
        displays = null
        audio?.stop()
        audio = null
        display?.release()
        display = null
        camera?.stop()
        camera = null
        encoder?.stop()
        encoder = null
        val p = projection
        projection = null
        try { p?.stop() } catch (_: Exception) {}
    }
}

/** Camera2：把摄像头的画面直接送进编码器的输入 Surface（不经过 CPU） */
class CameraSource(ctx: Context, front: Boolean) {
    private val cm = ctx.getSystemService(CameraManager::class.java)
    private val id: String
    val size: Size
    /** 传感器方向（画面顺时针转多少度才是正的），预览要用 */
    val sensor: Int
    private val fps: Range<Int>?
    private val thread = HandlerThread("voc-camera").apply { start() }
    private val handler = Handler(thread.looper)
    private var device: CameraDevice? = null
    private var session: CameraCaptureSession? = null

    init {
        val want = if (front) CameraCharacteristics.LENS_FACING_FRONT else CameraCharacteristics.LENS_FACING_BACK
        id = cm.cameraIdList.firstOrNull { cm.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == want }
            ?: cm.cameraIdList.firstOrNull() ?: throw IllegalStateException("no camera")
        val ch = cm.getCameraCharacteristics(id)
        sensor = ch.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 0
        val map = ch.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)!!
        // 不超过 1280×720 里最大的
        size = map.getOutputSizes(MediaCodec::class.java)
            .filter { it.width <= 1280 && it.height <= 720 && it.width % 16 == 0 && it.height % 16 == 0 }
            .maxByOrNull { it.width * it.height } ?: Size(640, 480)
        fps = ch.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)
            ?.filter { it.upper == 30 }?.maxByOrNull { it.lower }
    }

    @SuppressLint("MissingPermission")
    fun open(target: android.view.Surface, preview: android.view.Surface?, done: (String?) -> Unit) {
        cm.openCamera(id, object : CameraDevice.StateCallback() {
            override fun onOpened(d: CameraDevice) {
                device = d
                val outputs = listOfNotNull(target, preview)
                @Suppress("DEPRECATION")
                d.createCaptureSession(outputs, object : CameraCaptureSession.StateCallback() {
                    override fun onConfigured(s: CameraCaptureSession) {
                        session = s
                        val req = d.createCaptureRequest(CameraDevice.TEMPLATE_RECORD).apply {
                            outputs.forEach { addTarget(it) }
                            fps?.let { set(android.hardware.camera2.CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, it) }
                        }
                        s.setRepeatingRequest(req.build(), null, handler)
                        done(null)
                    }

                    override fun onConfigureFailed(s: CameraCaptureSession) = done("camera session failed")
                }, handler)
            }

            override fun onDisconnected(d: CameraDevice) {
                d.close()
            }

            override fun onError(d: CameraDevice, error: Int) {
                d.close()
                done("camera error $error")
            }
        }, handler)
    }

    fun close() {
        try { session?.close() } catch (_: Exception) {}
        try { device?.close() } catch (_: Exception) {}
        thread.quitSafely()
    }
}
