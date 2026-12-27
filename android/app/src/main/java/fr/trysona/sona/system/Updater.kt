package fr.trysona.sona.system

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.widget.Toast
import fr.trysona.sona.BuildConfig
import fr.trysona.sona.net.Api
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import okhttp3.Request
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/** `version.json`, publié par `.github/workflows/android.yml` à côté de l'APK. */
@Serializable
data class Release(val versionCode: Int, val versionName: String, val sha256: String)

sealed interface UpdateState {
    data object Idle : UpdateState
    data object Checking : UpdateState
    data object UpToDate : UpdateState
    /** Plus récent que l'appli, pas encore téléchargé (données mobiles : on demande d'abord). */
    data class Available(val release: Release) : UpdateState
    data class Downloading(val versionName: String, val percent: Int) : UpdateState
    /** APK téléchargé et vérifié, prêt à être installé. */
    data class Ready(val release: Release) : UpdateState
    data class Failed(val message: String) : UpdateState
}

/**
 * Mises à jour sans passer par le Play Store, comme sur la TV (`tv/…/Updater.kt`) : l'appli regarde la version
 * « android » sur GitHub, télécharge l'APK plus récent en Wi-Fi et le confie à l'installateur d'Android, qui
 * refuse tout fichier signé par une autre clé.
 *
 * Android 12 et plus, une fois Sona autorisée à installer : la mise à jour se pose toute seule quand on a quitté
 * l'appli et que rien ne joue. Sinon, une fenêtre propose de l'installer.
 */
object Updater {
    private const val FEED = "https://github.com/trysona/sona/releases/download/android/"
    private const val EVERY = 6 * 60 * 60 * 1000L

    val state = MutableStateFlow<UpdateState>(UpdateState.Idle)

    /** Version refusée par « Plus tard » : on ne la repropose pas avant la prochaine ouverture. */
    val postponed = MutableStateFlow("")

    /** La version à proposer à l'écran, sauf si elle va s'installer toute seule en quittant l'appli. */
    fun offer(state: UpdateState, postponed: String): Release? = when (state) {
        is UpdateState.Ready -> state.release.takeIf { !installsSilently() }
        is UpdateState.Available -> state.release
        else -> null
    }?.takeIf { it.versionName != postponed }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Mutex()
    private lateinit var app: Context
    private var whenLeft: Job? = null
    private var checkedAt = 0L

    /** L'écran de Sona est affiché : le système n'accepte d'ouvrir sa demande de confirmation qu'à ce moment. */
    @Volatile var foreground = false
        private set

    fun onShown(context: Context) {
        app = context.applicationContext
        foreground = true
        whenLeft?.cancel()
        // La version d'essai n'est pas publiée : la mise à jour officielle est une autre appli.
        if (!BuildConfig.TRIAL && System.currentTimeMillis() - checkedAt > EVERY) checkNow()
    }

    /** On a quitté Sona : si rien ne joue et que le système le permet, on installe sans déranger. */
    fun onHidden() {
        foreground = false
        whenLeft?.cancel()
        whenLeft = scope.launch {
            // Un détour (mails, partage, connexion Google) ne doit pas fermer l'appli : on attend un peu.
            delay(60_000)
            val playing = withContext(Dispatchers.Main) { PlayerManager.player.playWhenReady }
            if (state.value is UpdateState.Ready && installsSilently() && !playing) commit()
        }
    }

    fun checkNow() { scope.launch { check() } }

    private fun canInstall() = app.packageManager.canRequestPackageInstalls()
    fun installsSilently() = Build.VERSION.SDK_INT >= 31 && canInstall()

    /** Bouton « Installer » : télécharge si besoin, et ouvre d'abord le réglage qui autorise Sona à installer. */
    fun install() {
        if (!canInstall()) {
            say("Autorise Sona à installer des applications, puis reviens et touche « Installer ».")
            runCatching {
                app.startActivity(
                    Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${app.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                )
            }
            return
        }
        scope.launch {
            if (state.value !is UpdateState.Ready) check(evenOnMobile = true)
            if (state.value is UpdateState.Ready) commit()
        }
    }

    private fun apk() = File(File(app.cacheDir, "maj"), "Sona-android.apk")

    private suspend fun check(evenOnMobile: Boolean = false) = lock.withLock {
        val before = state.value
        if (before !is UpdateState.Ready) state.value = UpdateState.Checking
        try {
            val release = Api.quick.newCall(Request.Builder().url(FEED + "version.json").build()).execute().use { r ->
                if (!r.isSuccessful) throw IOException("HTTP ${r.code}")
                Api.json.decodeFromString<Release>(r.body.string())
            }
            checkedAt = System.currentTimeMillis()
            if (release.versionCode <= installedCode()) {
                apk().delete()
                state.value = UpdateState.UpToDate
                return@withLock
            }
            val file = apk()
            if (!file.exists() || sha256(file) != release.sha256.lowercase()) {
                val metered = app.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered
                if (metered && !evenOnMobile) { state.value = UpdateState.Available(release); return@withLock }
                download(release, file)
            }
            val info = app.packageManager.getPackageArchiveInfo(file.path, 0)
            if (info == null || info.packageName != app.packageName || code(info) <= installedCode()) {
                file.delete()
                throw IOException("APK refusé")
            }
            state.value = UpdateState.Ready(release)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            // Hors ligne, ou aucune version publiée : on garde une mise à jour déjà prête.
            state.value = (before as? UpdateState.Ready)?.takeIf { apk().exists() } ?: UpdateState.Failed("Impossible de vérifier pour l'instant.")
        }
    }

    private fun download(release: Release, file: File) {
        state.value = UpdateState.Downloading(release.versionName, 0)
        file.parentFile?.mkdirs()
        val part = File(file.path + ".part")
        Api.http.newCall(Request.Builder().url(FEED + "Sona-android.apk").build()).execute().use { r ->
            if (!r.isSuccessful) throw IOException("HTTP ${r.code}")
            val total = r.body.contentLength()
            part.outputStream().use { out ->
                val buffer = ByteArray(64 * 1024)
                var done = 0L
                val input = r.body.byteStream()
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
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                session.commit(PendingIntent.getBroadcast(app, id, Intent(app, UpdateReceiver::class.java), flags).intentSender)
            }
        } catch (e: Exception) {
            say("L'installation n'a pas pu démarrer.")
        }
    }

    private fun say(text: String) { scope.launch(Dispatchers.Main) { Toast.makeText(app, text, Toast.LENGTH_LONG).show() } }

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
                // Le système veut une confirmation : on l'ouvre si Sona est à l'écran, sinon la mise à jour reste proposée.
                val confirm = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                if (Updater.foreground) runCatching { context.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            }
            PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> Unit
            else -> Toast.makeText(context, "La mise à jour n'a pas pu s'installer.", Toast.LENGTH_LONG).show()
        }
    }
}
