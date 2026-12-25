package com.faforever.rustclient

import android.app.Activity
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin

private const val CHANNEL = "sign-in"
private const val NOTIFICATION = 1

// Runs while the browser has the sign-in (`sign_in_hold` on the Rust side). The
// browser answers on the loopback, and Android drops what is sent to an app in
// the background, more so with battery saver on; an app with a foreground
// service keeps its network. Not a short service: those do not keep it.
//
// The client does not ask for the notification permission for this. Without it
// the service runs all the same, and only its notification is not shown.
class SignInService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      getSystemService(NotificationManager::class.java).createNotificationChannel(
        NotificationChannel(CHANNEL, getString(R.string.sign_in_channel), NotificationManager.IMPORTANCE_LOW),
      )
    }
    val client = PendingIntent.getActivity(
      this,
      0,
      Intent(this, MainActivity::class.java),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    val notification = NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(android.R.drawable.ic_lock_lock)
      .setContentTitle(getString(R.string.app_name))
      .setContentText(getString(R.string.sign_in_waiting))
      .setContentIntent(client)
      .setOngoing(true)
      .build()
    try {
      ServiceCompat.startForeground(this, NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    } catch (error: RuntimeException) {
      // The system can refuse it. The sign-in then goes on without.
      Log.w("SignInService", "no foreground service for the sign-in", error)
      stopSelf()
    }
    return START_NOT_STICKY
  }
}

@TauriPlugin
class SignInPlugin(private val activity: Activity) : Plugin(activity) {
  // Not startForegroundService: that ends the app when the service is stopped
  // before it came up, and the client is in front here, which allows this one.
  @Command
  fun hold(invoke: Invoke) {
    try {
      activity.startService(Intent(activity, SignInService::class.java))
      invoke.resolve()
    } catch (error: RuntimeException) {
      invoke.reject(error.message ?: "the service could not be started")
    }
  }

  @Command
  fun release(invoke: Invoke) {
    activity.stopService(Intent(activity, SignInService::class.java))
    invoke.resolve()
  }
}
