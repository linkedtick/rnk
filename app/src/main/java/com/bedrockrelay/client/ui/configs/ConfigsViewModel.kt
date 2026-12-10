package com.bedrockrelay.client.ui.configs

import android.content.Context
import android.net.Uri
import com.bedrockrelay.client.config.ConfigRepository
import com.bedrockrelay.client.config.RelayConfiguration
import com.bedrockrelay.client.engine.EngineRepository
import com.bedrockrelay.client.logs.LogRepository
import com.bedrockrelay.client.ui.BaseViewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

data class ConfigsUiState(
    val configs: List<RelayConfiguration> = emptyList(),
    val activeId: String? = null,
    val engineRunning: Boolean = false
)

class ConfigsViewModel : BaseViewModel() {

    private val _uiState = MutableStateFlow(ConfigsUiState())
    val uiState: StateFlow<ConfigsUiState> = _uiState

    init {
        vmScope.launch {
            ConfigRepository.configs.collect { configs ->
                _uiState.update { it.copy(configs = configs) }
            }
        }
        vmScope.launch {
            ConfigRepository.activeId.collect { activeId ->
                _uiState.update { it.copy(activeId = activeId) }
            }
        }
        vmScope.launch {
            EngineRepository.status.collect { status ->
                _uiState.update { it.copy(engineRunning = status.isRunning) }
            }
        }
    }

    /** Validates and persists a new or edited configuration. */
    fun saveConfig(
        existing: RelayConfiguration?,
        name: String,
        host: String,
        serverPort: Int,
        localPort: Int
    ): Boolean {
        if (name.isBlank()) {
            notify("Enter a configuration name.", isError = true)
            return false
        }
        if (host.isBlank()) {
            notify("Enter a server address.", isError = true)
            return false
        }
        if (serverPort !in 1..65535 || localPort !in 1..65535) {
            notify("Ports must be between 1 and 65535.", isError = true)
            return false
        }
        return if (existing == null) {
            ConfigRepository.create(name, host, serverPort, localPort)
            notify("Configuration saved")
            true
        } else {
            ConfigRepository.update(
                existing.copy(
                    name = name.trim(),
                    host = host.trim(),
                    serverPort = serverPort,
                    localPort = localPort
                )
            )
            notify("Configuration updated")
            true
        }
    }

    fun renameConfig(id: String, newName: String) {
        if (newName.isBlank()) {
            notify("Enter a name.", isError = true)
            return
        }
        ConfigRepository.rename(id, newName)
        notify("Renamed")
    }

    fun deleteConfig(config: RelayConfiguration) {
        ConfigRepository.delete(config.id)
        notify("Deleted ${config.name}")
    }

    /** Marks the configuration as active; the caller restarts a running relay if needed. */
    fun loadConfig(config: RelayConfiguration) {
        vmScope.launch {
            ConfigRepository.setActive(config.id)
            val running = EngineRepository.status.value.isRunning
            if (running) {
                val result = EngineRepository.start(config.host, config.serverPort, config.localPort)
                if (result.ok) {
                    notify("Loaded ${config.name} · relay restarted")
                } else {
                    notify("Loaded ${config.name}, restart failed: ${result.error}", isError = true)
                }
            } else {
                notify("Loaded ${config.name}")
            }
        }
    }

    fun exportConfig(context: Context, uri: Uri, config: RelayConfiguration? = null) {
        vmScope.launch(Dispatchers.IO) {
            val ok = withContext(Dispatchers.IO) {
                try {
                    val text = if (config == null) {
                        ConfigRepository.exportJson()
                    } else {
                        org.json.JSONObject()
                            .put("format", 1)
                            .put("app", "bedrock-relay")
                            .put("configurations", org.json.JSONArray().put(config.toJson()))
                            .toString(2)
                    }
                    context.contentResolver.openOutputStream(uri)?.use { out ->
                        out.write(text.toByteArray(Charsets.UTF_8))
                        out.flush()
                        true
                    } ?: false
                } catch (t: Throwable) {
                    false
                }
            }
            if (ok) {
                notify("Exported ${config?.name ?: "configurations"}")
            } else {
                notify("Could not export configuration", isError = true)
            }
        }
    }

    fun importConfig(context: Context, uri: Uri) {
        vmScope.launch {
            val text = withContext(Dispatchers.IO) { ConfigRepository.readFrom(context, uri) }
            if (text == null) {
                notify("Could not read the selected file", isError = true)
                return@launch
            }
            val imported = try {
                ConfigRepository.parseImport(text)
            } catch (t: Throwable) {
                LogRepository.w("configs", "Import failed: ${t.message}")
                notify("Could not import configuration", isError = true)
                return@launch
            }
            val merged = ConfigRepository.mergeImported(imported)
            notify("Imported ${merged.size - (merged.size - imported.size).coerceAtLeast(0)} configurations")
        }
    }
}
