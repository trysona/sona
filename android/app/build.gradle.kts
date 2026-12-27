import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

// Clé de signature hors dépôt : SONA_KEYSTORE_PROPS ou le chemin par défaut.
val keyFile = file(System.getenv("SONA_KEYSTORE_PROPS") ?: "D:/Code/_assets/sona/android-keystore.properties")
val keyProps = Properties().apply { if (keyFile.exists()) keyFile.inputStream().use { load(it) } }

android {
    namespace = "fr.trysona.sona"
    compileSdk = 36
    defaultConfig {
        applicationId = "fr.trysona.sona"
        minSdk = 26
        targetSdk = 36
        // Le numéro vient de GitHub Actions : chaque version publiée s'installe par-dessus la précédente.
        val build = System.getenv("BUILD_NUMBER")?.toIntOrNull() ?: 0
        versionCode = 100 + build
        versionName = "0.3.$build"
        // Adresse du serveur par défaut (modifiable depuis les réglages).
        buildConfigField("boolean", "TRIAL", "false")
        buildConfigField("String", "API_URL", "\"https://141-253-108-13.sslip.io\"")
    }
    signingConfigs {
        if (keyFile.exists()) create("release") {
            storeFile = File(keyFile.parentFile, keyProps.getProperty("storeFile"))
            storePassword = keyProps.getProperty("password")
            keyAlias = keyProps.getProperty("alias")
            keyPassword = keyProps.getProperty("password")
        }
    }
    buildTypes {
        release {
            if (keyFile.exists()) signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = false
        }
        // « Sona essai » : s'installe à côté de Sona, sans la remplacer ni se mettre à jour toute seule (jamais publiée).
        create("essai") {
            initWith(getByName("release"))
            applicationIdSuffix = ".essai"
            versionNameSuffix = "-essai"
            buildConfigField("boolean", "TRIAL", "true")
        }
    }
    buildFeatures { compose = true; buildConfig = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    val bom = platform("androidx.compose:compose-bom:2025.09.01")
    implementation(bom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.4")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.4")
    implementation("androidx.browser:browser:1.9.0")
    implementation("com.squareup.okhttp3:okhttp:5.1.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.9.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    implementation("androidx.media3:media3-exoplayer:1.8.0")
    implementation("androidx.media3:media3-session:1.8.0")
    implementation("androidx.media3:media3-datasource-okhttp:1.8.0")
    implementation("io.coil-kt.coil3:coil-compose:3.3.0")
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.3.0")
    implementation("androidx.palette:palette-ktx:1.0.0")
    implementation("androidx.work:work-runtime-ktx:2.10.3")
    implementation("androidx.navigation:navigation-compose:2.9.5")
    testImplementation("junit:junit:4.13.2")
}
