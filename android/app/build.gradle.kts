plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Forks and local builds without a registered Firebase project retain Web Push.
if (file("google-services.json").isFile) apply(plugin = "com.google.gms.google-services")

dependencies {
    implementation("androidx.car.app:app:1.8.0")
    implementation("androidx.car.app:app-projected:1.8.0")
    androidTestImplementation("androidx.car.app:app-testing:1.8.0") {
        // On a real device Robolectric's service loader replaces Espresso's main looper.
        exclude(group = "org.robolectric")
    }
    implementation("com.google.firebase:firebase-messaging:26.0.3")
    // GameActivity: the Java half of the activity the Rust `android_main` runs inside (the native
    // half is compiled by the `android-activity` crate). It also carries GameTextInput, which is
    // what gives the app the real system IME instead of NativeActivity's raw ASCII key events.
    // Pulls androidx.appcompat transitively — hence the AppCompat theme in res/values/themes.xml,
    // without which the activity throws at startup.
    // Match android-activity 0.6.2's bundled native GameActivity 4.4.0 glue.
    implementation("androidx.games:games-activity:4.4.0")
    // Named explicitly rather than left to games-activity: the AAR marks its appcompat dependency
    // compile-only, so without this the Theme.AppCompat parent style doesn't resolve at all.
    implementation("androidx.appcompat:appcompat:1.7.0")
    val composeBom = platform("androidx.compose:compose-bom:2024.06.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    // Survives process death and reboot: the alert foreground service can be killed, and only a
    // scheduled worker gets the poll going again (see AlertWorker.kt / BootReceiver.kt).
    implementation("androidx.work:work-runtime-ktx:2.9.1")
    implementation("com.microsoft.onnxruntime:onnxruntime-android:1.23.2")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20260719")
    androidTestImplementation(composeBom)
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    // Compose pulls older Espresso, whose reflective InputManager API was removed in Android 17.
    androidTestImplementation("androidx.test.espresso:espresso-core:3.7.0")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
}

// Keep the display version synchronized with the workspace Cargo.toml.
val cargoVersion: String =
    Regex("""(?m)^version\s*=\s*"([^"]+)"""")
        .find(rootProject.file("../Cargo.toml").readText())
        ?.groupValues?.get(1)
        ?: error("no version in ../Cargo.toml")
// Permanent migration offset: stable 0.12.0 must upgrade beta.2's published code 120000.
// Later patches remain monotonic: 0.12.0 -> 120001, 0.12.1 -> 120002, 1.2.3 -> 1020004.
val cargoVersionCode: Int = cargoVersion.split(".", "-")
    .let { it[0].toInt() * 1_000_000 + it[1].toInt() * 10_000 + it[2].toInt() + 1 }

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

// Package just the generated station catalogue, shared with the site.
val carStations by tasks.registering(Sync::class) {
    from(rootProject.file("../site/src/data/nexrad-sites.json"))
    into(layout.buildDirectory.dir("generated/carStations"))
}

android {
    sourceSets["main"].assets.srcDir(layout.buildDirectory.dir("generated/carStations"))
    namespace = "io.hookecho.HookEcho"
    compileSdk = 36
    ndkVersion = "26.3.11579264"

    defaultConfig {
        // Test branch only. Preserve the GitHub install, its alerts and its app-private data.
        applicationId = "io.hookecho.HookEcho.autotest"
        // API 29 (Android 10): guarantees Vulkan 1.1 + AAudio + scoped storage semantics we design
        // around. arm64-v8a only for v1 — every phone that can run this ships it.
        minSdk = 29
        targetSdk = 36
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        testInstrumentationRunnerArguments["waitForActivitiesToComplete"] = "false"
        versionCode = cargoVersionCode
        versionName = cargoVersion
        ndk {
            abiFilters += "arm64-v8a"
        }
        externalNativeBuild.cmake.cppFlags += "-std=c++17"
    }

    buildFeatures { compose = true }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // cargo-ndk drops libhookecho.so into src/main/jniLibs/<abi>/; AGP just packages the prebuilt
    // library — the Rust build is driven outside Gradle (see ../build.sh and the release workflow).
    sourceSets["main"].jniLibs.srcDirs("src/main/jniLibs")

    externalNativeBuild {
        cmake { path = file("src/main/cpp/CMakeLists.txt") }
    }

    androidResources { noCompress += "onnx" }

    // cargo-ndk copies whatever it finds next to the cdylib, including build-script artifacts
    // (stale `libmvt_reader-*.so` orphans were shipping in every APK). The .so dir is a build
    // output, not a source tree — anything but libhookecho.so is garbage.
    tasks.named("preBuild") {
        dependsOn(carStations)
        doFirst {
            file("src/main/jniLibs").listFiles()?.forEach { abi ->
                abi.listFiles()?.filter { it.name != "libhookecho.so" }?.forEach { it.delete() }
            }
        }
    }

    buildTypes {
        // Debug is signed with the default debug key → directly `adb install`-able for sideload.
        // Release is signed in CI from a keystore in repo secrets (see .github/workflows/release.yml).
        release {
            isMinifyEnabled = false
        }
    }

    // Stable APK signature across CI runs: without this, every workflow run generates a fresh
    // debug keystore and phones refuse the update (INSTALL_FAILED_UPDATE_INCOMPATIBLE). CI
    // materializes the keystore from repo secrets and points these env vars at it; local builds
    // without the vars keep the default debug signing.
    val ksFile = System.getenv("HOOKECHO_KEYSTORE").takeUnless { it.isNullOrEmpty() }
    val ksPass = System.getenv("HOOKECHO_KEYSTORE_PASS").takeUnless { it.isNullOrEmpty() }
    if (ksFile != null && ksPass != null) {
        signingConfigs {
            create("stable") {
                storeFile = file(ksFile)
                storePassword = ksPass
                keyAlias = "hookecho"
                keyPassword = ksPass
                storeType = "PKCS12"
            }
        }
        buildTypes.getByName("debug").signingConfig = signingConfigs.getByName("stable")
        buildTypes.getByName("release").signingConfig = signingConfigs.getByName("stable")
    }
}
