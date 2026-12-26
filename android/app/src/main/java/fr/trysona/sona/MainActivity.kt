package fr.trysona.sona

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import fr.trysona.sona.auth.AuthManager
import fr.trysona.sona.auth.AuthState
import fr.trysona.sona.auth.SupabaseAuth
import fr.trysona.sona.net.mixes
import fr.trysona.sona.ui.AppGate
import fr.trysona.sona.ui.LocalLaunchCovered
import fr.trysona.sona.ui.SonaTheme
import fr.trysona.sona.ui.SplashScreen
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Appli sombre quel que soit le thème du téléphone : icônes de barres toujours claires.
        enableEdgeToEdge(statusBarStyle = androidx.activity.SystemBarStyle.dark(android.graphics.Color.TRANSPARENT), navigationBarStyle = androidx.activity.SystemBarStyle.dark(android.graphics.Color.TRANSPARENT))
        AuthManager.init(applicationContext)
        fr.trysona.sona.connect.ConnectManager.start(applicationContext)
        handle(intent)
        // Lie la session média : démarre le service (notification, écran verrouillé).
        androidx.media3.session.MediaController.Builder(this, androidx.media3.session.SessionToken(this, android.content.ComponentName(this, fr.trysona.sona.player.PlaybackService::class.java))).buildAsync()
        if (android.os.Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 1)
        // Au retour dans l'appli : un accès accordé (ou révoqué) entre-temps est pris en compte.
        lifecycleScope.launch { repeatOnLifecycle(Lifecycle.State.STARTED) { AuthManager.refresh() } }
        setContent {
            SonaTheme {
                var showSplash by androidx.compose.runtime.remember { mutableStateOf(true) }
                var leaving by androidx.compose.runtime.remember { mutableStateOf(false) }
                LaunchedEffect(Unit) {
                    // Au moins le temps de l'animation, puis dès que le compte est vérifié (6 s au plus).
                    val started = System.currentTimeMillis()
                    delay(fr.trysona.sona.ui.INTRO_MILLIS)
                    while (AuthManager.state.value == AuthState.Checking && System.currentTimeMillis() - started < 6000) delay(150)
                    leaving = true; delay(fr.trysona.sona.ui.EXIT_MILLIS + 50); showSplash = false
                }
                Box(Modifier.fillMaxSize()) {
                    CompositionLocalProvider(LocalLaunchCovered provides (showSplash && !leaving)) { AppGate() }
                    if (showSplash) SplashScreen(leaving)
                }
            }
        }
    }

    override fun onStart() { super.onStart(); fr.trysona.sona.connect.ConnectManager.foreground = true; fr.trysona.sona.player.Pins.sync(); fr.trysona.sona.system.Updater.onShown(this); lifecycleScope.launch { fr.trysona.sona.player.DownloadManager.smartRun() } }
    override fun onResume() { super.onResume(); lifecycleScope.launch { AuthManager.cancelAbandoned() } }
    override fun onStop() { super.onStop(); fr.trysona.sona.connect.ConnectManager.foreground = false; fr.trysona.sona.system.Updater.onHidden() }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent?) {
        if (intent?.getBooleanExtra("wake", false) == true) lifecycleScope.launch { runCatching { fr.trysona.sona.player.PlayerManager.startWake(fr.trysona.sona.net.SonaApi.let { api -> with(api) { mixes().firstOrNull()?.tracks.orEmpty() } }) } }
        val data = intent?.data ?: return
        if (data.scheme == "sona" && data.host == "auth" && !SupabaseAuth.onCallback(data)) lifecycleScope.launch { AuthManager.resumeOAuth(data) }
        fr.trysona.sona.system.DeepLinks.handle(data)
    }
}
