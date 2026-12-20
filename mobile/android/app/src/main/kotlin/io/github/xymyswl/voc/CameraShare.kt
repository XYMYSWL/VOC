package io.github.xymyswl.voc

import android.content.Context
import android.graphics.SurfaceTexture
import android.hardware.display.DisplayManager
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLExt
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.util.Log
import android.util.Size
import android.view.Display
import android.view.Surface
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.FloatBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

/**
 * 摄像头共享（第 105 项）：Camera2 → SurfaceTexture → OpenGL 转正 → 硬件编码器。
 *
 * 以前摄像头直接画进编码器的输入 Surface：编码器不管系统给画面加的旋转，竖着拿手机时别人看到的是横的。
 * 现在先画到一张 OpenGL 纹理上：SurfaceTexture 的变换矩阵已经把画面转到手机「自然方向」（竖屏）正着；
 * 再按屏幕现在的方向转一次（横着拿、开了自动旋转时出横的画面）；前置摄像头系统会加镜像，这里去掉，
 * 别人看到的是真实的样子（自己的小画面仍然是镜像的，和照镜子一样）。
 * 也支持共享不停、翻转前后摄像头。
 */
class CameraShare(
    private val ctx: Context,
    front: Boolean,
    private val fps: Int,
    private val bitrate: (Int, Int) -> Int,
    private val preview: ((Size) -> Surface?)?,
) {
    private val main = Handler(Looper.getMainLooper())
    private val thread = HandlerThread("voc-camera-gl").apply { start() }
    private val gl = Handler(thread.looper)
    private val dm = ctx.getSystemService(DisplayManager::class.java)

    private var eglDisplay = EGL14.EGL_NO_DISPLAY
    private var eglContext = EGL14.EGL_NO_CONTEXT
    private var eglConfig: EGLConfig? = null
    private var pbuffer = EGL14.EGL_NO_SURFACE
    private var window = EGL14.EGL_NO_SURFACE
    private var program = 0
    private var aPos = 0
    private var aTex = 0
    private var tex = 0
    private var st: SurfaceTexture? = null
    private var stSurface: Surface? = null
    private var encoder: VideoEncoder? = null
    private val m = FloatArray(16)
    private val coords: FloatBuffer = floats(8)
    private val quad: FloatBuffer = floats(8).apply { put(floatArrayOf(-1f, -1f, 1f, -1f, -1f, 1f, 1f, 1f)); position(0) }

    /** 现在开着的摄像头（主线程用） */
    private var source: CameraSource? = null
    @Volatile private var camSize: Size? = null
    @Volatile private var rotation = 0
    @Volatile private var released = false
    @Volatile var front = front
        private set

    private val displays = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(id: Int) {}
        override fun onDisplayRemoved(id: Int) {}
        override fun onDisplayChanged(id: Int) {
            if (id == Display.DEFAULT_DISPLAY) rotation = readRotation()
        }
    }

    /** 在主线程调用；结果（画面参数或出错原因）在主线程回调 */
    fun start(done: (ShareInfo?, String?) -> Unit) {
        val err = onGl {
            setupGl()
            rotation = readRotation()
            dm.registerDisplayListener(displays, gl)
        }
        if (err != null) return done(null, err)
        openCamera(front, done)
    }

    /** 翻转前后摄像头（主线程）：换不过去就回到原来的那个，并报错 */
    fun flip(done: (ShareInfo?, String?) -> Unit) {
        val old = source ?: return done(null, "camera not ready")
        source = null
        old.close()
        val want = !front
        openCamera(want) { info, err ->
            if (err == null) done(info, null) else openCamera(!want) { back, _ -> done(back, err) }
        }
    }

    /** 主线程调用：关摄像头、编码器、OpenGL */
    fun stop() {
        released = true
        source?.close()
        source = null
        onGl {
            try { dm.unregisterDisplayListener(displays) } catch (_: Exception) {}
            encoder?.stop()
            encoder = null
            if (eglDisplay != EGL14.EGL_NO_DISPLAY) {
                EGL14.eglMakeCurrent(eglDisplay, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
                if (window != EGL14.EGL_NO_SURFACE) EGL14.eglDestroySurface(eglDisplay, window)
                if (pbuffer != EGL14.EGL_NO_SURFACE) EGL14.eglDestroySurface(eglDisplay, pbuffer)
                EGL14.eglDestroyContext(eglDisplay, eglContext)
                EGL14.eglReleaseThread()
            }
            window = EGL14.EGL_NO_SURFACE
            pbuffer = EGL14.EGL_NO_SURFACE
            stSurface?.release()
            st?.release()
        }
        thread.quitSafely()
    }

    private fun openCamera(wantFront: Boolean, done: (ShareInfo?, String?) -> Unit) {
        val src = try {
            CameraSource(ctx, wantFront)
        } catch (e: Exception) {
            return done(null, e.toString())
        }
        camSize = src.size
        st?.setDefaultBufferSize(src.size.width, src.size.height)
        val pv = preview?.invoke(src.size)
        src.open(stSurface!!, pv) { err ->
            main.post {
                when {
                    released -> src.close()
                    err != null -> {
                        src.close()
                        done(null, err)
                    }
                    else -> {
                        source = src
                        front = wantFront
                        val (w, h) = expectedSize(src)
                        done(ShareInfo(w, h, fps, bitrate(w, h), true, src.sensor, wantFront, src.size.width, src.size.height), null)
                    }
                }
            }
        }
    }

    /** 预计出的画面尺寸（开始共享时告诉 Dart 用；真正的尺寸在第一帧按变换矩阵定） */
    private fun expectedSize(src: CameraSource): Pair<Int, Int> {
        val swap = src.sensor % 180 == 90
        val nw = if (swap) src.size.height else src.size.width
        val nh = if (swap) src.size.width else src.size.height
        return if (extraRotation() % 180 == 90) nh to nw else nw to nh
    }

    /** 屏幕转了多少（顺时针度数）：画面要跟着转，才是看屏幕的人眼里正的方向 */
    private fun extraRotation() = (360 - rotation * 90) % 360

    private fun readRotation() = dm.getDisplay(Display.DEFAULT_DISPLAY)?.rotation ?: 0

    private fun onGl(f: () -> Unit): String? {
        var err: String? = null
        val latch = CountDownLatch(1)
        gl.post {
            try {
                f()
            } catch (e: Exception) {
                err = e.toString()
            } finally {
                latch.countDown()
            }
        }
        return if (latch.await(3, TimeUnit.SECONDS)) err else "camera gl timeout"
    }

    private fun setupGl() {
        eglDisplay = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
        val ver = IntArray(2)
        check(EGL14.eglInitialize(eglDisplay, ver, 0, ver, 1)) { "eglInitialize" }
        val attrs = intArrayOf(
            EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8, EGL14.EGL_ALPHA_SIZE, 8,
            EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT, EGL_RECORDABLE_ANDROID, 1, EGL14.EGL_NONE,
        )
        val cfg = arrayOfNulls<EGLConfig>(1)
        val n = IntArray(1)
        check(EGL14.eglChooseConfig(eglDisplay, attrs, 0, cfg, 0, 1, n, 0) && n[0] > 0) { "eglChooseConfig" }
        eglConfig = cfg[0]
        eglContext = EGL14.eglCreateContext(eglDisplay, eglConfig, EGL14.EGL_NO_CONTEXT, intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE), 0)
        check(eglContext != EGL14.EGL_NO_CONTEXT) { "eglCreateContext" }
        // 还没有编码器时用一个 1×1 的离屏表面；不支持就用无表面方式（EGL_KHR_surfaceless_context）
        pbuffer = EGL14.eglCreatePbufferSurface(eglDisplay, eglConfig, intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE), 0)
            ?: EGL14.EGL_NO_SURFACE
        check(EGL14.eglMakeCurrent(eglDisplay, pbuffer, pbuffer, eglContext)) { "eglMakeCurrent" }
        program = buildProgram()
        aPos = GLES20.glGetAttribLocation(program, "aPos")
        aTex = GLES20.glGetAttribLocation(program, "aTex")
        val t = IntArray(1)
        GLES20.glGenTextures(1, t, 0)
        tex = t[0]
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, tex)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
        val s = SurfaceTexture(tex)
        s.setOnFrameAvailableListener({ onFrame() }, gl)
        st = s
        stSurface = Surface(s)
    }

    /** 摄像头来了一帧（OpenGL 线程） */
    private fun onFrame() {
        if (released) return
        val s = st ?: return
        try {
            s.updateTexImage()
            s.getTransformMatrix(m)
            val size = camSize ?: return
            // 矩阵把 x、y 换过来 = 系统已经转了 90° / 270°，「自然方向」的画面宽高和摄像头出的相反
            val swapped = abs(m[4]) > abs(m[0])
            val nw = if (swapped) size.height else size.width
            val nh = if (swapped) size.width else size.height
            val extra = extraRotation()
            val ow = if (extra % 180 == 90) nh else nw
            val oh = if (extra % 180 == 90) nw else nh
            if (!ensureEncoder(ow, oh)) return
            // 正常的矩阵带一次上下翻转（行列式 < 0）；行列式 > 0 = 系统另外加了镜像（前置摄像头），去掉
            val mirrored = m[0] * m[5] - m[4] * m[1] > 0
            fillCoords(extra, mirrored)
            GLES20.glViewport(0, 0, ow, oh)
            GLES20.glClearColor(0f, 0f, 0f, 1f)
            GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT)
            GLES20.glUseProgram(program)
            GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
            GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, tex)
            GLES20.glEnableVertexAttribArray(aPos)
            GLES20.glVertexAttribPointer(aPos, 2, GLES20.GL_FLOAT, false, 0, quad)
            GLES20.glEnableVertexAttribArray(aTex)
            GLES20.glVertexAttribPointer(aTex, 2, GLES20.GL_FLOAT, false, 0, coords)
            GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
            EGLExt.eglPresentationTimeANDROID(eglDisplay, window, s.timestamp)
            EGL14.eglSwapBuffers(eglDisplay, window)
        } catch (e: Exception) {
            Log.w("VOC", "camera frame: $e")
        }
    }

    /** 画面尺寸变了（第一帧、翻转、横竖切换）就换一个编码器 */
    private fun ensureEncoder(w: Int, h: Int): Boolean {
        val e = encoder
        if (e != null && e.width == w && e.height == h && window != EGL14.EGL_NO_SURFACE) return true
        if (window != EGL14.EGL_NO_SURFACE) {
            EGL14.eglMakeCurrent(eglDisplay, pbuffer, pbuffer, eglContext)
            EGL14.eglDestroySurface(eglDisplay, window)
            window = EGL14.EGL_NO_SURFACE
        }
        e?.stop()
        encoder = null
        val ne = VideoEncoder(w, h, fps, bitrate(w, h))
        val win = EGL14.eglCreateWindowSurface(eglDisplay, eglConfig, ne.inputSurface, intArrayOf(EGL14.EGL_NONE), 0)
        if (win == null || win == EGL14.EGL_NO_SURFACE) {
            ne.stop()
            Log.w("VOC", "camera: eglCreateWindowSurface failed")
            return false
        }
        window = win
        EGL14.eglMakeCurrent(eglDisplay, window, window, eglContext)
        encoder = ne
        Log.i("VOC", "camera encoder ${w}x$h")
        return true
    }

    /**
     * 四个角在输出画面里的位置（u, v：0..1，左下为原点）→ 先去镜像，再反着转回「自然方向」，
     * 最后用 SurfaceTexture 的矩阵变成纹理坐标
     */
    private fun fillCoords(extra: Int, mirrored: Boolean) {
        val r = Math.toRadians(extra.toDouble())
        val c = cos(r).toFloat()
        val sn = sin(r).toFloat()
        coords.clear()
        for (i in 0 until 4) {
            var u = OUT_UV[i * 2]
            val v = OUT_UV[i * 2 + 1]
            if (mirrored) u = 1f - u
            val x = u - 0.5f
            val y = v - 0.5f
            val nx = x * c - y * sn + 0.5f
            val ny = x * sn + y * c + 0.5f
            coords.put(m[0] * nx + m[4] * ny + m[12])
            coords.put(m[1] * nx + m[5] * ny + m[13])
        }
        coords.position(0)
    }

    private fun buildProgram(): Int {
        fun shader(type: Int, src: String): Int {
            val s = GLES20.glCreateShader(type)
            GLES20.glShaderSource(s, src)
            GLES20.glCompileShader(s)
            val ok = IntArray(1)
            GLES20.glGetShaderiv(s, GLES20.GL_COMPILE_STATUS, ok, 0)
            check(ok[0] != 0) { "shader: ${GLES20.glGetShaderInfoLog(s)}" }
            return s
        }
        val p = GLES20.glCreateProgram()
        GLES20.glAttachShader(p, shader(GLES20.GL_VERTEX_SHADER, VERTEX))
        GLES20.glAttachShader(p, shader(GLES20.GL_FRAGMENT_SHADER, FRAGMENT))
        GLES20.glLinkProgram(p)
        val ok = IntArray(1)
        GLES20.glGetProgramiv(p, GLES20.GL_LINK_STATUS, ok, 0)
        check(ok[0] != 0) { "program: ${GLES20.glGetProgramInfoLog(p)}" }
        return p
    }

    companion object {
        private const val EGL_RECORDABLE_ANDROID = 0x3142
        /** 三角形带四个角在输出画面里的 u, v（和 quad 的位置一一对应） */
        private val OUT_UV = floatArrayOf(0f, 0f, 1f, 0f, 0f, 1f, 1f, 1f)
        private const val VERTEX = """
attribute vec4 aPos;
attribute vec2 aTex;
varying vec2 vTex;
void main() { gl_Position = aPos; vTex = aTex; }
"""
        private const val FRAGMENT = """#extension GL_OES_EGL_image_external : require
precision mediump float;
varying vec2 vTex;
uniform samplerExternalOES uTex;
void main() { gl_FragColor = texture2D(uTex, vTex); }
"""

        private fun floats(n: Int): FloatBuffer = ByteBuffer.allocateDirect(n * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()
    }
}
