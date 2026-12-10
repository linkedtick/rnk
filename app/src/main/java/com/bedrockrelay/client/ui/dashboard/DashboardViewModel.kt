package com.bedrockrelay.client.ui.dashboard

import android.content.Context
import com.bedrockrelay.client.accounts.AccountManager
import com.bedrockrelay.client.config.ConfigRepository
import com.bedrockrelay.client.engine.EngineInfo
import com.bedrockrelay.client.engine.EngineRepository
import com.bedrockrelay.client.engine.EngineState
import com.bedrockrelay.client.engine.EngineStatus
import com.bedrockrelay.client.engine.MinecraftDetector
import com.bedrockrelay.client.engine.MinecraftInstall
import com.bedrockrelay.client.engine.PingResult
import com.bedrockrelay.client.logs.LogRepository
import com.bedrockrelay.client.settings.AppSettings
import com.bedrockrelay.client.ui.BaseViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class DashboardUiState(
    val engineInfo: EngineInfo? = null,
    val engineStatus: EngineStatus = EngineStatus(),
    val minecraft: MinecraftInstall? = null,
    val serverHost: String = "",
    val serverPort: Int = EngineRepository.DEFAULT_SERVER_PORT,
    val localPort: Int = 19132,
    val serverLabel: String = "",
    val ping: PingResult? = null,
    val pinging: Boolean = false,
    val accountLabel: String? = null
) {
    val minecraftReady: Boolean get() = minecraft?.installed == true
    val engineAvailable: Boolean get() = engineInfo?.available == true
    val running: Boolean get() = engineStatus.state == EngineState.RUNNING
    val busy: Boolean get() = engineStatus.isBusy
    val hasTarget: Boolean get() = serverHost.isNotBlank()
}

class DashboardViewModel : BaseViewModel() {

    private val _uiState = MutableStateFlow(DashboardUiState())
    val uiState: StateFlow<DashboardUiState> = _uiState

    init {
        vmScope.launch {
            EngineRepository.info.collect { info ->
                _uiState.update { it.copy(engineInfo = info) }
            }
        }
        vmScope.launch {
            EngineRepository.status.collect { status ->
                _uiState.update { it.copy(engineStatus = status) }
            }
        }
        vmScope.launch {
            ConfigRepository.activeId.collect {
                syncTarget()
            }
        }
        vmScope.launch {
            AppSettings.settings.collect { settings ->
                _uiState.update { it.copy(localPort = settings.localPort) }
                syncTarget()
            }
        }
        vmScope.launch {
            AccountManager.activeId.collect {
                _uiState.update { it.copy(accountLabel = AccountManager.activeAccount()?.label) }
            }
        }
    }

    private fun syncTarget() {
        val active = ConfigRepository.activeConfig()
        val settings = AppSettings.settings.value
        val host = active?.host ?: settings.defaultServer
        val port = active?.serverPort ?: settings.defaultServerPort
        _uiState.update {
            it.copy(
                serverHost = host,
                serverPort = port,
                serverLabel = when {
                    active != null -> active.name
                    host.isNotBlank() -> "Default"
                    else -> ""
                }
            )
        }
    }

    /** Re-runs the real PackageManager lookup for Minecraft. */
    fun refreshMinecraft(context: Context) {
        vmScope.launch {
            val install = MinecraftDetector.detect(context)
            _uiState.update { it.copy(minecraft = install) }
        }
    }

    fun startRelay() {
        val state = _uiState.value
        if (!state.hasTarget) {
            notify("Set a server address in Configurations or Settings first.", isError = true)
            return
        }
        if (!state.engineAvailable) {
            notify("The native relay engine is not available in this build.", isError = true)
            return
        }
        vmScope.launch {
            val result = EngineRepository.start(
                host = state.serverHost,
                port = state.serverPort,
                localPort = state.localPort
            )
            if (result.ok) {
                notify("Relay started → ${state.serverHost}:${state.serverPort}")
                ping()
            } else {
                notify("Could not start the relay: ${result.error}", isError = true)
            }
        }
    }

    fun stopRelay() {
        vmScope.launch {
            val result = EngineRepository.stop()
            if (result.ok) {
                notify("Relay stopped")
            } else {
                notify("Stop reported: ${result.error}", isError = true)
            }
        }
    }

    fun ping() {
        val state = _uiState.value
        if (!state.hasTarget) return
        _uiState.update { it.copy(pinging = true) }
        vmScope.launch {
            val result = EngineRepository.ping(state.serverHost, state.serverPort)
            _uiState.update { it.copy(ping = result, pinging = false) }
            if (result.reachable) {
                LogRepository.i(
                    "ping",
                    "${state.serverHost}:${state.serverPort} reachable in ${result.rttMs} ms"
                )
            } else {
                LogRepository.w(
                    "ping",
                    "${state.serverHost}:${state.serverPort} unreachable (${result.error})"
                )
            }
        }
    }
}
