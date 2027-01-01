plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
}

// One version for everything: `[workspace.package]` in the root Cargo.toml.
val lintelVersion: String = providers.fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml")).asText.map {
    checkNotNull(Regex("""(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"""").find(it)) { "no version in Cargo.toml" }.groupValues[1]
}.get()

/** The same sum as `build_number` in lintel-update: the updater compares the two. */
val lintelBuild: Int = lintelVersion.split('.').map(String::toInt).let { (major, minor, patch) ->
    check(minor < 1_000 && patch < 1_000) { "version part above 999" }
    major * 1_000_000 + minor * 1_000 + patch
}

android {
    namespace = "online.ta13.lintel"
    compileSdk = 36

    defaultConfig {
        // Provisional until the package ID and signing key are fixed (decision D5).
        applicationId = "online.ta13.lintel"
        minSdk = 24
        targetSdk = 35
        versionCode = lintelBuild
        versionName = lintelVersion
    }

    flavorDimensions += "edition"
    productFlavors {
        // Browser-installable official APK: no AccessibilityService, zero Play Protect block.
        create("standard") {
            dimension = "edition"
        }
        // Full APK for ADB install: includes CopyWatch AccessibilityService for auto-copy.
        create("full") {
            dimension = "edition"
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".dev"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    buildTypes {
        // The release build under another name, to test beside the real app.
        create("dev") {
            initWith(getByName("release"))
            applicationIdSuffix = ".dev"
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += "release"
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.foundation)
    implementation(libs.compose.ui)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.core.ktx)
    implementation(libs.zxing.core)
    testImplementation("junit:junit:4.13.2")
}

/**
 * The Rust core is built apart from Gradle. An old one in a new app fails in silence, so
 * nothing is packaged while its sources are newer. `scripts/build-jni.ps1` builds it.
 */
val checkCore by tasks.registering {
    val library = layout.projectDirectory.file("src/main/jniLibs/arm64-v8a/liblintel_jni.so").asFile
    val sources = listOf("jni", "core", "proto", "crypto").map { rootDir.resolve("../crates/lintel-$it/src") }
    doLast {
        check(library.isFile) { "liblintel_jni.so is missing: run scripts/build-jni.ps1" }
        val newer = sources.flatMap { it.walkTopDown().filter { file -> file.extension == "rs" } }
            .filter { it.lastModified() > library.lastModified() }
        check(newer.isEmpty()) { "liblintel_jni.so is older than ${newer.first().name}: run scripts/build-jni.ps1" }
    }
}
tasks.matching { it.name.startsWith("merge") && it.name.endsWith("JniLibFolders") }.configureEach { dependsOn(checkCore) }

// `ClipSetupTest` reads these as they are: a change to one has to run it again.
tasks.withType<Test>().configureEach {
    inputs.files(
        "src/main/AndroidManifest.xml",
        "src/full/AndroidManifest.xml",
        fileTree("src/main/res/xml"),
        fileTree("src/full/res/xml"),
        "../../crates/lintel-core/src/clip.rs",
        "../../crates/lintel-app/src/runtime/clipboard.rs",
    )
}
