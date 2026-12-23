package dev.rune.app_openterm

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.PowerManager
import dev.hobel.HobelActivity

class SessionService : Service() {
    private var wake: PowerManager.WakeLock? = null
    private var wifi: WifiManager.WifiLock? = null

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == DISCONNECT) {
            disconnect()
            return START_NOT_STICKY
        }
        val title = intent?.getStringExtra("title")
        if (title.isNullOrEmpty()) {
            stopSelf(startId)
            return START_NOT_STICKY
        }
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "SSH connections", NotificationManager.IMPORTANCE_LOW))
        val open = Intent(this, HobelActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        val close = Intent(this, SessionService::class.java).setAction(DISCONNECT)
        val notification = Notification.Builder(this, CHANNEL)
            .setSmallIcon(resources.getIdentifier("ic_stat_openterm", "drawable", packageName))
            .setContentTitle(title)
            .setContentText(intent.getStringExtra("detail"))
            .setContentIntent(PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE))
            .setOngoing(true).setOnlyAlertOnce(true).setShowWhen(false)
            .setCategory(Notification.CATEGORY_SERVICE).setVisibility(Notification.VISIBILITY_PRIVATE)
            .addAction(Notification.Action.Builder(null, "Disconnect all", PendingIntent.getService(this, 1, close, PendingIntent.FLAG_IMMUTABLE)).build())
            .build()
        try {
            if (Build.VERSION.SDK_INT >= 34) {
                startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
            } else {
                startForeground(ID, notification)
            }
        } catch (error: IllegalStateException) {
            SessionBridge.startDenied(error)
            stopSelf(startId)
            return START_NOT_STICKY
        }
        if (wake == null) {
            wake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "OpenTerm:SSH").apply { acquire() }
            @Suppress("DEPRECATION")
            wifi = applicationContext.getSystemService(WifiManager::class.java)?.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "OpenTerm:SSH")?.apply { acquire() }
        }
        return START_NOT_STICKY
    }

    private fun disconnect() {
        SessionBridge.nativeDisconnectAll()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onTimeout(startId: Int) = disconnect()
    override fun onTimeout(startId: Int, fgsType: Int) = disconnect()

    override fun onDestroy() {
        wifi?.release()
        wake?.release()
        super.onDestroy()
    }

    private companion object {
        const val CHANNEL = "ssh_sessions"
        const val ID = 14122
        const val DISCONNECT = "dev.rune.app_openterm.DISCONNECT_ALL"
    }
}
