package com.bedrockrelay.client.engine

import android.util.Log

/**
 * JNI facade over the Rust relay engine (see `rust-engine/`).
 *
 * The bridge never fabricates results: every method forwards to native code
 * and returns its raw JSON reply. If the shared library is missing, every
 * call reports failure and [isLoaded] stays false so the UI can show an
 * honest "engine unavailable" state.
 */
object NativeEngineBridge {

    private const val TAG = "NativeEngineBridge"
    private const val LIBRARY = "relay_engine"

    /** True when librelay_engine.so loaded successfully. */
    val isLoaded: Boolean

    /** Human readable load failure, or null when loaded. */
    val loadError: String?

    init {
        var error: String? = null
        try {
            System.loadLibrary(LIBRARY)
        } catch (t: Throwable) {
            error = t.message ?: t.javaClass.simpleName
            Log.w(TAG, "Failed to load $LIBRARY: $error")
        }
        loadError = error
        isLoaded = error == null
    }

    /** Initializes the native engine; returns a JSON status envelope. */
    external fun nativeInit(): String

    /** Starts the relay toward [host]:[port], listening on 127.0.0.1:[localPort]. */
    external fun nativeStart(host: String, port: Int, localPort: Int): String

    /** Requests a graceful stop. */
    external fun nativeStop(): String

    /** Returns the current engine status as JSON. */
    external fun nativeStatus(): String

    /** Returns log entries with an id greater than [sinceId] as JSON. */
    external fun nativePollLogs(sinceId: Long): String

    /** Performs a real RakNet unconnected ping; returns JSON. */
    external fun nativePing(host: String, port: Int): String
}
