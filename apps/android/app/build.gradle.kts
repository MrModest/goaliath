plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

val releaseVersion = providers.gradleProperty("releaseVersion").orNull
val releaseVersionCode = releaseVersion?.let { version ->
    require(Regex("[0-9]+[.][0-9]+[.][0-9]+").matches(version)) {
        "releaseVersion must use major.minor.patch"
    }
    val (major, minor, patch) = version.split('.').map { it.toInt() }
    require(major in 0..2099 && minor in 0..999 && patch in 0..999) {
        "releaseVersion exceeds the Android versionCode range"
    }
    major * 1_000_000 + minor * 1_000 + patch + 1
}
val releaseKeystore = providers.environmentVariable("ANDROID_KEYSTORE_PATH").orNull
val releaseStorePassword = providers.environmentVariable("ANDROID_KEYSTORE_PASSWORD").orNull
val releaseKeyAlias = providers.environmentVariable("ANDROID_KEY_ALIAS").orNull
val releaseKeyPassword = providers.environmentVariable("ANDROID_KEY_PASSWORD").orNull

android {
    namespace = "dev.goaliath.android"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "dev.goaliath.android"
        minSdk = 31
        targetSdk = 37
        versionCode = releaseVersionCode ?: 1
        versionName = releaseVersion ?: "0.1.0"
    }

    val releaseSigning = if (
        listOf(releaseKeystore, releaseStorePassword, releaseKeyAlias, releaseKeyPassword)
            .all { !it.isNullOrBlank() }
    ) {
        signingConfigs.create("release") {
            storeFile = file(requireNotNull(releaseKeystore))
            storePassword = releaseStorePassword
            keyAlias = releaseKeyAlias
            keyPassword = releaseKeyPassword
        }
    } else {
        null
    }

    buildTypes {
        release {
            signingConfig = releaseSigning
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    buildFeatures { compose = true }

    lint {
        warningsAsErrors = false
        abortOnError = true
    }
}


dependencies {
    implementation(libs.glance.appwidget)
    implementation(libs.work.runtime)
    implementation(libs.datastore.preferences)
    implementation(libs.activity.compose)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.material3)
    implementation(libs.serialization.json)
    testImplementation(libs.junit)
}
