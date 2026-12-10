package com.bedrockrelay.client.ui.accounts

import com.bedrockrelay.client.accounts.AccountManager
import com.bedrockrelay.client.accounts.MinecraftAccount
import com.bedrockrelay.client.engine.EngineRepository
import com.bedrockrelay.client.ui.BaseViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class AccountsUiState(
    val accounts: List<MinecraftAccount> = emptyList(),
    val activeId: String? = null,
    val engineRunning: Boolean = false
)

class AccountsViewModel : BaseViewModel() {

    private val _uiState = MutableStateFlow(AccountsUiState())
    val uiState: StateFlow<AccountsUiState> = _uiState

    init {
        vmScope.launch {
            AccountManager.accounts.collect { accounts ->
                _uiState.update { it.copy(accounts = accounts) }
            }
        }
        vmScope.launch {
            AccountManager.activeId.collect { activeId ->
                _uiState.update { it.copy(activeId = activeId) }
            }
        }
        vmScope.launch {
            EngineRepository.status.collect { status ->
                _uiState.update { it.copy(engineRunning = status.isRunning) }
            }
        }
    }

    fun addAccount(label: String, kind: MinecraftAccount.Kind) {
        if (label.isBlank()) {
            notify("Enter a gamertag or label.", isError = true)
            return
        }
        val account = AccountManager.add(label, kind)
        notify("Added ${account.label}")
    }

    fun removeAccount(id: String) {
        val account = _uiState.value.accounts.find { it.id == id } ?: return
        AccountManager.remove(id)
        notify("Removed ${account.label}")
    }

    fun selectAccount(id: String) {
        AccountManager.setActive(id)
        val account = AccountManager.activeAccount()
        if (account != null) notify("${account.label} selected for relay sessions")
    }
}
