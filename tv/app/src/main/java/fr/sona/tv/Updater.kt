package fr.sona.tv

import android.app.Application
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Build
import android.provider.Settings as AndroidSettings
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

/** `version.json`, publié par `.github/workflows/tv.yml` à côté de l'APK. */
@Serializable
data class Release(val versionCode: Int, val versionName: String, val sha256: String)

sealed interface UpdateState {
    data object Idle : UpdateState
    data object Checking : UpdateState
    data object UpToDate : UpdateState
    data class Downloading(val versionName: String, val percent: Int) : UpdateState

    /** APK téléchargé et vérifié, prêt à être installé. */
    data class Ready(val versionName: String) : UpdateState
    data class Failed(val message: String) : UpdateState
}

/**
 * Mises à jour sans passer par le Play Store : la TV regarde la version « tv » sur GitHub, télécharge l'APK
 * plus récent et le confie à l'installateur d'Android.
 *
 * Android 12 et plus : une application qui se met à jour elle-même peut le faire sans rien demander ; on
 * l'installe quand on a quitté Sona et que rien ne joue. Avant Android 12, le système demande une
 * confirmation : une carte « Installer » le propose sur l'accueil.
 */
object Updater {
    /** Adresse fixe, sur GitHub : le réglage « Serveur Sona » ne la change pas. */
    var feed = "https://github.com/trysona/sona/releases/download/tv/version.json"

    val state = MutableStateFlow<UpdateState>(UpdateState.Idle)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Mutex()
    private val client = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .build()
    private lateinit var app: Application
    private var loop: Job? = null
    private var whenLeft: Job? = null

    /** L'écran de Sona est affiché : le système n'accepte d'ouvrir sa demande de confirmation qu'à ce moment. */
    @Volatile
    var foreground = false
        private set

    fun start(application: Application) {
        if (loop != null) return
        app = application
        loop = scope.launch {
            while (isActive) {
                check()
                delay(6 * 60 * 60 * 1000L)
            }
        }
    }

    fun checkNow() {
        scope.launch { check() }
    }

    fun onShown() {
        foreground = true
        whenLeft?.cancel()
    }

    /** On a quitté Sona : si rien ne joue et que le système le permet, on installe sans déranger. */
    fun onHidden() {
        foreground = false
        whenLeft?.cancel()
        whenLeft = scope.launch {
            // Un détour (dictée vocale, menu de la TV) ne doit pas fermer l'application : on attend un peu.
            delay(20_000)
            if (state.value is UpdateState.Ready && canInstallSilently() && !Hub.playing.value) commit()
        }
    }

    private fun canInstall() = Build.VERSION.SDK_INT < 26 || app.packageManager.canRequestPackageInstalls()

    private fun canInstallSilently() = Build.VERSION.SDK_INT >= 31 && canInstall()

    /** Bouton « Installer » : au besoin, ouvre d'abord le réglage qui autorise Sona à installer. */
    fun install() {
        if (state.value !is UpdateState.Ready) return
        if (!canInstall()) {
            Hub.message.value = "Autorise Sona à installer des applications, puis reviens et appuie sur Installer."
            val own = Intent(AndroidSettings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${app.packageName}"))
            val opened = runCatching { app.startActivity(own.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess ||
                runCatching {
                    app.startActivity(Intent(AndroidSettings.ACTION_SECURITY_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }.isSuccess
            if (!opened) Hub.message.value = "Autorise Sona dans les réglages de la TV (sources inconnues), puis réessaie."
            return
        }
        scope.launch { commit() }
    }

    private fun apk() = File(File(app.cacheDir, "maj"), "Sona-TV.apk")

    private suspend fun check() = lock.withLock {
        val ready = state.value as? UpdateState.Ready
        if (ready == null) state.value = UpdateState.Checking
        try {
            val release = client.newCall(Request.Builder().url(feed).build()).execute().use { r ->
                if (!r.isSuccessful) throw IOException("HTTP ${r.code}")
                SonaJson.decodeFromString<Release>(r.body!!.string())
            }
            if (release.versionCode <= installedCode()) {
                apk().delete()
                state.value = UpdateState.UpToDate
                return@withLock
            }
            val file = apk()
            if (!file.exists() || sha256(file) != release.sha256.lowercase()) download(release, file)
            val info = app.packageManager.getPackageArchiveInfo(file.path, 0)
            if (info == null || info.packageName != app.packageName || code(info) <= installedCode()) {
                file.delete()
                throw IOException("APK refusé")
            }
            state.value = UpdateState.Ready(release.versionName)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            // Hors ligne, ou aucune version publiée : on garde une mise à jour déjà prête.
            state.value = ready?.takeIf { apk().exists() } ?: UpdateState.Failed("Impossible de vérifier pour l'instant.")
        }
    }

    private fun download(release: Release, file: File) {
        state.value = UpdateState.Downloading(release.versionName, 0)
        file.parentFile?.mkdirs()
        val part = File(file.path + ".part")
        val url = feed.substringBeforeLast('/') + "/Sona-TV.apk"
        client.newCall(Request.Builder().url(url).build()).execute().use { r ->
            if (!r.isSuccessful) throw IOException("HTTP ${r.code}")
            val body = r.body!!
            val total = body.contentLength()
            part.outputStream().use { out ->
                val buffer = ByteArray(64 * 1024)
                var done = 0L
                val input = body.byteStream()
                while (true) {
                    val n = input.read(buffer)
                    if (n < 0) break
                    out.write(buffer, 0, n)
                    done += n
                    if (total > 0) state.value = UpdateState.Downloading(release.versionName, (done * 100 / total).toInt())
                }
            }
        }
        if (sha256(part) != release.sha256.lowercase()) {
            part.delete()
            throw IOException("Fichier incomplet ou modifié")
        }
        file.delete()
        if (!part.renameTo(file)) throw IOException("Écriture impossible")
    }

    /** Confie l'APK à l'installateur. La réponse arrive dans [UpdateReceiver]. */
    private suspend fun commit() = lock.withLock {
        val file = apk()
        if (!file.exists()) return@withLock
        try {
            val installer = app.packageManager.packageInstaller
            installer.mySessions.forEach { runCatching { installer.abandonSession(it.sessionId) } }
            val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
            params.setAppPackageName(app.packageName)
            if (Build.VERSION.SDK_INT >= 31) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            val id = installer.createSession(params)
            installer.openSession(id).use { session ->
                session.openWrite("sona.apk", 0, file.length()).use { out ->
                    file.inputStream().use { it.copyTo(out) }
                    session.fsync(out)
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                    if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                val answer = PendingIntent.getBroadcast(app, id, Intent(app, UpdateReceiver::class.java), flags)
                session.commit(answer.intentSender)
            }
        } catch (e: Exception) {
            Hub.message.value = "L'installation n'a pas pu démarrer."
        }
    }

    private fun installedCode() = code(app.packageManager.getPackageInfo(app.packageName, 0))

    @Suppress("DEPRECATION")
    private fun code(info: PackageInfo): Long = if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                digest.update(buffer, 0, n)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }
}

/** Réponse de l'installateur d'Android. */
class UpdateReceiver : BroadcastReceiver() {
    @Suppress("DEPRECATION")
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                // Le système veut une confirmation : on l'ouvre si Sona est à l'écran, sinon la carte « Installer » reste.
                val confirm = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                if (Updater.foreground) runCatching { context.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            }
            PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> Unit
            else -> Hub.message.value = "La mise à jour n'a pas pu s'installer."
        }
    }
}
