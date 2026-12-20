plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.kotlin.serialization)
}

android {
    namespace = "dev.goaliath.android"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "dev.goaliath.android"
        minSdk = 31
        targetSdk = 37
        versionCode = 1
        versionName = "0.1.0"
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
