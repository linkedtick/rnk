package com.bedrockrelay.client

import android.os.Bundle
import android.view.WindowManager
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.fragment.app.Fragment
import com.bedrockrelay.client.engine.EngineRepository
import com.bedrockrelay.client.engine.EngineState
import com.bedrockrelay.client.logs.LogRepository
import com.bedrockrelay.client.settings.AppSettings
import com.bedrockrelay.client.ui.accounts.AccountsFragment
import com.bedrockrelay.client.ui.configs.ConfigurationsFragment
import com.bedrockrelay.client.ui.dashboard.DashboardFragment
import com.bedrockrelay.client.ui.logs.LogsFragment
import com.bedrockrelay.client.ui.navigation.Screen
import com.bedrockrelay.client.ui.settings.SettingsFragment
import com.bedrockrelay.client.ui.showSnackbar
import com.google.android.material.bottomnavigation.BottomNavigationView
import com.google.android.material.color.DynamicColors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

/**
 * Single-activity shell: hosts the five destinations behind a bottom
 * navigation bar and keeps process-wide concerns (screen-on flag, log
 * settings) in sync with engine state.
 */
class MainActivity : AppCompatActivity(R.layout.activity_main) {

    private lateinit var bottomNav: BottomNavigationView
    private var currentScreen: Screen = Screen.DASHBOARD
    private var suppressNavCallback = false
    private val activityScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    override fun onCreate(savedInstanceState: Bundle?) {
        if (AppSettings.settings.value.dynamicColor) {
            DynamicColors.applyToActivityIfAvailable(this)
        }
        super.onCreate(savedInstanceState)

        bottomNav = findViewById(R.id.bottom_navigation)
        bottomNav.setOnItemSelectedListener { item ->
            val screen = Screen.fromMenuId(item.itemId)
            if (screen != null && !suppressNavCallback) {
                showScreen(screen)
            }
            screen != null
        }

        onBackPressedDispatcher.addCallback(
            this,
            object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    if (currentScreen != Screen.DASHBOARD) {
                        showScreen(Screen.DASHBOARD)
                    } else {
                        isEnabled = false
                        onBackPressedDispatcher.onBackPressed()
                        isEnabled = true
                    }
                }
            }
        )

        if (savedInstanceState == null) {
            showScreen(Screen.DASHBOARD)
        } else {
            currentScreen = savedInstanceState.getString(KEY_SCREEN)
                ?.let { saved -> Screen.entries.find { it.name == saved } }
                ?: Screen.DASHBOARD
            syncNavSelection()
        }

        observeEngineState()
        observeLogSettings()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(KEY_SCREEN, currentScreen.name)
    }

    private fun showScreen(screen: Screen) {
        val alreadyThere = screen == currentScreen &&
            supportFragmentManager.findFragmentByTag(screen.name) != null
        if (alreadyThere) return

        currentScreen = screen
        val fragment: Fragment = when (screen) {
            Screen.DASHBOARD -> DashboardFragment()
            Screen.ACCOUNTS -> AccountsFragment()
            Screen.CONFIGS -> ConfigurationsFragment()
            Screen.LOGS -> LogsFragment()
            Screen.SETTINGS -> SettingsFragment()
        }

        supportFragmentManager.beginTransaction()
            .setCustomAnimations(
                R.anim.fragment_fade_in,
                R.anim.fragment_fade_out,
                R.anim.fragment_slide_back_in,
                R.anim.fragment_slide_back_out
            )
            .replace(R.id.fragment_container, fragment, screen.name)
            .commit()

        syncNavSelection()
        LogRepository.d("nav", "Opened ${screen.name.lowercase()}")
    }

    private fun syncNavSelection() {
        if (bottomNav.selectedItemId != currentScreen.menuId) {
            suppressNavCallback = true
            bottomNav.selectedItemId = currentScreen.menuId
            suppressNavCallback = false
        }
    }

    private fun observeEngineState() {
        activityScope.launch {
            EngineRepository.status.collectLatest { status ->
                val keepOn = AppSettings.settings.value.keepScreenOn &&
                    status.state == EngineState.RUNNING
                if (keepOn) {
                    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                } else {
                    window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                }
            }
        }
    }

    private fun observeLogSettings() {
        activityScope.launch {
            AppSettings.settings.collectLatest { settings ->
                LogRepository.setMinLevel(settings.logLevel)
                LogRepository.setCapacity(settings.logBufferSize)
            }
        }
    }

    companion object {
        private const val KEY_SCREEN = "screen"
    }
}
