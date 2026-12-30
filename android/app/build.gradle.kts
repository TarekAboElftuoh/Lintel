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

    buildTypes {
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
