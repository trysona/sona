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
        externalNativeBuild { cmake { arguments += listOf("-DANDROID_STL=c++_static", "-DCMAKE_BUILD_TYPE=Release") } }
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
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
    // Cœur AutoMix en C++ (dossier automix/ à la racine), commun avec iOS.
    ndkVersion = "27.3.13750724"
    externalNativeBuild { cmake { path = file("src/main/cpp/CMakeLists.txt") } }
    sourceSets["main"].assets.srcDir("../../automix/models")
    androidResources { noCompress += "bin" }
    testOptions { unitTests.isIncludeAndroidResources = true }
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
    testImplementation("org.robolectric:robolectric:4.16")
    testImplementation("androidx.test:core:1.7.0")
    testImplementation("androidx.media3:media3-test-utils-robolectric:1.8.0")
}

// L'Android simulé des tests passe par Gradle (cache, reprises) plutôt que par le téléchargement de Robolectric, qui échoue parfois.
val simulatedAndroid by configurations.creating { isTransitive = false }
dependencies { simulatedAndroid("org.robolectric:android-all-instrumented:14-robolectric-10818077-i7") }
val copySimulatedAndroid by tasks.registering(Sync::class) { from(simulatedAndroid); into(layout.buildDirectory.dir("robolectric")) }

// Les tests chargent le cœur AutoMix compilé pour l'ordinateur. Sans CMake ni compilateur, ceux qui en dépendent sont sautés.
val hostCore = layout.buildDirectory.dir("automix-host")
val buildHostCore by tasks.registering {
    val source = file("src/main/cpp"); val out = hostCore.get().asFile
    inputs.dir(source); inputs.dir(rootDir.resolve("../automix/core")); outputs.dir(out)
    doLast {
        fun run(vararg command: String) = runCatching { ProcessBuilder(*command).redirectErrorStream(true).redirectOutput(out.resolve("journal.txt")).start().waitFor() == 0 }.getOrDefault(false)
        out.mkdirs()
        val ok = run("cmake", "-S", source.path, "-B", out.path, "-DCMAKE_BUILD_TYPE=Release") && run("cmake", "--build", out.path, "-j", "4")
        // Sur GitHub, ces tests ne doivent jamais être sautés en silence.
        if (!ok) { if (System.getenv("CI") != null) error("Cœur AutoMix : compilation impossible\n" + out.resolve("journal.txt").readText()) else logger.warn("Cœur AutoMix non compilé pour l'ordinateur : ses tests seront sautés.") }
    }
}
tasks.withType<Test>().configureEach {
    dependsOn(buildHostCore, copySimulatedAndroid)
    systemProperty("robolectric.offline", "true")
    systemProperty("robolectric.dependency.dir", layout.buildDirectory.dir("robolectric").get().asFile.path)
    systemProperty("sona.automix.lib", hostCore.get().file(System.mapLibraryName("sona_automix")).asFile.path)
    systemProperty("sona.automix.vectors", rootDir.resolve("../automix/tests/vectors").path)
    maxHeapSize = "2g"
    maxParallelForks = 2
    forkEvery = 1 // une bibliothèque native ne se charge qu'une fois par processus
}
