package com.bedrockrelay.client

import android.app.Service
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.os.IBinder
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

/**
 * Floating click-GUI that opens above Minecraft with one tap.
 *
 * Shows a small draggable "M" button. Tapping it expands into a full
 * overlay panel (modules, chat, status) that stays on top of other apps.
 * Tapping the minimize button collapses it back to the "M" button.
 */
class OverlayService : Service() {
    private var windowManager: WindowManager? = null
    private var floatingView: View? = null
    private var params: WindowManager.LayoutParams? = null
    private var expanded = false

    // Expanded panel views
    private var chatLogView: TextView? = null
    private var statusView: TextView? = null

    override fun onCreate() {
        super.onCreate()
        showFloatingButton()
    }

    private fun showFloatingButton() {
        windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        val button = Button(this).apply {
            text = "M"
            textSize = 16f
            setBackgroundColor(Color.parseColor("#6750A4"))
            setTextColor(Color.WHITE)
            typeface = Typeface.DEFAULT_BOLD
        }
        val p = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = 40
            y = 120
        }
        params = p

        button.setOnTouchListener(object : View.OnTouchListener {
            var initialX = 0
            var initialY = 0
            var initialTouchX = 0f
            var initialTouchY = 0f
            override fun onTouch(v: View, event: MotionEvent): Boolean {
                when (event.action) {
                    MotionEvent.ACTION_DOWN -> {
                        initialX = p.x
                        initialY = p.y
                        initialTouchX = event.rawX
                        initialTouchY = event.rawY
                        return true
                    }
                    MotionEvent.ACTION_MOVE -> {
                        p.x = initialX + (event.rawX - initialTouchX).toInt()
                        p.y = initialY + (event.rawY - initialTouchY).toInt()
                        windowManager?.updateViewLayout(floatingView, p)
                        return true
                    }
                    MotionEvent.ACTION_UP -> {
                        val dx = event.rawX - initialTouchX
                        val dy = event.rawY - initialTouchY
                        if (dx * dx + dy * dy < 100) {
                            expandPanel()
                        }
                        return true
                    }
                }
                return false
            }
        })

        floatingView = button
        windowManager?.addView(floatingView, p)
    }

    private fun expandPanel() {
        if (expanded) return
        expanded = true
        windowManager?.removeView(floatingView)

        val panel = buildPanel()
        val p = WindowManager.LayoutParams(
            dp(320),
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = 40
            y = 80
        }
        params = p
        floatingView = panel
        windowManager?.addView(floatingView, p)
    }

    private fun buildPanel(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#1E1B2E"))
            setPadding(dp(12), dp(10), dp(12), dp(10))
        }

        // Header row
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val title = TextView(this).apply {
            text = "BedrockRelay"
            textSize = 16f
            setTextColor(Color.WHITE)
            typeface = Typeface.DEFAULT_BOLD
        }
        header.addView(title, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val minimize = Button(this).apply {
            text = "—"
            textSize = 12f
            setBackgroundColor(Color.parseColor("#3C3950"))
            setTextColor(Color.WHITE)
            setOnClickListener { collapsePanel() }
        }
        header.addView(minimize, LinearLayout.LayoutParams(dp(36), dp(36)))
        root.addView(header)

        // Status line
        statusView = TextView(this).apply {
            text = "Status: idle"
            textSize = 12f
            setTextColor(Color.parseColor("#B0AEC0"))
            setPadding(0, dp(6), 0, dp(6))
        }
        root.addView(statusView)

        // Modules section
        val modulesTitle = TextView(this).apply {
            text = "Modules"
            textSize = 13f
            setTextColor(Color.parseColor("#9A98B0"))
            typeface = Typeface.DEFAULT_BOLD
            setPadding(0, dp(4), 0, dp(4))
        }
        root.addView(modulesTitle)

        val moduleNames = listOf(
            "LAN advertisement",
            "Wi-Fi multicast lock",
            "Keep screen awake",
            "Log LAN pings",
            "Auto-launch Minecraft",
            "Log chat messages"
        )
        for (name in moduleNames) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, dp(2), 0, dp(2))
            }
            val label = TextView(this).apply {
                text = name
                textSize = 13f
                setTextColor(Color.WHITE)
            }
            row.addView(label, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            val toggle = Button(this).apply {
                text = "ON"
                textSize = 11f
                setBackgroundColor(Color.parseColor("#4CAF50"))
                setTextColor(Color.WHITE)
                setOnClickListener {
                    if (text == "ON") {
                        text = "OFF"
                        setBackgroundColor(Color.parseColor("#555555"))
                    } else {
                        text = "ON"
                        setBackgroundColor(Color.parseColor("#4CAF50"))
                    }
                }
            }
            row.addView(toggle, LinearLayout.LayoutParams(dp(48), dp(32)))
            root.addView(row)
        }

        // Chat section
        val chatTitle = TextView(this).apply {
            text = "Chat"
            textSize = 13f
            setTextColor(Color.parseColor("#9A98B0"))
            typeface = Typeface.DEFAULT_BOLD
            setPadding(0, dp(8), 0, dp(4))
        }
        root.addView(chatTitle)

        val chatScroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                dp(120)
            )
            setBackgroundColor(Color.parseColor("#12101E"))
        }
        chatLogView = TextView(this).apply {
            text = ""
            textSize = 12f
            setTextColor(Color.parseColor("#D0CEE0"))
            setPadding(dp(6), dp(6), dp(6), dp(6))
        }
        chatScroll.addView(chatLogView)
        root.addView(chatScroll)

        val inputRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(6), 0, 0)
        }
        val input = EditText(this).apply {
            hint = "Type a message..."
            textSize = 13f
            setTextColor(Color.WHITE)
            setHintTextColor(Color.parseColor("#666680"))
            setBackgroundColor(Color.parseColor("#2A2740"))
            setPadding(dp(8), dp(6), dp(8), dp(6))
        }
        inputRow.addView(input, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val send = Button(this).apply {
            text = "Send"
            textSize = 12f
            setBackgroundColor(Color.parseColor("#6750A4"))
            setTextColor(Color.WHITE)
            setOnClickListener {
                val msg = input.text.toString().trim()
                if (msg.isNotEmpty()) {
                    appendChat("You: $msg")
                    input.setText("")
                }
            }
        }
        inputRow.addView(send, LinearLayout.LayoutParams(dp(60), LinearLayout.LayoutParams.WRAP_CONTENT))
        root.addView(inputRow)

        // Allow dragging the whole panel
        root.setOnTouchListener(object : View.OnTouchListener {
            var initialX = 0
            var initialY = 0
            var initialTouchX = 0f
            var initialTouchY = 0f
            override fun onTouch(v: View, event: MotionEvent): Boolean {
                val p = params ?: return false
                when (event.action) {
                    MotionEvent.ACTION_DOWN -> {
                        initialX = p.x
                        initialY = p.y
                        initialTouchX = event.rawX
                        initialTouchY = event.rawY
                        return true
                    }
                    MotionEvent.ACTION_MOVE -> {
                        p.x = initialX + (event.rawX - initialTouchX).toInt()
                        p.y = initialY + (event.rawY - initialTouchY).toInt()
                        windowManager?.updateViewLayout(floatingView, p)
                        return true
                    }
                }
                return false
            }
        })

        return root
    }

    private fun collapsePanel() {
        if (!expanded) return
        expanded = false
        windowManager?.removeView(floatingView)

        // Re-create the floating button
        val button = Button(this).apply {
            text = "M"
            textSize = 16f
            setBackgroundColor(Color.parseColor("#6750A4"))
            setTextColor(Color.WHITE)
            typeface = Typeface.DEFAULT_BOLD
        }
        val p = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = 40
            y = 120
        }
        params = p

        button.setOnTouchListener(object : View.OnTouchListener {
            var initialX = 0
            var initialY = 0
            var initialTouchX = 0f
            var initialTouchY = 0f
            override fun onTouch(v: View, event: MotionEvent): Boolean {
                when (event.action) {
                    MotionEvent.ACTION_DOWN -> {
                        initialX = p.x
                        initialY = p.y
                        initialTouchX = event.rawX
                        initialTouchY = event.rawY
                        return true
                    }
                    MotionEvent.ACTION_MOVE -> {
                        p.x = initialX + (event.rawX - initialTouchX).toInt()
                        p.y = initialY + (event.rawY - initialTouchY).toInt()
                        windowManager?.updateViewLayout(floatingView, p)
                        return true
                    }
                    MotionEvent.ACTION_UP -> {
                        val dx = event.rawX - initialTouchX
                        val dy = event.rawY - initialTouchY
                        if (dx * dx + dy * dy < 100) {
                            expandPanel()
                        }
                        return true
                    }
                }
                return false
            }
        })

        floatingView = button
        windowManager?.addView(floatingView, p)
    }

    private fun appendChat(msg: String) {
        chatLogView?.append("$msg\n")
    }

    private fun dp(value: Int): Int =
        TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP,
            value.toFloat(),
            resources.displayMetrics
        ).toInt()

    override fun onDestroy() {
        super.onDestroy()
        floatingView?.let { windowManager?.removeView(it) }
        floatingView = null
    }

    override fun onBind(intent: Intent?): IBinder? = null
}
