# JNA — dibutuhkan oleh UniFFI binding
-keep class com.sun.jna.** { *; }
-dontwarn com.sun.jna.**

# UniFFI generated bindings
-keep class uniffi.subtitle_ffi.** { *; }
-dontwarn uniffi.subtitle_ffi.**
