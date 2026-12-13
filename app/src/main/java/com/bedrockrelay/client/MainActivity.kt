package com.bedrockrelay.client

import android.app.NativeActivity
import android.content.Intent
import android.os.Bundle
import android.provider.Settings

class MainActivity : NativeActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Auto-start the floating overlay button when permission is granted,
        // so the click GUI is reachable above Minecraft with one tap.
        if (Settings.canDrawOverlays(this)) {
            startService(Intent(this, OverlayService::class.java))
        }
    }
}
