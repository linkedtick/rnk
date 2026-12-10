package com.bedrockrelay.client.ui.settings

import android.os.Bundle
import android.text.InputType
import android.view.LayoutInflater
import android.view.View
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import androidx.core.content.ContextCompat
import androidx.lifecycle.ViewModelProvider
import com.bedrockrelay.client.R
import com.bedrockrelay.client.RelayApplication
import com.bedrockrelay.client.engine.EngineInfo
import com.bedrockrelay.client.engine.EngineRepository
import com.bedrockrelay.client.logs.LogLevel
import com.bedrockrelay.client.settings.Settings
import com.bedrockrelay.client.ui.BaseFragment
import com.bedrockrelay.client.ui.showSnackbar
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.materialswitch.MaterialSwitch
import com.google.android.material.textfield.TextInputEditText

class SettingsFragment : BaseFragment(R.layout.fragment_settings) {

    private val vm: SettingsViewModel by lazy {
        ViewModelProvider(this)[SettingsViewModel::class.java]
    }

    private lateinit var themeValue: TextView
    private lateinit var serverValue: TextView
    private lateinit var localPortValue: TextView
    private lateinit var logLevelValue: TextView
    private lateinit var logBufferValue: TextView
    private lateinit var pollValue: TextView
    private lateinit var appVersionValue: TextView
    private lateinit var engineValue: TextView

    private lateinit var dynamicColorSwitch: MaterialSwitch
    private lateinit var reduceAnimSwitch: MaterialSwitch
    private lateinit var keepScreenSwitch: MaterialSwitch
    private lateinit var autoScrollSwitch: MaterialSwitch
    private lateinit var lowPowerSwitch: MaterialSwitch

    private var suppressSwitches = false

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        super.onViewCreated(view, savedInstanceState)

        themeValue = view.findViewById(R.id.settings_theme_value)
        serverValue = view.findViewById(R.id.settings_default_server_value)
        localPortValue = view.findViewById(R.id.settings_local_port_value)
        logLevelValue = view.findViewById(R.id.settings_log_level_value)
        logBufferValue = view.findViewById(R.id.settings_log_buffer_value)
        pollValue = view.findViewById(R.id.settings_poll_interval_value)
        appVersionValue = view.findViewById(R.id.settings_app_version_value)
        engineValue = view.findViewById(R.id.settings_engine_value)

        dynamicColorSwitch = view.findViewById(R.id.switch_dynamic_color)
        reduceAnimSwitch = view.findViewById(R.id.switch_reduce_animations)
        keepScreenSwitch = view.findViewById(R.id.switch_keep_screen_on)
        autoScrollSwitch = view.findViewById(R.id.switch_log_autoscroll)
        lowPowerSwitch = view.findViewById(R.id.switch_low_power)

        appVersionValue.text = runCatching {
            requireContext().packageManager.getPackageInfo(requireContext().packageName, 0).versionName
        }.getOrDefault("?")

        wireRows(view)
        wireSwitches(view)
    }

    override fun onUiStart() {
        observe(vm.settings) { render(it) }
        observe(EngineRepository.info) { info -> renderEngine(info) }
        observe(vm.events) { event ->
            view?.showSnackbar(
                event.message,
                event.isError,
                requireActivity().findViewById(R.id.bottom_navigation)
            )
        }
    }

    private fun wireSwitches(view: View) {
        dynamicColorSwitch.setOnCheckedChangeListener { _, checked ->
            if (suppressSwitches) return@setOnCheckedChangeListener
            vm.setDynamicColor(checked)
            // Dynamic colors are applied in onCreate; recreate to apply the change.
            requireActivity().recreate()
        }
        reduceAnimSwitch.setOnCheckedChangeListener { _, checked ->
            if (suppressSwitches) return@setOnCheckedChangeListener
            vm.setReduceAnimations(checked)
        }
        keepScreenSwitch.setOnCheckedChangeListener { _, checked ->
            if (suppressSwitches) return@setOnCheckedChangeListener
            vm.setKeepScreenOn(checked)
        }
        autoScrollSwitch.setOnCheckedChangeListener { _, checked ->
            if (suppressSwitches) return@setOnCheckedChangeListener
            vm.setAutoScroll(checked)
        }
        lowPowerSwitch.setOnCheckedChangeListener { _, checked ->
            if (suppressSwitches) return@setOnCheckedChangeListener
            vm.setLowPower(checked)
        }
    }

    private fun wireRows(view: View) {
        view.findViewById<View>(R.id.row_theme).setOnClickListener { showThemeDialog() }
        view.findViewById<View>(R.id.row_default_server).setOnClickListener { showServerDialog() }
        view.findViewById<View>(R.id.row_local_port).setOnClickListener { showLocalPortDialog() }
        view.findViewById<View>(R.id.row_log_level).setOnClickListener { showLogLevelDialog() }
        view.findViewById<View>(R.id.row_log_buffer).setOnClickListener { showLogBufferDialog() }
        view.findViewById<View>(R.id.row_poll_interval).setOnClickListener { showPollIntervalDialog() }
        view.findViewById<View>(R.id.row_licenses).setOnClickListener { showLicensesDialog() }
    }

    private fun render(settings: Settings) {
        themeValue.setText(
            if (settings.themeMode == Settings.THEME_SYSTEM) {
                R.string.settings_theme_system
            } else {
                R.string.settings_theme_dark
            }
        )
        serverValue.text = if (settings.defaultServer.isBlank()) {
            getString(R.string.value_server_unset)
        } else {
            getString(R.string.value_server_format, settings.defaultServer, settings.defaultServerPort)
        }
        localPortValue.text = getString(R.string.settings_value_port, settings.localPort)
        logLevelValue.text = settings.logLevel.label
        logBufferValue.text = getString(R.string.settings_value_entries, settings.logBufferSize)
        pollValue.text = getString(R.string.settings_value_poll_ms, settings.pollIntervalMs)

        suppressSwitches = true
        dynamicColorSwitch.isChecked = settings.dynamicColor
        reduceAnimSwitch.isChecked = settings.reduceAnimations
        keepScreenSwitch.isChecked = settings.keepScreenOn
        autoScrollSwitch.isChecked = settings.autoScrollLogs
        lowPowerSwitch.isChecked = settings.lowPowerMode
        suppressSwitches = false
    }

    private fun renderEngine(info: EngineInfo) {
        engineValue.text = if (info.available) {
            info.engineVersion ?: getString(R.string.status_ready)
        } else {
            getString(R.string.settings_value_engine_missing)
        }
        engineValue.setTextColor(
            ContextCompat.getColor(
                requireContext(),
                if (info.available) R.color.status_success else R.color.text_tertiary
            )
        )
    }

    private fun showThemeDialog() {
        val labels = resources.getStringArray(R.array.theme_labels)
        val current = vm.settings.value.themeMode
        MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.settings_theme)
            .setSingleChoiceItems(labels, current) { dialog, which ->
                vm.setThemeMode(which)
                dialog.dismiss()
            }
            .setNegativeButton(R.string.action_cancel, null)
            .show()
    }

    private fun showServerDialog() {
        val settings = vm.settings.value
        val dialogView = LayoutInflater.from(requireContext())
            .inflate(R.layout.dialog_text_field, null, false)
        val input = dialogView.findViewById<TextInputEditText>(R.id.input)
        input.hint = getString(R.string.settings_default_server)
        val initial = if (settings.defaultServerPort == 19132 || settings.defaultServer.isBlank()) {
            settings.defaultServer
        } else {
            "${settings.defaultServer}:${settings.defaultServerPort}"
        }
        input.setText(initial)

        val dialog = MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.settings_default_server)
            .setView(dialogView)
            .setPositiveButton(R.string.action_save, null)
            .setNegativeButton(R.string.action_cancel, null)
            .create()

        dialog.setOnShowListener {
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val raw = input.text?.toString().orEmpty().trim()
                if (raw.isBlank()) {
                    input.error = getString(R.string.configs_error_host)
                    return@setOnClickListener
                }
                val host: String
                val port: Int
                val idx = raw.lastIndexOf(':')
                if (idx > 0 && idx < raw.length - 1 && raw.substring(idx + 1).all { it.isDigit() }) {
                    host = raw.substring(0, idx)
                    port = raw.substring(idx + 1).toIntOrNull() ?: 19132
                } else {
                    host = raw
                    port = settings.defaultServerPort
                }
                if (port !in 1..65535) {
                    input.error = getString(R.string.configs_error_port)
                    return@setOnClickListener
                }
                vm.setDefaultServer(host, port)
                dialog.dismiss()
            }
        }
        dialog.show()
    }

    private fun showLocalPortDialog() {
        val dialogView = LayoutInflater.from(requireContext())
            .inflate(R.layout.dialog_text_field, null, false)
        val input = dialogView.findViewById<TextInputEditText>(R.id.input)
        input.hint = getString(R.string.settings_local_port)
        input.inputType = InputType.TYPE_CLASS_NUMBER
        input.setText(vm.settings.value.localPort.toString())

        val dialog = MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.settings_local_port)
            .setView(dialogView)
            .setPositiveButton(R.string.action_save, null)
            .setNegativeButton(R.string.action_cancel, null)
            .create()

        dialog.setOnShowListener {
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val port = input.text?.toString()?.toIntOrNull() ?: -1
                if (port !in 1..65535) {
                    input.error = getString(R.string.configs_error_port)
                    return@setOnClickListener
                }
                vm.setLocalPort(port)
                dialog.dismiss()
            }
        }
        dialog.show()
    }

    private fun showLogLevelDialog() {
        val labels = resources.getStringArray(R.array.log_level_labels)
        val levels = LogLevel.entries.toTypedArray()
        val current = vm.settings.value.logLevel.ordinal
        MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.settings_log_level)
            .setSingleChoiceItems(labels, current) { dialog, which ->
                vm.setLogLevel(levels[which])
                dialog.dismiss()
            }
            .setNegativeButton(R.string.action_cancel, null)
            .show()
    }

    private fun showLogBufferDialog() {
        val labels = resources.getStringArray(R.array.log_buffer_labels)
        val sizes = intArrayOf(250, 500, 1000, 2000)
        val currentSize = vm.settings.value.logBufferSize
        val currentIndex = sizes.indexOf(currentSize).coerceAtLeast(0)
        MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.settings_log_buffer)
            .setSingleChoiceItems(labels, currentIndex) { dialog, which ->
                vm.setLogBufferSize(sizes[which])
                dialog.dismiss()
            }
            .setNegativeButton(R.string.action_cancel, null)
            .show()
    }

    private fun showPollIntervalDialog() {
        val labels = resources.getStringArray(R.array.poll_interval_labels)
        val intervals = intArrayOf(500, 1000, 2000, 5000)
        val currentInterval = vm.settings.value.pollIntervalMs
        val currentIndex = intervals.indexOf(currentInterval).coerceAtLeast(0)
        MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.settings_poll_interval)
            .setSingleChoiceItems(labels, currentIndex) { dialog, which ->
                vm.setPollInterval(intervals[which])
                dialog.dismiss()
            }
            .setNegativeButton(R.string.action_cancel, null)
            .show()
    }

    private fun showLicensesDialog() {
        MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.settings_licenses)
            .setMessage(R.string.settings_licenses_body)
            .setPositiveButton(R.string.action_close, null)
            .show()
    }
}
