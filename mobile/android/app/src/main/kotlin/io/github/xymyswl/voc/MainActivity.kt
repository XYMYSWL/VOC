package io.github.xymyswl.voc

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioManager
import android.os.Build
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

/** Rust 层（libvoc_mobile.so）：加载后把 JavaVM 和 Context 交给它（cpal 列声卡要用） */
object VocNative {
    @Volatile private var loaded = false

    @JvmStatic external fun initAndroid(context: Context)

    fun load(context: Context) {
        if (loaded) return
        System.loadLibrary("voc_mobile")
        initAndroid(context.applicationContext)
        loaded = true
    }
}

class MainActivity : FlutterActivity() {
    private var pendingMic: MethodChannel.Result? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "voc/native").setMethodCallHandler { call, result ->
            when (call.method) {
                // 加载 Rust 层，返回放数据的文件夹
                "init" -> {
                    VocNative.load(this)
                    result.success(filesDir.absolutePath)
                }
                // 麦克风权限：已有就直接 true，否则弹系统的授权框
                "requestMic" -> {
                    if (hasMic()) {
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
                    val title = call.argument<String>("title") ?: "VOC"
                    val text = call.argument<String>("text") ?: ""
                    setVoice(on, title, text)
                    result.success(null)
                }
                // 外放 / 听筒
                "speaker" -> {
                    val on = call.argument<Boolean>("on") ?: true
                    @Suppress("DEPRECATION")
                    audioManager().isSpeakerphoneOn = on
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    private fun hasMic() =
        ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun audioManager() = getSystemService(Context.AUDIO_SERVICE) as AudioManager

    private fun setVoice(on: Boolean, title: String, text: String) {
        val am = audioManager()
        val intent = Intent(this, VoiceService::class.java)
        if (on) {
            am.mode = AudioManager.MODE_IN_COMMUNICATION
            @Suppress("DEPRECATION")
            am.isSpeakerphoneOn = true
            intent.putExtra("title", title).putExtra("text", text)
            ContextCompat.startForegroundService(this, intent)
        } else {
            stopService(intent)
            am.mode = AudioManager.MODE_NORMAL
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_MIC) {
            pendingMic?.success(hasMic())
            pendingMic = null
        }
    }

    companion object {
        private const val REQ_MIC = 1001
    }
}
