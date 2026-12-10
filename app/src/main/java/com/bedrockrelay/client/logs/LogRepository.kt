package com.bedrockrelay.client.logs

import android.content.Context
import android.net.Uri
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

enum class LogLevel(val label: String) {
    DEBUG("DEBUG"),
    INFO("INFO"),
    WARN("WARN"),
    ERROR("ERROR");

    companion object {
        fun fromWire(value: String?): LogLevel = when (value?.lowercase(Locale.US)) {
            "debug" -> DEBUG
            "warn", "warning" -> WARN
            "error" -> ERROR
            else -> INFO
        }
    }
}

data class LogEntry(
    val id: Long,
    val timestampMs: Long,
    val level: LogLevel,
    val tag: String,
    val message: String
)

/**
 * In-memory ring buffer of application + engine log entries.
 * The UI observes [entries]; new entries are appended from any thread.
 */
object LogRepository {

    private const val PREFS = "relay_logs"
    private const val KEY_AUTOSAVE = "autosave" // reserved for future persistence

    private val _entries = MutableStateFlow<List<LogEntry>>(emptyList())
    val entries: StateFlow<List<LogEntry>> = _entries

    private var nextId = 1L
    private var minLevel: LogLevel = LogLevel.DEBUG
    private var capacity: Int = 500

    fun initialize(context: Context) {
        // Logs are intentionally memory-only; nothing sensitive is persisted.
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE) // touch for early failure detection
    }

    fun setMinLevel(level: LogLevel) {
        minLevel = level
        trim()
    }

    fun setCapacity(newCapacity: Int) {
        capacity = newCapacity.coerceIn(50, 10_000)
        trim()
    }

    @Synchronized
    fun log(level: LogLevel, tag: String, message: String, timestampMs: Long = System.currentTimeMillis()) {
        if (level.ordinal < minLevel.ordinal) return
        val entry = LogEntry(nextId++, timestampMs, level, tag, message)
        val current = _entries.value
        val updated = if (current.size >= capacity) {
            ArrayList<LogEntry>(capacity).apply {
                addAll(current.subList(current.size - capacity + 1, current.size))
                add(entry)
            }
        } else {
            ArrayList<LogEntry>(current.size + 1).apply {
                addAll(current)
                add(entry)
            }
        }
        _entries.value = updated
    }

    fun d(tag: String, message: String) = log(LogLevel.DEBUG, tag, message)
    fun i(tag: String, message: String) = log(LogLevel.INFO, tag, message)
    fun w(tag: String, message: String) = log(LogLevel.WARN, tag, message)
    fun e(tag: String, message: String) = log(LogLevel.ERROR, tag, message)

    @Synchronized
    fun clear() {
        _entries.value = emptyList()
    }

    private fun trim() {
        val current = _entries.value
        if (current.size > capacity) {
            _entries.value = current.subList(current.size - capacity, current.size)
        }
    }

    /** Exports the full buffer as plain text; returns false when the write fails. */
    fun exportTo(context: Context, uri: Uri): Boolean {
        return try {
            val sdf = SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS", Locale.US)
            val text = buildString {
                appendLine("# Bedrock Relay log export")
                appendLine("# generated=${sdf.format(Date())}")
                for (entry in _entries.value) {
                    append(sdf.format(Date(entry.timestampMs)))
                    append(' ')
                    append(entry.level.label.padEnd(5))
                    append(' ')
                    append('[').append(entry.tag).append("] ")
                    appendLine(entry.message)
                }
            }
            context.contentResolver.openOutputStream(uri)?.use { out ->
                out.write(text.toByteArray(Charsets.UTF_8))
                out.flush()
            } ?: return false
            true
        } catch (t: Throwable) {
            false
        }
    }
}
