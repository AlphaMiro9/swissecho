import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val root = rootProject.projectDir.parentFile

// Eigener Schlüssel für die Veröffentlichung; android/keystore.properties bleibt ausserhalb von git.
val keys = Properties().apply {
    rootProject.file("keystore.properties").takeIf { it.exists() }?.inputStream()?.use(::load)
}

// Baut die Rust-Bibliothek und die Kotlin-Anbindung vor jedem Android-Build.
val rust = tasks.register<Exec>("buildRust") {
    workingDir = root
    commandLine("bash", "build-rust.sh")
    // Nur neu übersetzen, wenn sich am Rust-Code etwas geändert hat.
    inputs.files(fileTree(root.resolve("crates")), root.resolve("Cargo.toml"), root.resolve("Cargo.lock"), root.resolve("build-rust.sh"))
    outputs.dirs("src/main/jniLibs", "src/main/java/uniffi")
}
tasks.named("preBuild") { dependsOn(rust) }

android {
    namespace = "ch.swissecho"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    defaultConfig {
        applicationId = "ch.swissecho"
        minSdk = 26
        targetSdk = 37
        versionCode = 24
        versionName = "1.2.1"
        // Leer = keine Katalog-Updates. Werte in gradle.properties oder mit -P setzen.
        buildConfigField("String", "CATALOG_URL", "\"${providers.gradleProperty("swissecho.catalogUrl").getOrElse("")}\"")
        buildConfigField("String", "CATALOG_KEY", "\"${providers.gradleProperty("swissecho.catalogKey").getOrElse("")}\"")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += "arm64-v8a" }
    }
    signingConfigs {
        if (keys.isNotEmpty()) create("own") {
            storeFile = rootProject.file(keys.getProperty("storeFile"))
            storePassword = keys.getProperty("storePassword")
            keyAlias = keys.getProperty("keyAlias")
            keyPassword = keys.getProperty("keyPassword", keys.getProperty("storePassword"))
        }
    }
    buildTypes {
        // Eigene Kennung: Tests und Entwicklung berühren die installierte App nicht.
        debug {
            applicationIdSuffix = ".debug"
            manifestPlaceholders["name"] = "SwissEcho Test"
            // Der Emulator braucht x86_64; auf Handys wäre das nur Ballast.
            ndk { abiFilters += "x86_64" }
        }
        release {
            manifestPlaceholders["name"] = "SwissEcho"
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // Ohne eigenen Schlüssel: Entwicklungsstand mit dem Debug-Schlüssel.
            signingConfig = signingConfigs.findByName("own") ?: signingConfigs.getByName("debug")
        }
        // Wie release, aber neben der echten App installierbar; für Messungen.
        create("benchmark") {
            initWith(getByName("release"))
            applicationIdSuffix = ".bench"
            manifestPlaceholders["name"] = "SwissEcho Test"
            matchingFallbacks += "release"
            signingConfig = signingConfigs.getByName("debug")
            // Für das Startprofil müssen die Namen im Code lesbar bleiben.
            if (providers.gradleProperty("profile").isPresent) {
                isMinifyEnabled = false
                isShrinkResources = false
            }
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    // Dieselben Bedienabläufe auf dem Gerät und mit Robolectric.
    sourceSets {
        getByName("test").kotlin.directories.add("src/sharedTest/java")
        getByName("androidTest").kotlin.directories.add("src/sharedTest/java")
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    testOptions.unitTests {
        isIncludeAndroidResources = true
        all { test ->
            // Seitenbilder ohne Gerät: ./gradlew testDebugUnitTest -Pscreens --tests '*ScreensTest'
            test.systemProperty("screens", providers.gradleProperty("screens").isPresent)
            test.systemProperty("robolectric.graphicsMode", "NATIVE")
            test.systemProperty("jna.library.path", root.resolve("target/release").path)
            test.maxHeapSize = "3g"
        }
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.media3:media3-exoplayer:1.11.2")
    implementation("androidx.media3:media3-exoplayer-hls:1.11.2")
    implementation("androidx.media3:media3-session:1.11.2")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.profileinstaller:profileinstaller:1.4.1")
    implementation("androidx.camera:camera-camera2:1.7.0")
    implementation("androidx.camera:camera-lifecycle:1.7.0")
    implementation("androidx.camera:camera-compose:1.7.0")
    implementation("io.coil-kt.coil3:coil-compose:3.7.0")
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.7.0")
    implementation("sh.calvin.reorderable:reorderable:3.1.0")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.18.1")
    testImplementation(platform("androidx.compose:compose-bom:2026.12.00"))
    testImplementation("androidx.compose.ui:ui-test-junit4")
    testImplementation("androidx.test.ext:junit:1.3.0")
    testImplementation("net.java.dev.jna:jna:5.19.1")
    androidTestImplementation(platform("androidx.compose:compose-bom:2026.12.00"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test:core:1.7.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
