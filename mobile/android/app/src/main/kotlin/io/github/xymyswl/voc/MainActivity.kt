package io.github.xymyswl.voc

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowManager
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.nio.ByteBuffer

/** Rust 层（libvoc_mobile.so）：加载后把 JavaVM 和 Context 交给它（cpal 列声卡要用）；画面的推 / 取也走这里 */
object VocNative {
    @Volatile private var loaded = false

    @JvmStatic external fun initAndroid(context: Context)
    @JvmStatic external fun sharePush(buf: ByteBuffer, offset: Int, size: Int, key: Boolean, codec: Int, width: Int, height: Int)
    @JvmStatic external fun shareKeyRequested(): Boolean
    @JvmStatic external fun shareTargetBps(): Int
    @JvmStatic external fun videoPull(peer: Int, buf: ByteBuffer, timeoutMs: Int): Int
    @JvmStatic external fun videoMeta(peer: Int): Long
    @JvmStatic external fun videoFailed(peer: Int)
    /** 系统解码器的结果（第 105 项诊断）：0 = 解出一帧，其他 = 错误码 */
    @JvmStatic external fun videoStatus(peer: Int, code: Int)
    /** 共享屏幕时的手机声音（第 106 项）：直接缓冲区里 bytes 字节的 16 位交错样本 */
    @JvmStatic external fun shareAudioPush(buf: ByteBuffer, bytes: Int, channels: Int, rate: Int)

    fun load(context: Context) {
        if (loaded) return
        System.loadLibrary("voc_mobile")
        initAndroid(context.applicationContext)
        loaded = true
    }
}

class MainActivity : FlutterActivity() {
    private var pendingMic: MethodChannel.Result? = null
    private var pendingShare: MethodChannel.Result? = null
    /** 选图片（第 104 项，聊天发图） */
    private var pendingPick: MethodChannel.Result? = null
    /** 开摄像头时自己的小画面（第 104 项） */
    private var cameraPreview: io.flutter.view.TextureRegistry.SurfaceProducer? = null
    private var pendingCamera: Boolean? = null
    private var channel: MethodChannel? = null
    private var engine: FlutterEngine? = null
    private val players = HashMap<Int, VideoPlayer>()
    private var voiceTitle = "VOC"
    private var voiceText = ""

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // 接了键盘时，安卓会给有焦点的整个界面描一圈绿边；界面里的按钮自己有焦点样式，不要这一圈
        findViewById<View>(FLUTTER_VIEW_ID)?.defaultFocusHighlightEnabled = false
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        engine = flutterEngine
        val ch = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "voc/native")
        channel = ch
        ShareController.onStarted = { info, err -> runOnUiThread { finishShare(info, err) } }
        ShareController.onStopped = { runOnUiThread { channel?.invokeMethod("shareStopped", null) } }
        ch.setMethodCallHandler { call, result ->
            when (call.method) {
                // 加载 Rust 层，返回放数据的文件夹
                "init" -> {
                    VocNative.load(this)
                    result.success(filesDir.absolutePath)
                }
                // 这台手机能硬解的画面格式
                "decoders" -> result.success(Codecs.hardwareDecoders())
                // 看画面时屏幕不自动熄灭（第 105 项）
                "keepAwake" -> {
                    if (call.argument<Boolean>("on") == true) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                    else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                    result.success(null)
                }
                // 麦克风权限：已有就直接 true，否则弹系统的授权框
                "requestMic" -> {
                    if (has(Manifest.permission.RECORD_AUDIO)) {
                        result.success(true)
                    } else {
                        pendingMic = result
                        val perms = mutableListOf(Manifest.permission.RECORD_AUDIO)
                        if (Build.VERSION.SDK_INT >= 33) perms.add(Manifest.permission.POST_NOTIFICATIONS)
                        ActivityCompat.requestPermissions(this, perms.toTypedArray(), REQ_MIC)
                    }
                }
                // 在语音频道里：开前台服务（切到后台、锁屏也不断），通话音频模式
                "voice" -> {
                    val on = call.argument<Boolean>("on") ?: false
                    voiceTitle = call.argument<String>("title") ?: "VOC"
                    voiceText = call.argument<String>("text") ?: ""
                    speakerOn = call.argument<Boolean>("speaker") ?: true
                    setVoice(on)
                    result.success(null)
                }
                // 外放 / 听筒
                "speaker" -> {
                    speakerOn = call.argument<Boolean>("on") ?: true
                    @Suppress("DEPRECATION")
                    if (isVoiceOn) audioManager().isSpeakerphoneOn = speakerOn
                    result.success(null)
                }
                // 看某人的画面：建一个 Flutter 纹理，解码线程往上画；返回纹理编号
                "watchStart" -> {
                    val peer = call.argument<Int>("peer") ?: 0
                    players.remove(peer)?.stop()
                    val producer = flutterEngine.renderer.createSurfaceProducer()
                    val p = VideoPlayer(peer, producer) { w, h ->
                        runOnUiThread { channel?.invokeMethod("videoSize", mapOf("peer" to peer, "width" to w, "height" to h)) }
                    }
                    players[peer] = p
                    result.success(p.textureId)
                }
                "watchStop" -> {
                    players.remove(call.argument<Int>("peer") ?: 0)?.stop()
                    result.success(null)
                }
                // 共享屏幕：先弹系统的「开始录屏」确认框
                "shareScreen" -> {
                    if (pendingShare != null) {
                        result.error("busy", "busy", null)
                    } else {
                        pendingShare = result
                        val mpm = getSystemService(MediaProjectionManager::class.java)
                        @Suppress("DEPRECATION")
                        startActivityForResult(mpm.createScreenCaptureIntent(), REQ_SCREEN)
                    }
                }
                // 共享摄像头（front = 前置）
                "shareCamera" -> {
                    if (pendingShare != null) {
                        result.error("busy", "busy", null)
                    } else {
                        pendingShare = result
                        val front = call.argument<Boolean>("front") ?: true
                        // 自己的小画面（第 104 项）：建一个 Flutter 纹理，摄像头同时往上画
                        cameraPreview?.release()
                        val producer = flutterEngine.renderer.createSurfaceProducer()
                        cameraPreview = producer
                        ShareController.previewSurface = { size ->
                            producer.setSize(size.width, size.height)
                            producer.surface
                        }
                        if (has(Manifest.permission.CAMERA)) {
                            startShareService("camera", front = front)
                        } else {
                            pendingCamera = front
                            ActivityCompat.requestPermissions(this, arrayOf(Manifest.permission.CAMERA), REQ_CAMERA)
                        }
                    }
                }
                // 选一张图片：转成 JPEG（最长边 4096，按照片方向转正，不带位置等信息）放进缓存目录，返回路径
                "pickImage" -> {
                    if (pendingPick != null) {
                        result.error("busy", "busy", null)
                    } else {
                        pendingPick = result
                        val i = Intent(Intent.ACTION_GET_CONTENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE)
                        @Suppress("DEPRECATION")
                        startActivityForResult(i, REQ_PICK)
                    }
                }
                // 翻转前后摄像头（第 105 项），共享不停
                "flipCamera" -> ShareController.flipCamera { info, err ->
                    if (info != null) result.success(shareMap(info).let { if (err != null) it + ("error" to err) else it })
                    else result.error("camera", err ?: "failed", null)
                }
                "shareStop" -> {
                    ShareController.stop()
                    cameraPreview?.release()
                    cameraPreview = null
                    if (isVoiceOn) startShareService(null)
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    private fun has(p: String) = ContextCompat.checkSelfPermission(this, p) == PackageManager.PERMISSION_GRANTED

    private fun audioManager() = getSystemService(Context.AUDIO_SERVICE) as AudioManager

    private var isVoiceOn = false

    /** 外放（true）/ 听筒：用户在设置里选的（第 109 项） */
    private var speakerOn = true

    private fun setVoice(on: Boolean) {
        val am = audioManager()
        isVoiceOn = on
        if (on) {
            am.mode = AudioManager.MODE_IN_COMMUNICATION
            @Suppress("DEPRECATION")
            am.isSpeakerphoneOn = speakerOn
            startShareService(null)
        } else {
            stopService(Intent(this, VoiceService::class.java))
            am.mode = AudioManager.MODE_NORMAL
        }
    }

    /** 启动 / 更新前台服务；share = screen / camera 时顺便开始共享 */
    private fun startShareService(share: String?, code: Int = 0, data: Intent? = null, front: Boolean = true) {
        val intent = Intent(this, VoiceService::class.java).putExtra("title", voiceTitle).putExtra("text", voiceText)
        if (share != null) intent.putExtra("share", share).putExtra("code", code).putExtra("data", data).putExtra("front", front)
        ContextCompat.startForegroundService(this, intent)
    }

    private fun shareMap(info: ShareInfo) = mapOf(
        "width" to info.width, "height" to info.height, "fps" to info.fps, "bps" to info.bps, "camera" to info.camera,
        "preview" to (cameraPreview?.id() ?: -1L), "sensor" to info.sensor, "front" to info.front,
        "cam_width" to info.camWidth, "cam_height" to info.camHeight, "audio" to info.audio,
    )

    private fun finishShare(info: ShareInfo?, err: String?) {
        val r = pendingShare ?: return
        pendingShare = null
        if (info == null) {
            r.error("share", err ?: "failed", null)
        } else {
            r.success(shareMap(info))
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_PICK) {
            val r = pendingPick ?: return
            pendingPick = null
            val uri = data?.data
            if (resultCode != RESULT_OK || uri == null) {
                r.success(null)
                return
            }
            Thread {
                try {
                    val path = ImagePick.toJpeg(this, uri)
                    runOnUiThread { r.success(path) }
                } catch (e: Exception) {
                    runOnUiThread { r.error("image", e.message ?: e.toString(), null) }
                }
            }.start()
            return
        }
        if (requestCode == REQ_SCREEN) {
            if (resultCode == RESULT_OK && data != null) {
                startShareService("screen", resultCode, data)
            } else {
                pendingShare?.success(null) // 用户点了取消
                pendingShare = null
            }
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        when (requestCode) {
            REQ_MIC -> {
                pendingMic?.success(has(Manifest.permission.RECORD_AUDIO))
                pendingMic = null
            }
            REQ_CAMERA -> {
                val front = pendingCamera ?: true
                pendingCamera = null
                if (has(Manifest.permission.CAMERA)) {
                    startShareService("camera", front = front)
                } else {
                    pendingShare?.error("camera", "permission", null)
                    pendingShare = null
                }
            }
        }
    }

    override fun onDestroy() {
        players.values.forEach { it.stop() }
        players.clear()
        super.onDestroy()
    }

    companion object {
        private const val REQ_MIC = 1001
        private const val REQ_SCREEN = 1002
        private const val REQ_CAMERA = 1003
        private const val REQ_PICK = 1004
    }
}
