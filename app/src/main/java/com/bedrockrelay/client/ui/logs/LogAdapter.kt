package com.bedrockrelay.client.ui.logs

import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.core.content.ContextCompat
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.ListAdapter
import androidx.recyclerview.widget.RecyclerView
import com.bedrockrelay.client.R
import com.bedrockrelay.client.logs.LogEntry
import com.bedrockrelay.client.logs.LogLevel
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class LogAdapter : ListAdapter<LogEntry, LogAdapter.Holder>(DIFF) {

    private val timeFmt = SimpleDateFormat("HH:mm:ss.SSS", Locale.US)

    class Holder(view: View) : RecyclerView.ViewHolder(view) {
        val time: TextView = view.findViewById(R.id.log_time)
        val level: TextView = view.findViewById(R.id.log_level)
        val tag: TextView = view.findViewById(R.id.log_tag)
        val message: TextView = view.findViewById(R.id.log_message)
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): Holder {
        val view = LayoutInflater.from(parent.context).inflate(R.layout.item_log, parent, false)
        return Holder(view)
    }

    override fun onBindViewHolder(holder: Holder, position: Int) {
        val entry = getItem(position)
        val context = holder.itemView.context

        holder.time.text = timeFmt.format(Date(entry.timestampMs))
        holder.level.text = entry.level.label
        holder.tag.text = entry.tag
        holder.message.text = entry.message

        val (bg, color) = when (entry.level) {
            LogLevel.DEBUG -> R.drawable.bg_level_debug to R.color.status_idle
            LogLevel.INFO -> R.drawable.bg_level_info to R.color.accent_blue
            LogLevel.WARN -> R.drawable.bg_level_warn to R.color.status_warning
            LogLevel.ERROR -> R.drawable.bg_level_error to R.color.status_error
        }
        holder.level.setBackgroundResource(bg)
        holder.level.setTextColor(ContextCompat.getColor(context, color))
        holder.message.setTextColor(
            ContextCompat.getColor(
                context,
                if (entry.level == LogLevel.ERROR) R.color.text_primary else R.color.text_secondary
            )
        )
    }

    private companion object {
        val DIFF = object : DiffUtil.ItemCallback<LogEntry>() {
            override fun areItemsTheSame(oldItem: LogEntry, newItem: LogEntry): Boolean =
                oldItem.id == newItem.id

            override fun areContentsTheSame(oldItem: LogEntry, newItem: LogEntry): Boolean =
                oldItem == newItem
        }
    }
}
