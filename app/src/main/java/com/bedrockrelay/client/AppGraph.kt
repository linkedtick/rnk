package com.bedrockrelay.client

import android.content.Context
import com.bedrockrelay.client.accounts.AccountManager
import com.bedrockrelay.client.config.ConfigRepository
import com.bedrockrelay.client.engine.EngineRepository
import com.bedrockrelay.client.logs.LogRepository
import com.bedrockrelay.client.settings.AppSettings

/**
 * Lightweight service locator. The graph is built once in
 * [RelayApplication.onCreate] and consumed by ViewModels — no DI framework
 * is required for an app of this size, and every dependency stays swappable.
 */
object AppGraph {

    @Volatile
    private var initialized = false

    @Synchronized
    fun initialize(context: Context) {
        if (initialized) return
        val app = context.applicationContext
        AppSettings.initialize(app)
        LogRepository.initialize(app)
        // Apply configured log limits immediately.
        val settings = AppSettings.settings.value
        LogRepository.setMinLevel(settings.logLevel)
        LogRepository.setCapacity(settings.logBufferSize)
        AccountManager.initialize(app)
        ConfigRepository.initialize(app)
        initialized = true
        LogRepository.i(
            "app",
            "Bedrock Relay Client started (target Minecraft 1.26.66, protocol 2225)"
        )
        // Engine initialization + status polling happen off the main thread.
        EngineRepository.initialize()
    }
}
