package com.bedrockrelay.client.ui.accounts

import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import androidx.core.content.ContextCompat
import androidx.lifecycle.ViewModelProvider
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bedrockrelay.client.R
import com.bedrockrelay.client.accounts.MinecraftAccount
import com.bedrockrelay.client.ui.BaseFragment
import com.bedrockrelay.client.ui.setVisible
import com.bedrockrelay.client.ui.showSnackbar
import com.google.android.material.button.MaterialButton
import com.google.android.material.card.MaterialCardView
import com.google.android.material.chip.ChipGroup
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.textfield.TextInputEditText

class AccountsFragment : BaseFragment(R.layout.fragment_accounts) {

    private val vm: AccountsViewModel by lazy {
        ViewModelProvider(this)[AccountsViewModel::class.java]
    }

    private lateinit var adapter: AccountAdapter
    private lateinit var list: RecyclerView
    private lateinit var empty: View
    private lateinit var statusTitle: TextView
    private lateinit var statusSub: TextView
    private lateinit var statusDot: View

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        super.onViewCreated(view, savedInstanceState)

        list = view.findViewById(R.id.accounts_list)
        empty = view.findViewById(R.id.accounts_empty)
        statusTitle = view.findViewById(R.id.account_status_title)
        statusSub = view.findViewById(R.id.account_status_sub)
        statusDot = view.findViewById(R.id.account_status_dot)

        adapter = AccountAdapter(
            onSelect = { vm.selectAccount(it.id) },
            onDelete = { confirmDelete(it) }
        )
        list.layoutManager = LinearLayoutManager(requireContext())
        list.adapter = adapter

        view.findViewById<MaterialButton>(R.id.btn_add_account).setOnClickListener { showAddDialog() }
        view.findViewById<MaterialButton>(R.id.btn_add_account_empty).setOnClickListener { showAddDialog() }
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

    private fun render(state: AccountsUiState) {
        adapter.activeId = state.activeId
        adapter.submitList(state.accounts)

        val hasAccounts = state.accounts.isNotEmpty()
        list.setVisible(hasAccounts)
        empty.setVisible(!hasAccounts)

        val active = state.accounts.find { it.id == state.activeId }
        when {
            active == null -> {
                statusTitle.text = getString(R.string.accounts_status_idle)
                statusSub.text = getString(R.string.accounts_empty_body)
                statusDot.setBackgroundResource(R.drawable.dot_idle)
            }
            state.engineRunning -> {
                statusTitle.text = active.label
                statusSub.text = getString(R.string.accounts_status_engine) + " · " + active.kindLabel
                statusDot.setBackgroundResource(R.drawable.dot_success)
            }
            else -> {
                statusTitle.text = active.label
                statusSub.text = getString(R.string.accounts_status_selected) + " · " + active.kindLabel
                statusDot.setBackgroundResource(R.drawable.dot_idle)
            }
        }
    }

    private fun showAddDialog() {
        val dialogView = LayoutInflater.from(requireContext())
            .inflate(R.layout.dialog_account, null, false)
        val input = dialogView.findViewById<TextInputEditText>(R.id.input)
        val kindGroup = dialogView.findViewById<ChipGroup>(R.id.kind_chip_group)

        val dialog = MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.accounts_add_title)
            .setView(dialogView)
            .setPositiveButton(R.string.action_save, null)
            .setNegativeButton(R.string.action_cancel, null)
            .create()

        dialog.setOnShowListener {
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val label = input.text?.toString().orEmpty()
                if (label.isBlank()) {
                    input.error = getString(R.string.accounts_error_empty)
                    return@setOnClickListener
                }
                val kind = if (kindGroup.checkedChipId == R.id.chip_kind_microsoft) {
                    MinecraftAccount.Kind.MICROSOFT
                } else {
                    MinecraftAccount.Kind.OFFLINE
                }
                vm.addAccount(label, kind)
                dialog.dismiss()
            }
        }
        dialog.show()
    }

    private fun confirmDelete(account: MinecraftAccount) {
        MaterialAlertDialogBuilder(requireContext())
            .setTitle(R.string.accounts_remove)
            .setMessage(getString(R.string.accounts_remove_confirm, account.label))
            .setPositiveButton(R.string.action_delete) { _, _ -> vm.removeAccount(account.id) }
            .setNegativeButton(R.string.action_cancel, null)
            .show()
    }
}
