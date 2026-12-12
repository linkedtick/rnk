# Keep JNI entry points: they are resolved by name from Kotlin.
-keepclasseswithmembernames class com.bedrockrelay.client.engine.NativeEngineBridge {
    native <methods>;
}

# Keep native method owners and their signatures intact.
-keep class com.bedrockrelay.client.engine.NativeEngineBridge { *; }

# Coroutines
-dontwarn kotlinx.coroutines.**
-keepclassmembers class kotlinx.coroutines.** { volatile <fields>; }
