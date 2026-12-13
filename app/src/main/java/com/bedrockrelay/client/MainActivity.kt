package com.bedrockrelay.client

import android.app.NativeActivity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.widget.Toast

class MainActivity : NativeActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Settings.canDrawOverlays(this)) {
            startService(Intent(this, OverlayService::class.java))
        } else {
            // Ask the user to grant "Display over other apps" so the
            // floating click-GUI button can appear above Minecraft.
            try {
                val intent = Intent(
                    Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                    Uri.parse("package:$packageName"),
                )
                startActivity(intent)
                Toast.makeText(
                    this,
                    "Enable 'Display over other apps' for Bedrock Relay, then reopen.",
                    Toast.LENGTH_LONG,
                ).show()
            } catch (e: Exception) {
                Toast.makeText(this, "Could not open overlay settings: ${e.message}", Toast.LENGTH_LONG).show()
            }
        }
    }

    override fun onResume() {
        super.onResume()
        // If the user just granted the permission, start the overlay service.
        if (Settings.canDrawOverlays(this)) {
            try {
                startService(Intent(this, OverlayService::class.java))
            } catch (_: Exception) {
            }
        }
    }
}
