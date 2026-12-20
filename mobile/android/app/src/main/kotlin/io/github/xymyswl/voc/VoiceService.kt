package io.github.xymyswl.voc

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

/**
 * 在语音频道里时的前台服务：Android 只允许前台服务在后台继续用麦克风，所以切到别的应用、锁屏时语音不断。
 * 共享屏幕 / 摄像头时再加上对应的类型（Android 14 起录屏必须在「媒体投影」类型的前台服务里开始），
 * 由这里启动 ShareController。通知栏显示「VOC 语音中」，点一下回到 VOC。
 */
class VoiceService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val nm = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(NotificationChannel(CHANNEL, "Voice", NotificationManager.IMPORTANCE_LOW))
        }
        if (intent?.hasExtra("title") == true) title = intent.getStringExtra("title") ?: title
        if (intent?.hasExtra("text") == true) text = intent.getStringExtra("text") ?: text
        val share = intent?.getStringExtra("share")
        val open = PendingIntent.getActivity(
            this, 0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val n: Notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_voc)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setContentIntent(open)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .build()
        var type = 0
        if (Build.VERSION.SDK_INT >= 30) {
            type = ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            if (share == "screen") type = type or ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
            if (share == "camera") type = type or ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
        }
        ServiceCompat.startForeground(this, 1, n, type)
        when (share) {
            "screen" -> {
                val data: Intent? = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra("data", Intent::class.java)
                else @Suppress("DEPRECATION") intent.getParcelableExtra("data")
                if (data != null) ShareController.startScreen(this, intent.getIntExtra("code", 0), data)
                else ShareController.onStarted?.invoke(null, "no consent")
            }
            "camera" -> ShareController.startCamera(this, intent.getBooleanExtra("front", true))
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        ShareController.stop()
        super.onDestroy()
    }

    companion object {
        private const val CHANNEL = "voice"
        private var title = "VOC"
        private var text = ""
    }
}
