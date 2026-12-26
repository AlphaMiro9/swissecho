# JNA und die erzeugte Rust-Anbindung arbeiten mit Reflexion.
-keep class com.sun.jna.** { *; }
-keep class uniffi.swissecho.** { *; }
# Rust sucht diese Funktion unter ihrem Namen.
-keep class ch.swissecho.Native { *; }
-dontwarn java.awt.**
