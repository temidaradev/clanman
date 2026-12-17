plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.compose)
}

// The full Akort interface (akort's thin mobile client, backed by the Rust SDK in upstream
// builds) lives in the akort submodule; this module compiles its Compose UI and theme into
// Clanman so the Akort tab can host every Akort feature.
android {
    namespace = "dev.akort"
    compileSdk = 37

    defaultConfig {
        minSdk = 26
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
    }

    sourceSets {
        getByName("main") {
            java.setSrcDirs(listOf("src/main/java", "../../../third_party/akort/apps/mobile-android/app/src/main/java"))
            kotlin.srcDirs("src/main/java", "../../../third_party/akort/apps/mobile-android/app/src/main/java")
            res.setSrcDirs(listOf("src/main/res", "../../../third_party/akort/apps/mobile-android/app/src/main/res"))
        }
    }
}

dependencies {
    val composeBom = platform(libs.compose.bom)
    implementation(composeBom)
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.compose.ui)
    implementation(libs.compose.ui.graphics)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.compose.material.icons.extended)
}

