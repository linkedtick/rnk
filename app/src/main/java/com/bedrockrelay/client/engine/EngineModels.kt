package com.bedrockrelay.client.engine

/**
 * Lifecycle of the native relay engine. Every value in this file is produced
 * from real engine state — nothing here is simulated.
 */
enum class EngineState {
    /** The native library failed to load or reported itself unusable. */
    UNAVAILABLE,

    /** The engine library is present but has not finished initializing. */
    INITIALIZING,

    /** Engine is loaded and idle — ready to accept a start request. */
    IDLE,

    /** A start request was issued; the engine is binding sockets / resolving DNS. */
    STARTING,

    /** The relay is listening and forwarding traffic. */
    RUNNING,

    /** A stop request was issued; the engine is shutting sockets down. */
    STOPPING,

    /** The engine reported an error. See [EngineStatus.error]. */
    ERROR
}

data class EngineStatus(
    val state: EngineState = EngineState.INITIALIZING,
    val serverHost: String? = null,
    val serverPort: Int = 0,
    val localPort: Int = 0,
    val activePeers: Int = 0,
    val packetsIn: Long = 0,
    val packetsOut: Long = 0,
    val bytesIn: Long = 0,
    val bytesOut: Long = 0,
    val uptimeMs: Long = 0,
    val error: String? = null
) {
    val isRunning: Boolean get() = state == EngineState.RUNNING
    val isBusy: Boolean get() = state == EngineState.STARTING || state == EngineState.STOPPING
}

/** Result of loading (or failing to load) the native engine. */
data class EngineInfo(
    val available: Boolean,
    val engineVersion: String?,
    val minecraftVersion: String,
    val protocol: Int,
    val message: String?
)

/** Result of a real RakNet ping against the configured server. */
data class PingResult(
    val reachable: Boolean,
    val rttMs: Long = -1L,
    val serverVersion: String? = null,
    val motd: String? = null,
    val error: String? = null
)

/** What the device actually has installed, resolved through PackageManager. */
data class MinecraftInstall(
    val installed: Boolean,
    val versionName: String?,
    val packageName: String?
)
