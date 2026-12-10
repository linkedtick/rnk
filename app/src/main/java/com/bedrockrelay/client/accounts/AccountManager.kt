package com.bedrockrelay.client.accounts

import android.content.Context
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/**
 * Locally stored Minecraft account identities.
 *
 * Only non-sensitive metadata is kept (label, kind, timestamps). No tokens,
 * passwords or credentials are ever stored or logged.
 */
data class MinecraftAccount(
    val id: String,
    val label: String,
    val kind: Kind,
    val addedAt: Long
) {
    enum class Kind { MICROSOFT, OFFLINE }

    val kindLabel: String
        get() = when (kind) {
            Kind.MICROSOFT -> "Microsoft"
            Kind.OFFLINE -> "Offline"
        }
}

object AccountManager {

    private const val PREFS = "relay_accounts"
    private const val KEY_ACCOUNTS = "accounts"
    private const val KEY_ACTIVE = "active_id"

    private val _accounts = MutableStateFlow<List<MinecraftAccount>>(emptyList())
    val accounts: StateFlow<List<MinecraftAccount>> = _accounts

    private val _activeId = MutableStateFlow<String?>(null)
    val activeId: StateFlow<String?> = _activeId

    private var prefs: android.content.SharedPreferences? = null

    fun initialize(context: Context) {
        prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        load()
    }

    private fun load() {
        val p = prefs ?: return
        val raw = p.getString(KEY_ACCOUNTS, null)
        val list = if (raw.isNullOrBlank()) {
            emptyList()
        } else {
            try {
                val array = JSONArray(raw)
                buildList {
                    for (i in 0 until array.length()) {
                        val o = array.getJSONObject(i)
                        add(
                            MinecraftAccount(
                                id = o.getString("id"),
                                label = o.getString("label"),
                                kind = runCatching {
                                    MinecraftAccount.Kind.valueOf(o.getString("kind"))
                                }.getOrDefault(MinecraftAccount.Kind.OFFLINE),
                                addedAt = o.optLong("addedAt", 0L)
                            )
                        )
                    }
                }
            } catch (t: Throwable) {
                emptyList()
            }
        }
        _accounts.value = list
        val active = p.getString(KEY_ACTIVE, null)
        _activeId.value = active?.takeIf { id -> list.any { it.id == id } }
    }

    fun add(label: String, kind: MinecraftAccount.Kind): MinecraftAccount {
        val account = MinecraftAccount(
            id = UUID.randomUUID().toString(),
            label = label.trim(),
            kind = kind,
            addedAt = System.currentTimeMillis()
        )
        _accounts.value = _accounts.value + account
        if (_activeId.value == null) _activeId.value = account.id
        persist()
        return account
    }

    fun remove(id: String) {
        _accounts.value = _accounts.value.filterNot { it.id == id }
        if (_activeId.value == id) {
            _activeId.value = _accounts.value.firstOrNull()?.id
        }
        persist()
    }

    fun setActive(id: String) {
        if (_accounts.value.any { it.id == id }) {
            _activeId.value = id
            persist()
        }
    }

    fun activeAccount(): MinecraftAccount? {
        val id = _activeId.value ?: return null
        return _accounts.value.find { it.id == id }
    }

    private fun persist() {
        val p = prefs ?: return
        val array = JSONArray()
        for (account in _accounts.value) {
            array.put(
                JSONObject()
                    .put("id", account.id)
                    .put("label", account.label)
                    .put("kind", account.kind.name)
                    .put("addedAt", account.addedAt)
            )
        }
        p.edit {
            putString(KEY_ACCOUNTS, array.toString())
            putString(KEY_ACTIVE, _activeId.value)
        }
    }
}
