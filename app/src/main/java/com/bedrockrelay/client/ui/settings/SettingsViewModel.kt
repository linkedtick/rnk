package com.bedrockrelay.client.ui.settings

import com.bedrockrelay.client.RelayApplication
import com.bedrockrelay.client.logs.LogLevel
import com.bedrockrelay.client.settings.AppSettings
import com.bedrockrelay.client.settings.Settings
import com.bedrockrelay.client.ui.BaseViewModel
import kotlinx.coroutines.flow.StateFlow

class SettingsViewModel : BaseViewModel() {

    val settings: StateFlow<Settings> = AppSettings.settings

    fun setThemeMode(mode: Int) {
        AppSettings.update { it.copy(themeMode = mode) }
        RelayApplication.applyThemeMode(mode)
    }

    fun setDynamicColor(enabled: Boolean) {
        AppSettings.update { it.copy(dynamicColor = enabled) }
    }

    fun setReduceAnimations(enabled: Boolean) {
        AppSettings.update { it.copy(reduceAnimations = enabled) }
    }

    fun setDefaultServer(host: String, port: Int) {
        AppSettings.update { it.copy(defaultServer = host.trim(), defaultServerPort = port) }
        notify("Default server saved")
    }

    fun setLocalPort(port: Int) {
        if (port !in 1..65535) {
            notify("Port must be between 1 and 65535.", isError = true)
            return
        }
        AppSettings.update { it.copy(localPort = port) }
        notify("Local relay port set to $port")
    }

    fun setKeepScreenOn(enabled: Boolean) {
        AppSettings.update { it.copy(keepScreenOn = enabled) }
    }

    fun setLogLevel(level: LogLevel) {
        AppSettings.update { it.copy(logLevel = level) }
    }

    fun setLogBufferSize(size: Int) {
        AppSettings.update { it.copy(logBufferSize = size) }
    }

    fun setAutoScroll(enabled: Boolean) {
        AppSettings.update { it.copy(autoScrollLogs = enabled) }
    }

    fun setPollInterval(intervalMs: Int) {
        AppSettings.update { it.copy(pollIntervalMs = intervalMs) }
    }

    fun setLowPower(enabled: Boolean) {
        AppSettings.update { it.copy(lowPowerMode = enabled) }
        if (enabled) {
            // Low power mode also silences decorative motion.
            AppSettings.update { it.copy(reduceAnimations = true) }
        }
    }
}
