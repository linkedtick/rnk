package com.bedrockrelay.client.ui.navigation

import androidx.annotation.IdRes
import com.bedrockrelay.client.R

/** Destinations of the bottom navigation. */
enum class Screen(@IdRes val menuId: Int) {
    DASHBOARD(R.id.nav_dashboard),
    ACCOUNTS(R.id.nav_accounts),
    CONFIGS(R.id.nav_configs),
    LOGS(R.id.nav_logs),
    SETTINGS(R.id.nav_settings);

    companion object {
        fun fromMenuId(id: Int): Screen? = entries.find { it.menuId == id }
    }
}
