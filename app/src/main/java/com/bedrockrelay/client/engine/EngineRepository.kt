package com.bedrockrelay.client.engine

import com.bedrockrelay.client.logs.LogRepository
import com.bedrockrelay.client.settings.AppSettings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/**
 * Single source of truth for relay engine state.
 *
 * All native calls run on [Dispatchers.IO]; results are published through
 * [StateFlow]s that the UI observes. The repository polls the engine for
 * status and log entries while the process is alive.
 */
object EngineRepository {

    const val TAG = "Engine"
    const val MINECRAFT_VERSION = "1.26.66"
    const val PROTOCOL_VERSION = 2225
    const val DEFAULT_SERVER_PORT = 19132

    private val _info = MutableStateFlow(
        EngineInfo(
            available = false,
            engineVersion = null,
            minecraftVersion = MINECRAFT_VERSION,
            protocol = PROTOCOL_VERSION,
            message = "initializing"
        )
    )
    val info: StateFlow<EngineInfo> = _info

    private val _status = MutableStateFlow(EngineStatus(state = EngineState.INITIALIZING))
    val status: StateFlow<EngineStatus> = _status

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var pollJob: Job? = null
    private var lastEngineLogId = 0L
    @Volatile
    private var started = false

    fun initialize() {
        if (started) return
        started = true
        scope.launch {
            loadEngine()
            startPolling()
        }
    }

    private suspend fun loadEngine() = withContext(Dispatchers.IO) {
        if (!NativeEngineBridge.isLoaded) {
            val reason = NativeEngineBridge.loadError ?: "library not found"
            _info.value = EngineInfo(
                available = false,
                engineVersion = null,
                minecraftVersion = MINECRAFT_VERSION,
                protocol = PROTOCOL_VERSION,
                message = reason
            )
            _status.value = EngineStatus(state = EngineState.UNAVAILABLE, error = reason)
            LogRepository.e(TAG, "Native relay engine unavailable: $reason")
            return@withContext
        }
        try {
            val raw = NativeEngineBridge.nativeInit()
            val json = JSONObject(raw)
            if (json.optBoolean("ok", false)) {
                val version = json.optString("engine_version", null)
                _info.value = EngineInfo(
                    available = true,
                    engineVersion = version.ifBlank { null },
                    minecraftVersion = json.optString("mc_version", MINECRAFT_VERSION),
                    protocol = json.optInt("protocol", PROTOCOL_VERSION),
                    message = null
                )
                LogRepository.i(TAG, "Engine initialized (build ${version.ifBlank { "unknown" }})")
                refreshStatusLocked()
            } else {
                val error = json.optString("error", "initialization failed")
                _info.value = _info.value.copy(available = true, message = error)
                _status.value = EngineStatus(state = EngineState.ERROR, error = error)
                LogRepository.e(TAG, "Engine initialization failed: $error")
            }
        } catch (t: Throwable) {
            val message = t.message ?: t.javaClass.simpleName
            _info.value = _info.value.copy(available = false, message = message)
            _status.value = EngineStatus(state = EngineState.UNAVAILABLE, error = message)
            LogRepository.e(TAG, "Engine initialization crashed: $message")
        }
    }

    private fun startPolling() {
        pollJob?.cancel()
        pollJob = scope.launch {
            while (isActive) {
                val settings = AppSettings.settings.value
                val interval = if (settings.lowPowerMode) {
                    maxOf(settings.pollIntervalMs, 5000)
                } else {
                    settings.pollIntervalMs
                }
                if (NativeEngineBridge.isLoaded) {
                    refreshStatusLocked()
                    drainEngineLogs()
                }
                delay(interval.toLong().coerceIn(250L, 10_000L))
            }
        }
    }

    /** Reads native status and republishes it. Safe to call from any thread. */
    fun refreshStatus() {
        scope.launch { refreshStatusLocked() }
    }

    private fun refreshStatusLocked() {
        if (!NativeEngineBridge.isLoaded) return
        try {
            val json = JSONObject(NativeEngineBridge.nativeStatus())
            val state = when (json.optString("state", "idle")) {
                "starting" -> EngineState.STARTING
                "running" -> EngineState.RUNNING
                "stopping" -> EngineState.STOPPING
                "error" -> EngineState.ERROR
                "idle" -> EngineState.IDLE
                else -> EngineState.UNAVAILABLE
            }
            val error = json.optString("error", null)?.takeIf { it.isNotBlank() }
            _status.value = EngineStatus(
                state = state,
                serverHost = json.optString("server", null)?.takeIf { it.isNotBlank() },
                serverPort = json.optInt("server_port", 0),
                localPort = json.optInt("local_port", 0),
                activePeers = json.optInt("peers", 0),
                packetsIn = json.optLong("packets_in", 0),
                packetsOut = json.optLong("packets_out", 0),
                bytesIn = json.optLong("bytes_in", 0),
                bytesOut = json.optLong("bytes_out", 0),
                uptimeMs = json.optLong("uptime_ms", 0),
                error = error
            )
            if (state == EngineState.ERROR && error != null) {
                LogRepository.e(TAG, "Engine error: $error")
            }
        } catch (t: Throwable) {
            LogRepository.w(TAG, "Status poll failed: ${t.message}")
        }
    }

    private fun drainEngineLogs() {
        try {
            val json = JSONObject(NativeEngineBridge.nativePollLogs(lastEngineLogId))
            if (!json.optBoolean("ok", false)) return
            val array = json.optJSONArray("logs") ?: return
            for (i in 0 until array.length()) {
                val item = array.getJSONObject(i)
                val id = item.optLong("id", 0)
                if (id > lastEngineLogId) lastEngineLogId = id
                LogRepository.log(
                    level = com.bedrockrelay.client.logs.LogLevel.fromWire(item.optString("level")),
                    tag = item.optString("tag", "engine"),
                    message = item.optString("msg", ""),
                    timestampMs = item.optLong("ts", System.currentTimeMillis())
                )
            }
        } catch (t: Throwable) {
            LogRepository.w(TAG, "Log poll failed: ${t.message}")
        }
    }

    /**
     * Starts the relay. Suspends until the native call returns; the resulting
     * status is refreshed immediately so the UI reflects reality.
     */
    suspend fun start(host: String, port: Int, localPort: Int): EngineResult =
        withContext(Dispatchers.IO) {
            if (!NativeEngineBridge.isLoaded) {
                return@withContext EngineResult(false, NativeEngineBridge.loadError ?: "engine unavailable")
            }
            _status.value = _status.value.copy(state = EngineState.STARTING, error = null)
            LogRepository.i(TAG, "Starting relay: 127.0.0.1:$localPort -> $host:$port")
            try {
                val json = JSONObject(NativeEngineBridge.nativeStart(host, port, localPort))
                if (json.optBoolean("ok", false)) {
                    refreshStatusLocked()
                    EngineResult(true, null)
                } else {
                    val error = json.optString("error", "start failed")
                    refreshStatusLocked()
                    LogRepository.e(TAG, "Start failed: $error")
                    EngineResult(false, error)
                }
            } catch (t: Throwable) {
                val error = t.message ?: t.javaClass.simpleName
                refreshStatusLocked()
                LogRepository.e(TAG, "Start crashed: $error")
                EngineResult(false, error)
            }
        }

    suspend fun stop(): EngineResult = withContext(Dispatchers.IO) {
        if (!NativeEngineBridge.isLoaded) {
            return@withContext EngineResult(false, NativeEngineBridge.loadError ?: "engine unavailable")
        }
        _status.value = _status.value.copy(state = EngineState.STOPPING)
        LogRepository.i(TAG, "Stopping relay")
        try {
            val json = JSONObject(NativeEngineBridge.nativeStop())
            refreshStatusLocked()
            val ok = json.optBoolean("ok", false)
            if (!ok) LogRepository.w(TAG, "Stop reported: ${json.optString("error", "unknown")}")
            EngineResult(ok, if (ok) null else json.optString("error", "stop failed"))
        } catch (t: Throwable) {
            refreshStatusLocked()
            EngineResult(false, t.message ?: t.javaClass.simpleName)
        }
    }

    /** Performs a real network ping; never invents a result. */
    suspend fun ping(host: String, port: Int): PingResult = withContext(Dispatchers.IO) {
        if (!NativeEngineBridge.isLoaded) {
            return@withContext PingResult(reachable = false, error = NativeEngineBridge.loadError ?: "engine unavailable")
        }
        try {
            val json = JSONObject(NativeEngineBridge.nativePing(host, port))
            if (json.optBoolean("ok", false)) {
                PingResult(
                    reachable = true,
                    rttMs = json.optLong("rtt_ms", -1),
                    serverVersion = json.optString("server_version", null)?.takeIf { it.isNotBlank() },
                    motd = json.optString("motd", null)?.takeIf { it.isNotBlank() }
                )
            } else {
                PingResult(reachable = false, error = json.optString("error", "no reply"))
            }
        } catch (t: Throwable) {
            PingResult(reachable = false, error = t.message ?: t.javaClass.simpleName)
        }
    }

    data class EngineResult(val ok: Boolean, val error: String?)
}
