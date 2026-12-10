package com.bedrockrelay.client.settings

import android.content.Context
import androidx.core.content.edit
import com.bedrockrelay.client.logs.LogLevel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Application settings, persisted to SharedPreferences and exposed as a
 * [StateFlow] so every screen reacts to changes immediately.
 */
data class Settings(
    val themeMode: Int = THEME_DARK,
    val dynamicColor: Boolean = false,
    val reduceAnimations: Boolean = false,
    val defaultServer: String = "",
    val defaultServerPort: Int = 19132,
    val localPort: Int = 19132,
    val keepScreenOn: Boolean = false,
    val logLevel: LogLevel = LogLevel.INFO,
    val logBufferSize: Int = 500,
    val autoScrollLogs: Boolean = true,
    val pollIntervalMs: Int = 1000,
    val lowPowerMode: Boolean = false
) {
    companion object {
        const val THEME_DARK = 0
        const val THEME_SYSTEM = 1
    }
}

object AppSettings {

    private const val PREFS = "relay_settings"

    private val _settings = MutableStateFlow(Settings())
    val settings: StateFlow<Settings> = _settings

    private var appContext: Context? = null

    fun initialize(context: Context) {
        appContext = context.applicationContext
        val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        _settings.value = Settings(
            themeMode = prefs.getInt("themeMode", Settings.THEME_DARK),
            dynamicColor = prefs.getBoolean("dynamicColor", false),
            reduceAnimations = prefs.getBoolean("reduceAnimations", false),
            defaultServer = prefs.getString("defaultServer", "") ?: "",
            defaultServerPort = prefs.getInt("defaultServerPort", 19132),
            localPort = prefs.getInt("localPort", 19132),
            keepScreenOn = prefs.getBoolean("keepScreenOn", false),
            logLevel = LogLevel.fromWire(prefs.getString("logLevel", LogLevel.INFO.name)),
            logBufferSize = prefs.getInt("logBufferSize", 500),
            autoScrollLogs = prefs.getBoolean("autoScrollLogs", true),
            pollIntervalMs = prefs.getInt("pollIntervalMs", 1000),
            lowPowerMode = prefs.getBoolean("lowPowerMode", false)
        )
    }

    fun update(transform: (Settings) -> Settings) {
        val updated = transform(_settings.value)
        _settings.value = updated
        persist(updated)
    }

    private fun persist(s: Settings) {
        val prefs = appContext?.getSharedPreferences(PREFS, Context.MODE_PRIVATE) ?: return
        prefs.edit {
            putInt("themeMode", s.themeMode)
            putBoolean("dynamicColor", s.dynamicColor)
            putBoolean("reduceAnimations", s.reduceAnimations)
            putString("defaultServer", s.defaultServer)
            putInt("defaultServerPort", s.defaultServerPort)
            putInt("localPort", s.localPort)
            putBoolean("keepScreenOn", s.keepScreenOn)
            putString("logLevel", s.logLevel.name)
            putInt("logBufferSize", s.logBufferSize)
            putBoolean("autoScrollLogs", s.autoScrollLogs)
            putInt("pollIntervalMs", s.pollIntervalMs)
            putBoolean("lowPowerMode", s.lowPowerMode)
        }
    }
}
