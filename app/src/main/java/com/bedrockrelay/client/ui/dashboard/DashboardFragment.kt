package com.bedrockrelay.client.ui.dashboard

import android.animation.ObjectAnimator
import android.os.Bundle
import android.view.View
import android.widget.ImageView
import android.widget.TextView
import androidx.annotation.IdRes
import androidx.core.content.ContextCompat
import androidx.lifecycle.ViewModelProvider
import androidx.recyclerview.widget.RecyclerView
import com.bedrockrelay.client.R
import com.bedrockrelay.client.engine.EngineRepository
import com.bedrockrelay.client.engine.EngineState
import com.bedrockrelay.client.engine.EngineStatus
import com.bedrockrelay.client.settings.AppSettings
import com.bedrockrelay.client.ui.BaseFragment
import com.bedrockrelay.client.ui.applyPressAnimation
import com.bedrockrelay.client.ui.setVisible
import com.bedrockrelay.client.ui.showSnackbar
import com.google.android.material.bottomnavigation.BottomNavigationView
import com.google.android.material.button.MaterialButton
import com.google.android.material.card.MaterialCardView
import com.google.android.material.progressindicator.CircularProgressIndicator

class DashboardFragment : BaseFragment(R.layout.fragment_dashboard) {

    private val vm: DashboardViewModel by lazy {
        ViewModelProvider(this)[DashboardViewModel::class.java]
    }

    private lateinit var headerSubtitle: TextView
    private lateinit var statusDot: View
    private lateinit var statusText: TextView
    private lateinit var connDot: View
    private lateinit var connText: TextView
    private lateinit var minecraftValue: TextView
    private lateinit var engineValue: TextView
    private lateinit var sessionValue: TextView
    private lateinit var serverValue: TextView
    private lateinit var errorText: TextView
    private lateinit var startBtn: MaterialButton
    private lateinit var stopBtn: MaterialButton
    private lateinit var pingBtn: MaterialButton
    private lateinit var progress: CircularProgressIndicator

    private var pulseAnimator: ObjectAnimator? = null

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        super.onViewCreated(view, savedInstanceState)

        headerSubtitle = view.findViewById(R.id.header_subtitle)
        statusDot = view.findViewById(R.id.status_pill_dot)
        statusText = view.findViewById(R.id.status_pill_text)
        connDot = view.findViewById(R.id.conn_chip_dot)
        connText = view.findViewById(R.id.conn_chip_text)
        minecraftValue = view.findViewById(R.id.row_minecraft_value)
        engineValue = view.findViewById(R.id.row_engine_value)
        sessionValue = view.findViewById(R.id.row_session_value)
        serverValue = view.findViewById(R.id.row_server_value)
        errorText = view.findViewById(R.id.engine_error_text)
        startBtn = view.findViewById(R.id.btn_start_relay)
        stopBtn = view.findViewById(R.id.btn_stop_relay)
        pingBtn = view.findViewById(R.id.btn_ping)
        progress = view.findViewById(R.id.relay_progress)

        wireClicks(view)
        runEntranceAnimation(view)
    }

    override fun onUiStart() {
        vm.refreshMinecraft(requireContext())
        observe(vm.uiState) { render(it) }
        observe(vm.events) { event ->
            view?.showSnackbar(
                event.message,
                event.isError,
                requireActivity().findViewById(R.id.bottom_navigation)
            )
        }
    }

    private fun wireClicks(view: View) {
        startBtn.applyPressAnimation()
        stopBtn.applyPressAnimation()
        pingBtn.applyPressAnimation()

        startBtn.setOnClickListener { vm.startRelay() }
        stopBtn.setOnClickListener { vm.stopRelay() }
        pingBtn.setOnClickListener { vm.ping() }

        view.findViewById<View>(R.id.btn_settings).setOnClickListener {
            openScreen(R.id.nav_settings)
        }
        view.findViewById<MaterialCardView>(R.id.card_nav_accounts).setOnClickListener {
            openScreen(R.id.nav_accounts)
        }
        view.findViewById<MaterialCardView>(R.id.card_nav_configs).setOnClickListener {
            openScreen(R.id.nav_configs)
        }
        view.findViewById<MaterialCardView>(R.id.card_nav_logs).setOnClickListener {
            openScreen(R.id.nav_logs)
        }
        view.findViewById<MaterialCardView>(R.id.card_nav_settings).setOnClickListener {
            openScreen(R.id.nav_settings)
        }

        // Subtle press feedback on navigation cards.
        listOf(
            R.id.card_nav_accounts,
            R.id.card_nav_configs,
            R.id.card_nav_logs,
            R.id.card_nav_settings
        ).forEach { id ->
            view.findViewById<MaterialCardView>(id).applyPressAnimation(0.98f)
        }
    }

    private fun openScreen(@IdRes menuId: Int) {
        val nav = requireActivity().findViewById<BottomNavigationView>(R.id.bottom_navigation)
        nav.selectedItemId = menuId
    }

    private fun runEntranceAnimation(view: View) {
        if (AppSettings.settings.value.reduceAnimations) return
        val targets = listOfNotNull(
            view.findViewById<View>(R.id.header_row),
            view.findViewById<View>(R.id.banner),
            view.findViewById<View>(R.id.connection_card),
            view.findViewById<View>(R.id.quick_access_label),
            view.findViewById<View>(R.id.card_nav_accounts),
            view.findViewById<View>(R.id.card_nav_configs),
            view.findViewById<View>(R.id.card_nav_logs),
            view.findViewById<View>(R.id.card_nav_settings)
        )
        targets.forEachIndexed { index, target ->
            target.alpha = 0f
            target.translationY = 14f * resources.displayMetrics.density
            target.animate()
                .alpha(1f)
                .translationY(0f)
                .setStartDelay(40L * index)
                .setDuration(260L)
                .start()
        }
    }

    private data class StatusUi(
        val dotRes: Int,
        val text: String,
        val colorRes: Int,
        val pulsing: Boolean
    )

    private fun statusUiFor(state: EngineState, error: String?): StatusUi {
        val ctx = requireContext()
        return when (state) {
            EngineState.UNAVAILABLE -> StatusUi(
                R.drawable.dot_error,
                getString(R.string.value_engine_unavailable),
                R.color.status_error,
                false
            )
            EngineState.INITIALIZING -> StatusUi(
                R.drawable.dot_idle,
                getString(R.string.status_initializing),
                R.color.text_secondary,
                false
            )
            EngineState.IDLE -> StatusUi(
                R.drawable.dot_idle,
                getString(R.string.status_ready),
                R.color.text_secondary,
                false
            )
            EngineState.STARTING -> StatusUi(
                R.drawable.dot_warning,
                getString(R.string.value_engine_starting),
                R.color.status_warning,
                false
            )
            EngineState.STOPPING -> StatusUi(
                R.drawable.dot_warning,
                getString(R.string.value_engine_stopping),
                R.color.status_warning,
                false
            )
            EngineState.RUNNING -> StatusUi(
                R.drawable.dot_success,
                getString(R.string.status_active),
                R.color.status_success,
                true
            )
            EngineState.ERROR -> StatusUi(
                R.drawable.dot_error,
                error ?: getString(R.string.status_error),
                R.color.status_error,
                false
            )
        }
    }

    private fun render(state: DashboardUiState) {
        val view = view ?: return
        val ctx = requireContext()

        headerSubtitle.text =
            getString(R.string.header_version_label, EngineRepository.MINECRAFT_VERSION)

        val status = state.engineStatus
        val ui = statusUiFor(status.state, status.error)

        statusDot.setBackgroundResource(ui.dotRes)
        statusText.text = ui.text
        statusText.setTextColor(ContextCompat.getColor(ctx, ui.colorRes))

        connDot.setBackgroundResource(ui.dotRes)
        connText.text = when (status.state) {
            EngineState.RUNNING -> getString(R.string.status_active)
            EngineState.IDLE -> getString(R.string.status_off)
            else -> ui.text
        }
        connText.setTextColor(ContextCompat.getColor(ctx, ui.colorRes))

        updatePulse(ui.pulsing)

        // Minecraft installation (real PackageManager result).
        if (state.minecraftReady) {
            minecraftValue.text = getString(R.string.value_detected, state.minecraft?.versionName ?: "?")
            minecraftValue.setTextColor(ContextCompat.getColor(ctx, R.color.text_secondary))
        } else {
            minecraftValue.text = getString(R.string.value_not_detected)
            minecraftValue.setTextColor(ContextCompat.getColor(ctx, R.color.status_warning))
        }

        // Engine row.
        engineValue.text = when (status.state) {
            EngineState.UNAVAILABLE -> getString(R.string.value_engine_unavailable)
            EngineState.INITIALIZING -> getString(R.string.value_engine_init)
            EngineState.IDLE -> getString(R.string.value_engine_idle)
            EngineState.STARTING -> getString(R.string.value_engine_starting)
            EngineState.STOPPING -> getString(R.string.value_engine_stopping)
            EngineState.ERROR -> getString(R.string.value_engine_error)
            EngineState.RUNNING -> getString(R.string.value_engine_running, status.localPort)
        }
        engineValue.setTextColor(
            ContextCompat.getColor(
                ctx,
                when (status.state) {
                    EngineState.RUNNING -> R.color.status_success
                    EngineState.ERROR, EngineState.UNAVAILABLE -> R.color.status_error
                    EngineState.STARTING, EngineState.STOPPING -> R.color.status_warning
                    else -> R.color.text_secondary
                }
            )
        )

        // Session row.
        sessionValue.text = when {
            status.state == EngineState.RUNNING && status.packetsIn + status.packetsOut == 0L ->
                getString(R.string.value_session_waiting)
            status.state == EngineState.RUNNING ->
                getString(R.string.value_session_active, status.packetsIn + status.packetsOut)
            else -> getString(R.string.value_session_idle)
        }

        // Server row + ping result.
        val address = if (state.hasTarget) {
            getString(R.string.value_server_format, state.serverHost, state.serverPort)
        } else {
            getString(R.string.value_server_unset)
        }
        val ping = state.ping
        val pingSuffix = when {
            state.pinging -> " · …"
            ping == null -> ""
            ping.reachable -> " · " + getString(R.string.ping_result_ok, ping.rttMs)
            else -> " · " + getString(R.string.ping_result_fail)
        }
        serverValue.text = address + pingSuffix
        serverValue.setTextColor(
            ContextCompat.getColor(
                ctx,
                if (ping != null && !ping.reachable) R.color.status_error else R.color.text_secondary
            )
        )
        pingBtn.isEnabled = state.hasTarget && !state.pinging

        // Error banner.
        val engineMessage = status.error
            ?: state.engineInfo?.takeIf {
                !it.available && !it.message.isNullOrBlank() && it.message != "initializing"
            }?.let { getString(R.string.error_engine_missing) + " (" + it.message + ")" }
        errorText.setVisible(engineMessage != null)
        engineMessage?.let { errorText.text = it }

        renderActions(status)

        // Keep the active server label visible on the chip row.
        view.findViewById<TextView>(R.id.banner_chip_version).text =
            getString(R.string.banner_version_chip)
    }

    private fun renderActions(status: EngineStatus) {
        when (status.state) {
            EngineState.RUNNING -> {
                startBtn.setVisible(false)
                stopBtn.setVisible(true)
                stopBtn.isEnabled = true
                progress.setVisible(false)
            }
            EngineState.STARTING -> {
                startBtn.setVisible(true)
                startBtn.isEnabled = false
                stopBtn.setVisible(false)
                progress.setVisible(true)
            }
            EngineState.STOPPING -> {
                startBtn.setVisible(false)
                stopBtn.setVisible(true)
                stopBtn.isEnabled = false
                progress.setVisible(true)
            }
            EngineState.INITIALIZING -> {
                startBtn.setVisible(true)
                startBtn.isEnabled = false
                stopBtn.setVisible(false)
                progress.setVisible(true)
            }
            EngineState.UNAVAILABLE -> {
                startBtn.setVisible(true)
                startBtn.isEnabled = false
                stopBtn.setVisible(false)
                progress.setVisible(false)
            }
            else -> {
                startBtn.setVisible(true)
                startBtn.isEnabled = true
                stopBtn.setVisible(false)
                progress.setVisible(false)
            }
        }
    }

    private fun updatePulse(pulsing: Boolean) {
        if (pulsing && pulseAnimator == null) {
            pulseAnimator = ObjectAnimator.ofFloat(statusDot, View.ALPHA, 1f, 0.35f).apply {
                duration = 900L
                repeatMode = ObjectAnimator.REVERSE
                repeatCount = ObjectAnimator.INFINITE
                start()
            }
        } else if (!pulsing && pulseAnimator != null) {
            pulseAnimator?.cancel()
            pulseAnimator = null
            statusDot.alpha = 1f
        }
    }

    override fun onDestroyView() {
        pulseAnimator?.cancel()
        pulseAnimator = null
        super.onDestroyView()
    }
}
