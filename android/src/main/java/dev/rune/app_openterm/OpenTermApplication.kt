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
import android.view.View
import android.view.ViewGroup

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
    // With a hardware keyboard Android tints the focused view, which here is the whole app.
    override fun onActivityStarted(activity: Activity) = plainFocus(activity.window.decorView)

    private fun plainFocus(view: View) {
        view.defaultFocusHighlightEnabled = false
        if (view is ViewGroup) for (i in 0 until view.childCount) plainFocus(view.getChildAt(i))
    }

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
    private var starting = 0
    private val stopper = Runnable(::stop)
    var running: SessionService? = null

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
            main.removeCallbacks(stopper)
            if (title.isEmpty()) {
                // A dropped connection is gone for a moment before it waits for its next try.
                main.postDelayed(stopper, 2000)
            } else {
                val intent = Intent(app, SessionService::class.java).putExtra("title", title).putExtra("detail", detail)
                pending = intent
                running?.show(title, detail) ?: start(intent)
                foreground?.let(::requestNotifications)
            }
        }
    }

    // Android kills the app when a service is stopped before a pending foreground start reached it.
    fun stop() {
        main.removeCallbacks(stopper)
        pending = null
        retry = false
        if (starting > 0) return
        running = null
        app.stopService(Intent(app, SessionService::class.java))
    }

    fun started(service: SessionService?) {
        starting = maxOf(0, starting - 1)
        running = service
        if (pending == null) stop()
    }

    private fun start(intent: Intent) {
        try {
            notificationHidden = !notificationsAllowed()
            app.startForegroundService(intent)
            starting++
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
