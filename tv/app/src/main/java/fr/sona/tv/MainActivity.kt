package fr.sona.tv

import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalView

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Hub.ensureService()
        Updater.start(application)
        setContent {
            SonaTheme {
                KeepScreenOn()
                Root()
            }
        }
    }

    override fun onStart() {
        super.onStart()
        Updater.onShown()
    }

    override fun onStop() {
        super.onStop()
        Updater.onHidden()
    }

    /** Touches média de la télécommande (lecture/pause, suivant, précédent, avance/retour rapide), où que l'on soit dans l'app. */
    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
        if (Hub.mediaKey(keyCode)) true else super.onKeyDown(keyCode, event)
}

/** Pas d'économiseur d'écran pendant la lecture (si le réglage est activé) : les paroles restent à l'écran. */
@Composable
private fun KeepScreenOn() {
    val playing by Hub.playing.collectAsState()
    val keep by Hub.keepScreenOn.collectAsState()
    val view = LocalView.current
    DisposableEffect(playing && keep) {
        view.keepScreenOn = playing && keep
        onDispose { view.keepScreenOn = false }
    }
}
