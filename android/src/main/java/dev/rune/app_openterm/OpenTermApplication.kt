package dev.rune.app_openterm

import android.Manifest
import android.app.Activity
import android.app.Application
import android.app.ForegroundServiceStartNotAllowedException
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log

class OpenTermApplication : Application(), Application.ActivityLifecycleCallbacks {
    override fun onCreate() {
        super.onCreate()
        registerActivityLifecycleCallbacks(this)
        System.loadLibrary("openterm")
        SessionBridge.attach(this)
    }

    override fun onActivityResumed(activity: Activity) = SessionBridge.resume(activity)
    override fun onActivityPaused(activity: Activity) = SessionBridge.pause(activity)
    override fun onActivityCreated(activity: Activity, state: Bundle?) {}
    override fun onActivityStarted(activity: Activity) {}
    override fun onActivityStopped(activity: Activity) {}
    override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) {}
    override fun onActivityDestroyed(activity: Activity) {}
}

internal object SessionBridge {
    private val main = Handler(Looper.getMainLooper())
    private lateinit var app: Application
    private var foreground: Activity? = null
    private var pending: Intent? = null
    private var retry = false
    private var notificationHidden = false

    @JvmStatic private external fun nativeAttach()
    @JvmStatic external fun nativeDisconnectAll()

    fun attach(application: Application) {
        app = application
        nativeAttach()
    }

    fun resume(activity: Activity) {
        foreground = activity
        if (pending != null) {
            requestNotifications(activity)
            // Android does not repost a foreground notification suppressed before the grant.
            if (retry || (notificationHidden && notificationsAllowed())) pending?.let(::start)
        }
    }

    fun pause(activity: Activity) {
        if (foreground === activity) foreground = null
    }

    private fun notificationsAllowed() = Build.VERSION.SDK_INT < 33 ||
        app.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun requestNotifications(activity: Activity) {
        if (notificationsAllowed()) return
        val prefs = app.getSharedPreferences("session_notifications", 0)
        if (prefs.getBoolean("asked", false)) return
        prefs.edit().putBoolean("asked", true).apply()
        activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 5341)
    }

    @JvmStatic fun sync(title: String, detail: String) {
        main.post {
            val intent = Intent(app, SessionService::class.java)
            if (title.isEmpty()) {
                pending = null
                retry = false
                app.stopService(intent)
            } else {
                intent.putExtra("title", title).putExtra("detail", detail)
                pending = intent
                start(intent)
                foreground?.let(::requestNotifications)
            }
        }
    }

    private fun start(intent: Intent) {
        try {
            notificationHidden = !notificationsAllowed()
            app.startForegroundService(intent)
            retry = false
        } catch (error: IllegalStateException) {
            startDenied(error)
        }
    }

    fun startDenied(error: IllegalStateException) {
        if (Build.VERSION.SDK_INT >= 31 && error !is ForegroundServiceStartNotAllowedException) throw error
        retry = true
        Log.w("OpenTerm", "Background service start denied; retrying on resume", error)
    }
}
