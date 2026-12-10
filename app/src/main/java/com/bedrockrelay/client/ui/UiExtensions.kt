package com.bedrockrelay.client.ui

import android.view.View
import com.bedrockrelay.client.R
import com.google.android.material.snackbar.Snackbar
import androidx.core.content.ContextCompat

/** Shows or hides a view without touching the rest of the visibility enum. */
fun View.setVisible(visible: Boolean) {
    visibility = if (visible) View.VISIBLE else View.GONE
}

/**
 * Lightweight press feedback: the view scales down slightly while pressed and
 * springs back on release. Click handling is unaffected.
 */
fun View.applyPressAnimation(scale: Float = 0.97f) {
    setOnTouchListener { v, event ->
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN ->
                v.animate().scaleX(scale).scaleY(scale).setDuration(90L).start()
            android.view.MotionEvent.ACTION_UP,
            android.view.MotionEvent.ACTION_CANCEL ->
                v.animate().scaleX(1f).scaleY(1f).setDuration(150L).start()
        }
        false
    }
}

/** Snackbar helper with success/error coloring. */
fun View.showSnackbar(message: String, isError: Boolean = false, anchor: View? = null) {
    val snack = Snackbar.make(this, message, Snackbar.LENGTH_SHORT)
    anchor?.let { snack.anchorView = it }
    if (isError) {
        val color = ContextCompat.getColor(context, R.color.status_error)
        snack.setActionTextColor(color)
    }
    snack.show()
}

/** Converts dp to pixels for programmatic layout. */
fun View.dp(value: Float): Float = value * resources.displayMetrics.density
