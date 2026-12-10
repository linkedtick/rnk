package com.bedrockrelay.client.ui.logs

import android.content.Context
import android.net.Uri
import com.bedrockrelay.client.logs.LogEntry
import com.bedrockrelay.client.logs.LogLevel
import com.bedrockrelay.client.logs.LogRepository
import com.bedrockrelay.client.settings.AppSettings
import com.bedrockrelay.client.ui.BaseViewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

data class LogsUiState(
    val entries: List<LogEntry> = emptyList(),
    val total: Int = 0,
    val minimumLevel: LogLevel? = null,
    val autoScroll: Boolean = true
)

class LogsViewModel : BaseViewModel() {

    private val filter = MutableStateFlow<LogLevel?>(null)

    private val _uiState = MutableStateFlow(LogsUiState())
    val uiState: StateFlow<LogsUiState> = _uiState

    init {
        vmScope.launch {
            LogRepository.entries.collect { entries ->
                recompute(entries, filter.value, _uiState.value.autoScroll)
            }
        }
        vmScope.launch {
            filter.collect { level ->
                recompute(LogRepository.entries.value, level, _uiState.value.autoScroll)
            }
        }
        vmScope.launch {
            AppSettings.settings.collect { settings ->
                _uiState.update { it.copy(autoScroll = settings.autoScrollLogs) }
            }
        }
    }

    private fun recompute(entries: List<LogEntry>, level: LogLevel?, autoScroll: Boolean) {
        val filtered = if (level == null) {
            entries
        } else {
            entries.filter { it.level.ordinal >= level.ordinal }
        }
        _uiState.value = LogsUiState(
            entries = filtered,
            total = entries.size,
            minimumLevel = level,
            autoScroll = autoScroll
        )
    }

    fun setFilter(level: LogLevel?) {
        filter.value = level
    }

    fun setAutoScroll(enabled: Boolean) {
        AppSettings.update { it.copy(autoScrollLogs = enabled) }
    }

    fun clear() {
        LogRepository.clear()
        notify("Logs cleared")
    }

    fun export(context: Context, uri: Uri) {
        vmScope.launch(Dispatchers.IO) {
            val ok = LogRepository.exportTo(context, uri)
            withContext(Dispatchers.Main) {
                if (ok) notify("Logs exported") else notify("Could not export logs", isError = true)
            }
        }
    }
}
