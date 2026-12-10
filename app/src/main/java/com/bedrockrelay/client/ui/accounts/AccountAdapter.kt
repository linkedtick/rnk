package com.bedrockrelay.client.ui.accounts

import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.ListAdapter
import androidx.recyclerview.widget.RecyclerView
import com.bedrockrelay.client.R
import com.bedrockrelay.client.accounts.MinecraftAccount
import com.bedrockrelay.client.ui.setVisible
import com.google.android.material.button.MaterialButton
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class AccountAdapter(
    private val onSelect: (MinecraftAccount) -> Unit,
    private val onDelete: (MinecraftAccount) -> Unit
) : ListAdapter<MinecraftAccount, AccountAdapter.Holder>(DIFF) {

    private val dateFmt = SimpleDateFormat("d MMM yyyy", Locale.getDefault())

    class Holder(view: View) : RecyclerView.ViewHolder(view) {
        val avatar: TextView = view.findViewById(R.id.account_avatar)
        val name: TextView = view.findViewById(R.id.account_name)
        val sub: TextView = view.findViewById(R.id.account_sub)
        val activeChip: TextView = view.findViewById(R.id.account_active_chip)
        val delete: MaterialButton = view.findViewById(R.id.btn_account_delete)
        val card: View = view.findViewById(R.id.account_card)
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): Holder {
        val view = LayoutInflater.from(parent.context).inflate(R.layout.item_account, parent, false)
        return Holder(view)
    }

    override fun onBindViewHolder(holder: Holder, position: Int) {
        val account = getItem(position)
        val context = holder.itemView.context

        holder.avatar.text = account.label.firstOrNull()?.uppercaseChar()?.toString() ?: "?"
        holder.name.text = account.label
        holder.sub.text = context.getString(
            R.string.accounts_count_sub,
            account.kindLabel,
            dateFmt.format(Date(account.addedAt))
        )

        val active = account.id == activeId
        holder.activeChip.setVisible(active)

        holder.card.setOnClickListener { onSelect(account) }
        holder.delete.setOnClickListener { onDelete(account) }
    }

    /** Set by the fragment before submitting the list. */
    var activeId: String? = null
        set(value) {
            field = value
            notifyDataSetChanged()
        }

    private companion object {
        val DIFF = object : DiffUtil.ItemCallback<MinecraftAccount>() {
            override fun areItemsTheSame(oldItem: MinecraftAccount, newItem: MinecraftAccount): Boolean =
                oldItem.id == newItem.id

            override fun areContentsTheSame(oldItem: MinecraftAccount, newItem: MinecraftAccount): Boolean =
                oldItem == newItem
        }
    }
}
