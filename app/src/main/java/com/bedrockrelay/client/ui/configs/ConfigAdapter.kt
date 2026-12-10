package com.bedrockrelay.client.ui.configs

import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.ListAdapter
import androidx.recyclerview.widget.RecyclerView
import com.bedrockrelay.client.R
import com.bedrockrelay.client.config.RelayConfiguration
import com.bedrockrelay.client.ui.setVisible
import com.google.android.material.button.MaterialButton

class ConfigAdapter(
    private val onLoad: (RelayConfiguration) -> Unit,
    private val onMore: (RelayConfiguration, View) -> Unit
) : ListAdapter<RelayConfiguration, ConfigAdapter.Holder>(DIFF) {

    class Holder(view: View) : RecyclerView.ViewHolder(view) {
        val name: TextView = view.findViewById(R.id.config_name)
        val sub: TextView = view.findViewById(R.id.config_sub)
        val activePill: TextView = view.findViewById(R.id.config_active_pill)
        val more: MaterialButton = view.findViewById(R.id.btn_config_more)
        val card: View = view.findViewById(R.id.config_card)
    }

    var activeId: String? = null
        set(value) {
            field = value
            notifyDataSetChanged()
        }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): Holder {
        val view = LayoutInflater.from(parent.context).inflate(R.layout.item_config, parent, false)
        return Holder(view)
    }

    override fun onBindViewHolder(holder: Holder, position: Int) {
        val config = getItem(position)
        holder.name.text = config.name
        holder.sub.text =
            "${config.host}:${config.serverPort} · local ${config.localPort}"
        holder.activePill.setVisible(config.id == activeId)
        holder.card.setOnClickListener { onLoad(config) }
        holder.more.setOnClickListener { onMore(config, it) }
    }

    private companion object {
        val DIFF = object : DiffUtil.ItemCallback<RelayConfiguration>() {
            override fun areItemsTheSame(oldItem: RelayConfiguration, newItem: RelayConfiguration): Boolean =
                oldItem.id == newItem.id

            override fun areContentsTheSame(oldItem: RelayConfiguration, newItem: RelayConfiguration): Boolean =
                oldItem == newItem
        }
    }
}
