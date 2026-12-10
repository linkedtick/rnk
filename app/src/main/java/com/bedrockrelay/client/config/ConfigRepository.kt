package com.bedrockrelay.client.config

import android.content.Context
import android.net.Uri
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/** A saved relay preset: where Minecraft traffic is forwarded and how. */
data class RelayConfiguration(
    val id: String,
    val name: String,
    val host: String,
    val serverPort: Int,
    val localPort: Int,
    val createdAt: Long,
    val updatedAt: Long
) {
    val serverAddress: String get() = "$host:$serverPort"

    fun toJson(): JSONObject = JSONObject()
        .put("id", id)
        .put("name", name)
        .put("host", host)
        .put("serverPort", serverPort)
        .put("localPort", localPort)
        .put("createdAt", createdAt)
        .put("updatedAt", updatedAt)

    companion object {
        fun fromJson(o: JSONObject): RelayConfiguration {
            val host = o.getString("host").trim()
            val name = o.optString("name").trim().ifBlank { host }
            val serverPort = o.optInt("serverPort", 19132)
            val localPort = o.optInt("localPort", 19132)
            require(host.isNotEmpty()) { "host is required" }
            require(serverPort in 1..65535) { "serverPort out of range" }
            require(localPort in 1..65535) { "localPort out of range" }
            return RelayConfiguration(
                id = o.optString("id").ifBlank { UUID.randomUUID().toString() },
                name = name,
                host = host,
                serverPort = serverPort,
                localPort = localPort,
                createdAt = o.optLong("createdAt", System.currentTimeMillis()),
                updatedAt = o.optLong("updatedAt", System.currentTimeMillis())
            )
        }
    }
}

/** CRUD + JSON import/export for relay configurations. */
object ConfigRepository {

    private const val PREFS = "relay_configs"
    private const val KEY_CONFIGS = "configs"
    private const val KEY_ACTIVE = "active_id"
    private const val EXPORT_FORMAT = 1

    private val _configs = MutableStateFlow<List<RelayConfiguration>>(emptyList())
    val configs: StateFlow<List<RelayConfiguration>> = _configs

    private val _activeId = MutableStateFlow<String?>(null)
    val activeId: StateFlow<String?> = _activeId

    private var prefs: android.content.SharedPreferences? = null

    fun initialize(context: Context) {
        prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        load()
    }

    private fun load() {
        val p = prefs ?: return
        val raw = p.getString(KEY_CONFIGS, null)
        _configs.value = if (raw.isNullOrBlank()) {
            emptyList()
        } else {
            try {
                val array = JSONArray(raw)
                buildList {
                    for (i in 0 until array.length()) {
                        add(RelayConfiguration.fromJson(array.getJSONObject(i)))
                    }
                }
            } catch (t: Throwable) {
                emptyList()
            }
        }
        val active = p.getString(KEY_ACTIVE, null)
        _activeId.value = active?.takeIf { id -> _configs.value.any { it.id == id } }
    }

    fun create(name: String, host: String, serverPort: Int, localPort: Int): RelayConfiguration {
        val now = System.currentTimeMillis()
        val config = RelayConfiguration(
            id = UUID.randomUUID().toString(),
            name = name.trim(),
            host = host.trim(),
            serverPort = serverPort,
            localPort = localPort,
            createdAt = now,
            updatedAt = now
        )
        _configs.value = _configs.value + config
        if (_activeId.value == null) _activeId.value = config.id
        persist()
        return config
    }

    fun update(config: RelayConfiguration) {
        _configs.value = _configs.value.map { if (it.id == config.id) config.copy(updatedAt = System.currentTimeMillis()) else it }
        persist()
    }

    fun rename(id: String, newName: String) {
        _configs.value = _configs.value.map {
            if (it.id == id) it.copy(name = newName.trim(), updatedAt = System.currentTimeMillis()) else it
        }
        persist()
    }

    fun delete(id: String) {
        _configs.value = _configs.value.filterNot { it.id == id }
        if (_activeId.value == id) _activeId.value = _configs.value.firstOrNull()?.id
        persist()
    }

    fun setActive(id: String) {
        if (_configs.value.any { it.id == id }) {
            _activeId.value = id
            persist()
        }
    }

    fun activeConfig(): RelayConfiguration? {
        val id = _activeId.value ?: return null
        return _configs.value.find { it.id == id }
    }

    private fun persist() {
        val p = prefs ?: return
        val array = JSONArray()
        for (config in _configs.value) array.put(config.toJson())
        p.edit {
            putString(KEY_CONFIGS, array.toString())
            putString(KEY_ACTIVE, _activeId.value)
        }
    }

    // ===== Import / export =====

    fun exportJson(): String {
        val array = JSONArray()
        for (config in _configs.value) array.put(config.toJson())
        return JSONObject()
            .put("format", EXPORT_FORMAT)
            .put("app", "bedrock-relay")
            .put("minecraft", "1.26.66")
            .put("protocol", 2225)
            .put("configurations", array)
            .toString(2)
    }

    /** Parses and validates an exported document; returns imported configs. */
    fun parseImport(text: String): List<RelayConfiguration> {
        val root = JSONObject(text)
        val array = when {
            root.has("configurations") -> root.getJSONArray("configurations")
            root.has("host") -> JSONArray().put(root)
            else -> throw IllegalArgumentException("Not a Bedrock Relay configuration file")
        }
        return buildList {
            for (i in 0 until array.length()) {
                add(RelayConfiguration.fromJson(array.getJSONObject(i)))
            }
        }.ifEmpty { throw IllegalArgumentException("No configurations found") }
    }

    fun mergeImported(incoming: List<RelayConfiguration>): List<RelayConfiguration> {
        val existing = _configs.value.associateBy { it.name to it.host to it.serverPort }
        val merged = ArrayList(_configs.value)
        for (config in incoming) {
            val key = config.name to config.host to config.serverPort
            if (existing.containsKey(key)) continue
            merged.add(config.copy(id = UUID.randomUUID().toString()))
        }
        _configs.value = merged
        persist()
        return merged
    }

    fun writeTo(context: Context, uri: Uri): Boolean {
        return try {
            val stream = context.contentResolver.openOutputStream(uri) ?: return false
            stream.use { out ->
                out.write(exportJson().toByteArray(Charsets.UTF_8))
                out.flush()
            }
            true
        } catch (t: Throwable) {
            false
        }
    }

    fun readFrom(context: Context, uri: Uri): String? = try {
        context.contentResolver.openInputStream(uri)?.use { input ->
            input.readBytes().toString(Charsets.UTF_8)
        }
    } catch (t: Throwable) {
        null
    }
}
