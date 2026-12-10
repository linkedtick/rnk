package com.bedrockrelay.client.engine

import android.content.Context
import android.content.pm.PackageManager
import com.bedrockrelay.client.logs.LogRepository
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Resolves the real Minecraft installation state through PackageManager.
 * Nothing is assumed: if the package is absent, the UI says so.
 */
object MinecraftDetector {

    private const val TAG = "MinecraftDetect"

    /** Package ids used by official Minecraft Bedrock builds on Android. */
    private val PACKAGE_IDS = listOf(
        "com.mojang.minecraftpe",
        "com.mojang.minecraftpe.beta"
    )

    suspend fun detect(context: Context): MinecraftInstall = withContext(Dispatchers.IO) {
        val pm = context.applicationContext.packageManager
        for (id in PACKAGE_IDS) {
            try {
                val info = pm.getPackageInfo(id, 0)
                val version = info.versionName
                LogRepository.d(TAG, "Found $id version=$version")
                return@withContext MinecraftInstall(installed = true, versionName = version, packageName = id)
            } catch (e: PackageManager.NameNotFoundException) {
                // try the next candidate
            } catch (t: Throwable) {
                LogRepository.w(TAG, "Package query failed for $id: ${t.message}")
            }
        }
        MinecraftInstall(installed = false, versionName = null, packageName = null)
    }
}
