package com.bedrockrelay.client.ui

import androidx.annotation.LayoutRes
import androidx.fragment.app.Fragment
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch

/**
 * Fragment base class that manages a UI coroutine scope bound to the
 * visible window: [observe] collectors run between onStart/onStop and are
 * cancelled automatically, so the UI never leaks subscriptions.
 */
abstract class BaseFragment(@LayoutRes contentLayoutId: Int) : Fragment(contentLayoutId) {

    private val uiScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val observationJobs = mutableListOf<Job>()

    /** Called every time the fragment becomes visible; register [observe] calls here. */
    protected open fun onUiStart() {}

    /** Called when the fragment stops being visible. */
    protected open fun onUiStop() {}

    final override fun onStart() {
        super.onStart()
        onUiStart()
    }

    final override fun onStop() {
        observationJobs.forEach { it.cancel() }
        observationJobs.clear()
        onUiStop()
        super.onStop()
    }

    override fun onDestroy() {
        uiScope.cancel()
        super.onDestroy()
    }

    /** Collects [flow] on the main thread while the fragment is visible. */
    protected fun <T> observe(flow: Flow<T>, collector: (T) -> Unit) {
        observationJobs += uiScope.launch { flow.collect { value -> collector(value) } }
    }

    /** Launches work tied to the visible window (cancelled in onStop). */
    protected fun launchUI(block: suspend CoroutineScope.() -> Unit): Job =
        uiScope.launch(block = block)
}
