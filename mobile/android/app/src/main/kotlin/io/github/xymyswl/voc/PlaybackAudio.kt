package io.github.xymyswl.voc

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.os.Build
import android.os.Process
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import java.nio.ByteBuffer
import kotlin.math.max

/**
 * 共享屏幕时录手机正在放的声音（第 106 项，Android 10 起，用录屏同一个授权）。
 * 只录媒体、游戏这类声音，而且不录 VOC 自己放的（excludeUid）：VOC 放语音走的也是「媒体」，
 * 不排除的话，大家会在共享的声音里听到自己的回声（在模拟器上查出来的）。
 * 有的 App 自己声明了不让录（系统规定），那它的声音就录不到。
 */
@RequiresApi(29)
class PlaybackAudio private constructor(private val rec: AudioRecord) {
    @Volatile private var running = true
    private val thread = Thread({ loop() }, "voc-share-audio")

    init {
        rec.startRecording()
        thread.start()
    }

    private fun loop() {
        // 20 ms：48 kHz × 2 声道 × 2 字节
        val buf = ByteBuffer.allocateDirect(FRAME_BYTES)
        while (running) {
            buf.clear()
            val n = rec.read(buf, FRAME_BYTES, AudioRecord.READ_BLOCKING)
            if (n > 0) {
                VocNative.shareAudioPush(buf, n, 2, RATE)
            } else if (n < 0) {
                Log.w("VOC", "share audio read: $n")
                try { Thread.sleep(20) } catch (_: InterruptedException) {}
            }
        }
    }

    fun stop() {
        running = false
        try { rec.stop() } catch (_: Exception) {}
        thread.join(500)
        rec.release()
    }

    companion object {
        private const val RATE = 48_000
        private const val FRAME_BYTES = RATE / 50 * 2 * 2

        /** 没有麦克风权限（系统要求）就返回 null，只共享画面 */
        @SuppressLint("MissingPermission")
        fun start(ctx: Context, projection: MediaProjection): PlaybackAudio? {
            if (ContextCompat.checkSelfPermission(ctx, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) return null
            val cfg = AudioPlaybackCaptureConfiguration.Builder(projection)
                .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
                .addMatchingUsage(AudioAttributes.USAGE_GAME)
                .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
                .excludeUid(Process.myUid())
                .build()
            val fmt = AudioFormat.Builder()
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                .setSampleRate(RATE)
                .setChannelMask(AudioFormat.CHANNEL_IN_STEREO)
                .build()
            val min = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_STEREO, AudioFormat.ENCODING_PCM_16BIT)
            val rec = AudioRecord.Builder()
                .setAudioFormat(fmt)
                .setBufferSizeInBytes(max(min, FRAME_BYTES * 10))
                .setAudioPlaybackCaptureConfig(cfg)
                .build()
            if (rec.state != AudioRecord.STATE_INITIALIZED) {
                rec.release()
                return null
            }
            Log.i("VOC", "share audio: capturing (sdk ${Build.VERSION.SDK_INT})")
            return PlaybackAudio(rec)
        }
    }
}
