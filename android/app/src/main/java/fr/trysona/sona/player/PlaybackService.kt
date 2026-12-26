package fr.trysona.sona.player

import android.content.Intent
import android.os.Bundle
import androidx.annotation.OptIn
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.CommandButton
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import fr.trysona.sona.net.Prefs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

/** Service média : notification de lecture, écran verrouillé (avec le cœur, à droite), boutons Bluetooth/casque, Android Auto. */
@OptIn(UnstableApi::class)
class PlaybackService : MediaSessionService() {
    private var session: MediaSession? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    override fun onCreate() {
        super.onCreate()
        val made = MediaSession.Builder(this, PlayerManager.player).setCallback(Commands).setMediaButtonPreferences(listOf(heart(false))).build()
        session = made
        if (Prefs.hasCredentials) Likes.refresh()
        scope.launch {
            combine(PlayerManager.state, Likes.ids) { s, ids -> s.current?.id?.let { it in ids } == true }
                .distinctUntilChanged().collect { made.setMediaButtonPreferences(listOf(heart(it))) }
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = session

    override fun onTaskRemoved(rootIntent: Intent?) {
        // Appli fermée depuis les récentes : on s'arrête si rien ne joue.
        val p: Player = PlayerManager.player
        if (!p.playWhenReady || p.mediaItemCount == 0) stopSelf()
    }

    override fun onDestroy() {
        scope.cancel()
        session?.release(); session = null
        super.onDestroy()
    }

    private object Commands : MediaSession.Callback {
        override fun onConnect(session: MediaSession, controller: MediaSession.ControllerInfo): MediaSession.ConnectionResult =
            MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                .setAvailableSessionCommands(MediaSession.ConnectionResult.DEFAULT_SESSION_COMMANDS.buildUpon().add(LIKE).build()).build()

        override fun onCustomCommand(session: MediaSession, controller: MediaSession.ControllerInfo, command: SessionCommand, args: Bundle): ListenableFuture<SessionResult> {
            val track = PlayerManager.state.value.current
            if (command != LIKE || track == null) return Futures.immediateFuture(SessionResult(androidx.media3.session.SessionError.ERROR_NOT_SUPPORTED))
            Likes.toggle(track)
            return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
        }
    }

    companion object {
        private val LIKE = SessionCommand("fr.trysona.sona.LIKE", Bundle.EMPTY)

        /** Le cœur du titre en cours, après « suivant ». */
        internal fun heart(liked: Boolean): CommandButton =
            CommandButton.Builder(if (liked) CommandButton.ICON_HEART_FILLED else CommandButton.ICON_HEART_UNFILLED)
                .setDisplayName(if (liked) "Retirer des favoris" else "Ajouter aux favoris")
                .setSessionCommand(LIKE).setSlots(CommandButton.SLOT_FORWARD_SECONDARY, CommandButton.SLOT_OVERFLOW).build()
    }
}
