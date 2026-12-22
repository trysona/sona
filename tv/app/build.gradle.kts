plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

android {
    namespace = "fr.sona.tv"
    compileSdk = 35

    defaultConfig {
        applicationId = "fr.sona.tv"
        // Android TV 7.1 : la première version qui connaît le certificat Let's Encrypt du serveur Sona
        // (Fire OS 6, Chromecast avec Google TV, Shield, Sony/Philips/TCL…).
        minSdk = 25
        targetSdk = 34
        // Numéro d'exécution du workflow : toujours plus grand que l'APK installé.
        versionCode = System.getenv("BUILD_NUMBER")?.toIntOrNull() ?: 1
        versionName = "1.0.${System.getenv("BUILD_NUMBER") ?: "0"}"
    }

    // Deux clés. Ce qui est publié est signé avec la clé privée de Sona, que seul le workflow reçoit
    // (secrets du dépôt, voir tv/creer-cle.sh). Sans elle (build à la main, pull request), la clé de
    // débogage publique d'Android : ces APK-là ne peuvent pas mettre à jour une version publiée.
    val privateKey = System.getenv("TV_KEYSTORE_FILE")?.takeIf { it.isNotBlank() }
    signingConfigs {
        create("sona") {
            storeFile = file("sona-debug.keystore")
            storePassword = "android"
            keyAlias = "androiddebugkey"
            keyPassword = "android"
        }
        if (privateKey != null) {
            create("publication") {
                storeFile = file(privateKey)
                storeType = "pkcs12"
                storePassword = System.getenv("TV_KEYSTORE_PASSWORD")
                keyAlias = "sona-tv"
                keyPassword = System.getenv("TV_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        debug {
            signingConfig = signingConfigs.getByName("sona")
        }
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("publication") ?: signingConfigs.getByName("sona")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
        // Media3 marque une grande partie de son API « instable » (UnstableApi) : on l'accepte.
        freeCompilerArgs += listOf(
            "-opt-in=androidx.media3.common.util.UnstableApi",
            "-opt-in=androidx.compose.material3.ExperimentalMaterial3Api",
            "-opt-in=androidx.compose.ui.ExperimentalComposeUiApi",
            "-opt-in=androidx.compose.foundation.ExperimentalFoundationApi",
        )
    }
    buildFeatures {
        compose = true
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")

    implementation(platform("androidx.compose:compose-bom:2024.12.01"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")

    implementation("androidx.media3:media3-exoplayer:1.5.1")
    implementation("androidx.media3:media3-session:1.5.1")

    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.7.3")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("io.coil-kt:coil-compose:2.7.0")
    implementation("com.google.zxing:core:3.5.3")
    implementation("androidx.palette:palette-ktx:1.0.0")
}
