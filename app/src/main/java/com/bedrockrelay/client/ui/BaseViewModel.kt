package com.bedrockrelay.client.ui

import androidx.lifecycle.ViewModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow

/** A one-shot message surfaced as a snackbar. */
data class UiEvent(val message: String, val isError: Boolean = false)

/**
 * ViewModel base with a main-thread scope cancelled when the ViewModel is
 * cleared. Used instead of `viewModelScope` so the project only depends on
 * lifecycle-viewmodel (no ktx requirement).
 */
abstract class BaseViewModel : ViewModel() {

    protected val vmScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private val _events = MutableSharedFlow<UiEvent>(
        extraBufferCapacity = 4,
        onBufferOverflow = kotlinx.coroutines.channels.BufferOverflow.DROP_OLDEST
    )
    val events: SharedFlow<UiEvent> = _events.asSharedFlow()

    protected fun notify(message: String, isError: Boolean = false) {
        _events.tryEmit(UiEvent(message, isError))
    }

    override fun onCleared() {
        vmScope.cancel()
        super.onCleared()
    }
}
