package com.bedrockrelay.client

import android.app.Application
import androidx.appcompat.app.AppCompatDelegate
import com.bedrockrelay.client.logs.LogRepository
import com.bedrockrelay.client.settings.AppSettings
import com.bedrockrelay.client.settings.Settings

class RelayApplication : Application() {

    override fun onCreate() {
        super.onCreate()

        AppSettings.initialize(this)
        applyThemeMode(AppSettings.settings.value.themeMode)

        AppGraph.initialize(this)

        // Route uncaught crashes into the in-app log so they show up in Logs.
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, throwable ->
            runCatching {
                LogRepository.e(
                    "crash",
                    "${thread.name}: ${throwable.javaClass.simpleName}: ${throwable.message}"
                )
            }
            previous?.uncaughtException(thread, throwable)
        }
    }

    companion object {
        fun applyThemeMode(mode: Int) {
            AppCompatDelegate.setDefaultNightMode(
                if (mode == Settings.THEME_SYSTEM) {
                    AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM
                } else {
                    AppCompatDelegate.MODE_NIGHT_YES
                }
            )
        }
    }
}
