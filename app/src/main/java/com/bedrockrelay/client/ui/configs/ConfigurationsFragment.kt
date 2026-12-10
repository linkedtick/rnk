package com.bedrockrelay.client.ui.configs

import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.lifecycle.ViewModelProvider
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bedrockrelay.client.R
import com.bedrockrelay.client.config.RelayConfiguration
import com.bedrockrelay.client.ui.BaseFragment
import com.bedrockrelay.client.ui.setVisible
import com.bedrockrelay.client.ui.showSnackbar
import com.google.android.material.button.MaterialButton
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.textfield.TextInputEditText
import android.widget.PopupMenu

class ConfigurationsFragment : BaseFragment(R.layout.fragment_configs) {

    private val vm: ConfigsViewModel by lazy {
        ViewModelProvider(this)[ConfigsViewModel::class.java]
    }

    private lateinit var adapter: ConfigAdapter
    private lateinit var list: RecyclerView
    private lateinit var empty: View

    private var pendingExport: RelayConfiguration? = null

    private val exportLauncher =
        registerForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
            if (uri != null) {
                vm.exportConfig(requireContext(), uri, pendingExport)
            }
            pendingExport = null
        }

    private val importLauncher =
        registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) {
                vm.importConfig(requireContext(), uri)
            }
        }

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        super.onViewCreated(view, savedInstanceState)

        list = view.findViewById(R.id.configs_list)
        empty = view.findViewById(R.id.configs_empty)

        adapter = ConfigAdapter(
            onLoad = { requestLoad(it) },
            onMore = { config, anchor -> showItemMenu(config, anchor) }
        )
        list.layoutManager = LinearLayoutManager(requireContext())
        list.adapter = adapter

        view.findViewById<MaterialButton>(R.id.btn_add_config).setOnClickListener {
            showEditorDialog(null)
        }
        view.findViewById<MaterialButton>(R.id.btn_add_config_empty).setOnClickListener {
            showEditorDialog(null)
        }
        view.findViewById<MaterialButton>(R.id.btn_import_config).setOnClickListener {
            importLauncher.launch(arrayOf("application/json", "text/plain", "*/*"))
        }
    }

    override fun onUiStart() {
        observe(vm.uiState) { render(it) }
        observe(vm.events) { event ->
            view?.showSnackbar(
                event.message,
                event.isError,
                requireActivity().findViewById(R.id.bottom_navigation)
            )
        }
    }

    private fun render(state: ConfigsUiState) {
        adapter.activeId = state.activeId
        adapter.submitList(state.configs)
        val hasItems = state.configs.isNotEmpty()
        list.setVisible(hasItems)
        empty.setVisible(!hasItems)
    }

    private fun requestLoad(config: RelayConfiguration) {
        if (_uiEngineRunning()) {
            MaterialAlertDialogBuilder(requireContext())
                .setTitle(R.string.configs_load)
                .setMessage(R.string.configs_load_running)
                .setPositiveButton(R.string.action_ok) { _, _ -> vm.loadConfig(config) }
                .setNegativeButton(R.string.action_cancel, null)
                .show()
        } else {
            vm.loadConfig(config)
        }
    }

    private fun _uiEngineRunning(): Boolean = vm.uiState.value.engineRunning

    private fun showItemMenu(config: RelayConfiguration, anchor: View) {
        val menu = PopupMenu(requireContext(), anchor)
        menu.menu.add(0, MENU_LOAD, 0, getString(R.string.configs_load))
        menu.menu.add(0, MENU_RENAME, 1, getString(R.string.configs_rename))
        menu.menu.add(0, MENU_EXPORT, 2, getString(R.string.configs_export))
        menu.menu.add(0, MENU_DELETE, 3, getString(R.string.configs_delete))
        menu.setOnMenuItemClickListener { item ->
            when (item.itemId) {
                MENU_LOAD -> requestLoad(config)
                MENU_RENAME -> showRenameDialog(config)
                MENU_EXPORT -> {
                    pendingExport = config
                    exportLauncher.launch("bedrock-relay-${config.name.lowercase().replace(Regex("[^a-z0-9]+"), "-")}.json")
                }
                MENU_DELETE -> confirmDelete(config)
            }
            true
        }
        menu.show()
    }

    private fun showRenameDialog(config: RelayConfiguration) {
        val dialogView = LayoutInflater.from(requireContext())
            .inflate(R.layout.dialog_text_field, null, false)
        val input = dialogView.findViewById<TextInputEditText>(R.id.input)
        input.setText(config.name)

        val dialog = MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.configs_rename)
            .setView(dialogView)
            .setPositiveButton(R.string.action_save, null)
            .setNegativeButton(R.string.action_cancel, null)
            .create()

        dialog.setOnShowListener {
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val name = input.text?.toString().orEmpty()
                if (name.isBlank()) {
                    input.error = getString(R.string.configs_error_name)
                    return@setOnClickListener
                }
                vm.renameConfig(config.id, name)
                dialog.dismiss()
            }
        }
        dialog.show()
    }

    private fun showEditorDialog(existing: RelayConfiguration?) {
        val dialogView = LayoutInflater.from(requireContext())
            .inflate(R.layout.dialog_config_editor, null, false)

        val nameInput = dialogView.findViewById<TextInputEditText>(R.id.field_name)
        val hostInput = dialogView.findViewById<TextInputEditText>(R.id.field_host)
        val portInput = dialogView.findViewById<TextInputEditText>(R.id.field_port)
        val localPortInput = dialogView.findViewById<TextInputEditText>(R.id.field_local_port)

        if (existing != null) {
            nameInput.setText(existing.name)
            hostInput.setText(existing.host)
            portInput.setText(existing.serverPort.toString())
            localPortInput.setText(existing.localPort.toString())
        } else {
            val settings = com.bedrockrelay.client.settings.AppSettings.settings.value
            portInput.setText(settings.defaultServerPort.toString())
            localPortInput.setText(settings.localPort.toString())
            if (settings.defaultServer.isNotBlank()) hostInput.setText(settings.defaultServer)
        }

        val dialog = MaterialAlertDialogBuilder(requireContext())
            .setTitle(
                if (existing == null) R.string.configs_create else R.string.configs_edit_title
            )
            .setView(dialogView)
            .setPositiveButton(R.string.action_save, null)
            .setNegativeButton(R.string.action_cancel, null)
            .create()

        dialog.setOnShowListener {
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val name = nameInput.text?.toString().orEmpty()
                val host = hostInput.text?.toString().orEmpty()
                val port = portInput.text?.toString()?.toIntOrNull() ?: -1
                val localPort = localPortInput.text?.toString()?.toIntOrNull() ?: -1

                var valid = true
                if (name.isBlank()) {
                    nameInput.error = getString(R.string.configs_error_name)
                    valid = false
                }
                if (host.isBlank()) {
                    hostInput.error = getString(R.string.configs_error_host)
                    valid = false
                }
                if (port !in 1..65535) {
                    portInput.error = getString(R.string.configs_error_port)
                    valid = false
                }
                if (localPort !in 1..65535) {
                    localPortInput.error = getString(R.string.configs_error_port)
                    valid = false
                }
                if (!valid) return@setOnClickListener

                val saved = vm.saveConfig(existing, name, host, port, localPort)
                if (saved) dialog.dismiss()
            }
        }
        dialog.show()
    }

    private fun confirmDelete(config: RelayConfiguration) {
        MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.configs_delete)
            .setMessage(getString(R.string.configs_delete_confirm, config.name))
            .setPositiveButton(R.string.action_delete) { _, _ -> vm.deleteConfig(config) }
            .setNegativeButton(R.string.action_cancel, null)
            .show()
    }

    private companion object {
        const val MENU_LOAD = 1
        const val MENU_RENAME = 2
        const val MENU_EXPORT = 3
        const val MENU_DELETE = 4
    }
}
