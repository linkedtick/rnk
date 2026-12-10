package com.bedrockrelay.client.ui.logs

import android.os.Bundle
import android.view.View
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.ViewModelProvider
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bedrockrelay.client.R
import com.bedrockrelay.client.logs.LogLevel
import com.bedrockrelay.client.ui.BaseFragment
import com.bedrockrelay.client.ui.setVisible
import com.bedrockrelay.client.ui.showSnackbar
import com.google.android.material.button.MaterialButton
import com.google.android.material.chip.ChipGroup
import com.google.android.material.materialswitch.MaterialSwitch

class LogsFragment : BaseFragment(R.layout.fragment_logs) {

    private val vm: LogsViewModel by lazy {
        ViewModelProvider(this)[LogsViewModel::class.java]
    }

    private lateinit var adapter: LogAdapter
    private lateinit var list: RecyclerView
    private lateinit var empty: View
    private lateinit var countText: TextView
    private lateinit var chipGroup: ChipGroup
    private lateinit var autoScrollSwitch: MaterialSwitch

    private var suppressSwitchCallback = false
    private var lastRenderedCount = 0

    private val exportLauncher =
        registerForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
            if (uri != null) {
                vm.export(requireContext(), uri)
            }
        }

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        super.onViewCreated(view, savedInstanceState)

        list = view.findViewById(R.id.logs_list)
        empty = view.findViewById(R.id.logs_empty)
        countText = view.findViewById(R.id.log_count)
        chipGroup = view.findViewById(R.id.log_filter_group)
        autoScrollSwitch = view.findViewById(R.id.switch_autoscroll)

        adapter = LogAdapter()
        list.layoutManager = LinearLayoutManager(requireContext()).apply {
            stackFromEnd = true
        }
        list.adapter = adapter

        chipGroup.setOnCheckedStateChangeListener { _, checkedIds ->
            val level = when (checkedIds.firstOrNull()) {
                R.id.chip_filter_info -> LogLevel.INFO
                R.id.chip_filter_warn -> LogLevel.WARN
                R.id.chip_filter_error -> LogLevel.ERROR
                else -> null
            }
            vm.setFilter(level)
        }

        autoScrollSwitch.setOnCheckedChangeListener { _, isChecked ->
            if (!suppressSwitchCallback) vm.setAutoScroll(isChecked)
        }

        view.findViewById<MaterialButton>(R.id.btn_clear_logs).setOnClickListener {
            vm.clear()
        }
        view.findViewById<MaterialButton>(R.id.btn_export_logs).setOnClickListener {
            exportLauncher.launch("bedrock-relay-logs.txt")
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

    private fun render(state: LogsUiState) {
        adapter.submitList(state.entries)

        val hasEntries = state.entries.isNotEmpty()
        list.setVisible(hasEntries)
        empty.setVisible(!hasEntries)

        countText.text = if (state.minimumLevel == null) {
            getString(R.string.logs_count_format, state.total)
        } else {
            getString(
                R.string.logs_count_filtered_format,
                state.entries.size,
                state.total
            )
        }

        if (autoScrollSwitch.isChecked != state.autoScroll) {
            suppressSwitchCallback = true
            autoScrollSwitch.isChecked = state.autoScroll
            suppressSwitchCallback = false
        }

        if (state.autoScroll && state.entries.size > lastRenderedCount && hasEntries) {
            list.post { list.scrollToPosition(state.entries.size - 1) }
        }
        lastRenderedCount = state.entries.size
    }
}
