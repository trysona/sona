package fr.trysona.sona.system

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.bluetooth.BluetoothDevice
import android.net.Uri
import androidx.core.content.ContextCompat
import fr.trysona.sona.net.Prefs
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * Liens `encre://…` (notifications, widget, raccourcis de l'écran d'accueil, retour de Last.fm), comme `RootTabView.open(_:)` d'iOS :
 * recap, album, party, car, search, exclusives, shazam, devices, share, player.
 */
object DeepLinks {
    val pending = MutableStateFlow<Uri?>(null)
    /** Retour de « Se connecter avec Last.fm » (`encre://lastfm?token=…`) : attendu par l'écran de connexion. */
    var lastfm: ((Uri) -> Unit)? = null

    fun handle(uri: Uri) {
        if (uri.scheme != "encre") return
        if (uri.host == "lastfm") { lastfm?.invoke(uri); return }
        pending.value = uri
    }
}

/** Mode voiture : la musique repart quand le téléphone se connecte au Bluetooth de la voiture (appli déjà lancée, comme sur iOS). */
object CarMode {
    var deviceName: String
        get() = Prefs.getString("car.device", "")
        set(v) = Prefs.putString("car.device", v)

    fun register(context: Context) {
        val receiver = object : BroadcastReceiver() {
            @android.annotation.SuppressLint("MissingPermission")
            override fun onReceive(c: Context, intent: Intent) {
                val device = if (android.os.Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE, BluetoothDevice::class.java)
                else @Suppress("DEPRECATION") intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE)
                val name = runCatching { device?.name }.getOrNull() ?: return
                if (deviceName.isNotEmpty() && name == deviceName) DeepLinks.handle(Uri.parse("encre://car?play=1"))
            }
        }
        ContextCompat.registerReceiver(context, receiver, IntentFilter(BluetoothDevice.ACTION_ACL_CONNECTED), ContextCompat.RECEIVER_EXPORTED)
    }
}
