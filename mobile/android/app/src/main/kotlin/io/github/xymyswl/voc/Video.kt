package io.github.xymyswl.voc

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.view.Surface
import io.flutter.view.TextureRegistry
import java.nio.ByteBuffer

/** 和 voc_proto::udp::CODEC_* 一致 */
object Codecs {
    const val H264 = 0
    const val HEVC = 1
    const val AV1 = 2

    fun mime(codec: Int) = when (codec) {
        HEVC -> MediaFormat.MIMETYPE_VIDEO_HEVC
        AV1 -> MediaFormat.MIMETYPE_VIDEO_AV1
        else -> MediaFormat.MIMETYPE_VIDEO_AVC
    }

    /** 这台手机能硬解的格式（上报给共享者，按大家都能解的格式编码） */
    fun hardwareDecoders(): List<String> {
        val out = mutableListOf("h264")
        val infos = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { !it.isEncoder && it.isHardwareAccelerated }
        fun has(mime: String) = infos.any { info -> info.supportedTypes.any { it.equals(mime, ignoreCase = true) } }
        if (has(MediaFormat.MIMETYPE_VIDEO_HEVC)) out.add("hevc")
        if (has(MediaFormat.MIMETYPE_VIDEO_AV1)) out.add("av1")
        return out
    }
}

/**
 * 看别人的共享：从 Rust 层（voc_video_pull）取编好的帧，交给系统的硬件解码器，直接画到 Flutter 的纹理上。
 * 解码出错 / 换了格式就重建解码器并向共享者要关键帧。
 */
class VideoPlayer(
    private val peer: Int,
    private val producer: TextureRegistry.SurfaceProducer,
    private val onSize: (Int, Int) -> Unit,
) {
    @Volatile private var running = true
    @Volatile private var surfaceOk = true
    private val thread = Thread({ loop() }, "voc-video-$peer")

    init {
        producer.setSize(1280, 720)
        producer.setCallback(object : TextureRegistry.SurfaceProducer.Callback {
            override fun onSurfaceAvailable() {
                surfaceOk = true
            }

            override fun onSurfaceCleanup() {
                surfaceOk = false
            }
        })
        thread.start()
    }

    val textureId: Long get() = producer.id()

    fun stop() {
        running = false
        thread.join(1000)
        producer.release()
    }

    private fun loop() {
        var codec: MediaCodec? = null
        var codecId = -1
        var builtW = 0
        var builtH = 0
        var surface: Surface? = null
        val staging = ByteBuffer.allocateDirect(8 shl 20)
        var pending = -1 // 拿到了却还没有输入缓冲放的帧长度（在 staging 里）
        var builds = 0
        val info = MediaCodec.BufferInfo()
        val start = SystemClock.elapsedRealtimeNanos()
        fun release() {
            try { codec?.stop() } catch (_: Exception) {}
            try { codec?.release() } catch (_: Exception) {}
            codec = null
        }
        while (running) {
            try {
                if (!surfaceOk) {
                    release()
                    Thread.sleep(50)
                    continue
                }
                if (pending < 0) {
                    staging.clear()
                    val n = VocNative.videoPull(peer, staging, 50)
                    if (n == -1) break
                    if (n <= 0) {
                        drain(codec, info)
                        continue
                    }
                    pending = n
                }
                val meta = VocNative.videoMeta(peer)
                val id = (meta ushr 48).toInt()
                val w = ((meta ushr 24) and 0xFFFFFF).toInt()
                val h = (meta and 0xFFFFFF).toInt()
                // 画面尺寸变了（对方翻转摄像头、横竖切换、自动降分辨率）也重建（第 105 项）
                val resized = w > 0 && h > 0 && (w != builtW || h != builtH)
                if (codec == null || id != codecId || producer.surface !== surface || resized) {
                    // 重建解码器（纹理换了尺寸 / 换了格式 / 出过错）：新解码器要从关键帧开始，向共享者要一个
                    if (builds++ > 0) VocNative.videoFailed(peer)
                    release()
                    surface = producer.surface
                    val fmt = MediaFormat.createVideoFormat(Codecs.mime(id), if (w > 0) w else 1920, if (h > 0) h else 1080)
                    fmt.setInteger(MediaFormat.KEY_PRIORITY, 0)
                    if (android.os.Build.VERSION.SDK_INT >= 30) fmt.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                    val c = MediaCodec.createDecoderByType(Codecs.mime(id))
                    c.configure(fmt, surface, null, 0)
                    c.start()
                    codec = c
                    codecId = id
                    builtW = w
                    builtH = h
                }
                val c = codec!!
                val idx = c.dequeueInputBuffer(10_000)
                if (idx >= 0) {
                    val ib = c.getInputBuffer(idx)!!
                    ib.clear()
                    staging.limit(pending).position(0)
                    if (ib.remaining() >= pending) {
                        ib.put(staging)
                        c.queueInputBuffer(idx, 0, pending, (SystemClock.elapsedRealtimeNanos() - start) / 1000, 0)
                    } else {
                        c.queueInputBuffer(idx, 0, 0, 0, 0)
                        VocNative.videoFailed(peer)
                    }
                    pending = -1
                }
                drain(c, info)
            } catch (e: Exception) {
                Log.w("VOC", "video decode: $e")
                VocNative.videoStatus(peer, if (e is MediaCodec.CodecException) e.errorCode.let { if (it == 0) -10 else it } else -11)
                release()
                pending = -1
                VocNative.videoFailed(peer)
                Thread.sleep(100)
            }
        }
        release()
    }

    private fun drain(c: MediaCodec?, info: MediaCodec.BufferInfo) {
        c ?: return
        while (true) {
            val o = c.dequeueOutputBuffer(info, 0)
            when {
                o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                    val f = c.outputFormat
                    var w = f.getInteger(MediaFormat.KEY_WIDTH)
                    var h = f.getInteger(MediaFormat.KEY_HEIGHT)
                    if (f.containsKey("crop-right") && f.containsKey("crop-left")) w = f.getInteger("crop-right") - f.getInteger("crop-left") + 1
                    if (f.containsKey("crop-bottom") && f.containsKey("crop-top")) h = f.getInteger("crop-bottom") - f.getInteger("crop-top") + 1
                    producer.setSize(w, h)
                    onSize(w, h)
                }
                o >= 0 -> {
                    c.releaseOutputBuffer(o, true)
                    VocNative.videoStatus(peer, 0)
                }
                else -> return
            }
        }
    }
}

/**
 * 共享屏幕 / 摄像头的编码器：系统把画面画到 inputSurface 上，这里取出编好的 H.264 交给 Rust 层发送。
 * 关键帧前补上 SPS / PPS；Rust 层要关键帧时马上编一个；每秒按 Rust 层给的码率调。
 */
class VideoEncoder(val width: Int, val height: Int, val fps: Int, bps: Int) {
    private val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
    val inputSurface: Surface
    @Volatile private var running = true
    private val thread: Thread

    init {
        val fmt = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, bps)
            setInteger(MediaFormat.KEY_FRAME_RATE, fps)
            // 关键帧按需要（观看者丢包、新人加入）才编，平时 10 秒一个兜底
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 10)
            // 画面不动时也每 200 ms 重发一帧，新观看者不用干等
            setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 200_000L)
            setInteger(MediaFormat.KEY_PRIORITY, 0)
        }
        codec.configure(fmt, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        inputSurface = codec.createInputSurface()
        codec.start()
        thread = Thread({ loop() }, "voc-encode")
        thread.start()
    }

    fun stop() {
        running = false
        thread.join(1000)
        try { codec.stop() } catch (_: Exception) {}
        codec.release()
        inputSurface.release()
    }

    private fun loop() {
        val info = MediaCodec.BufferInfo()
        var csd: ByteArray? = null
        var joined = ByteBuffer.allocateDirect(1 shl 20)
        var lastRate = 0L
        var bps = 0
        while (running) {
            try {
                if (VocNative.shareKeyRequested()) {
                    codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
                }
                val now = SystemClock.elapsedRealtime()
                if (now - lastRate >= 1000) {
                    lastRate = now
                    val t = VocNative.shareTargetBps()
                    if (t > 0 && t != bps) {
                        bps = t
                        codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, t) })
                    }
                }
                val o = codec.dequeueOutputBuffer(info, 20_000)
                if (o < 0) continue
                val buf = codec.getOutputBuffer(o)!!
                if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                    csd = ByteArray(info.size).also { buf.position(info.offset); buf.get(it) }
                } else if (info.size > 0) {
                    val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                    val c = csd
                    if (key && c != null) {
                        val need = c.size + info.size
                        if (joined.capacity() < need) joined = ByteBuffer.allocateDirect(need * 2)
                        joined.clear()
                        joined.put(c)
                        buf.limit(info.offset + info.size).position(info.offset)
                        joined.put(buf)
                        VocNative.sharePush(joined, 0, need, true, Codecs.H264, width, height)
                    } else {
                        VocNative.sharePush(buf, info.offset, info.size, key, Codecs.H264, width, height)
                    }
                }
                codec.releaseOutputBuffer(o, false)
            } catch (e: Exception) {
                if (running) Log.w("VOC", "video encode: $e")
                Thread.sleep(50)
            }
        }
    }
}
