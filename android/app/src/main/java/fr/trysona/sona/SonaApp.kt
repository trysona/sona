package fr.trysona.sona

import android.app.Application
import coil3.ImageLoader
import kotlinx.coroutines.launch
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.disk.DiskCache
import coil3.disk.directory
import coil3.memory.MemoryCache
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import fr.trysona.sona.auth.AuthManager
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.partiesActive
import fr.trysona.sona.player.PlayerManager

class SonaApp : Application(), SingletonImageLoader.Factory {
    override fun onCreate() {
        super.onCreate()
        AuthManager.init(this)
        PlayerManager.init(this)
        fr.trysona.sona.player.Pins.init()
        fr.trysona.sona.player.HomeStore.init(this)
        fr.trysona.sona.player.DiscoverStore.init(this)
        fr.trysona.sona.system.WidgetFeed.init(this)
        fr.trysona.sona.system.Notifs.schedule(this)
        fr.trysona.sona.system.WakeAlarm.schedule(this)
        // Sessions d'écoute ensemble lancées par des amis : notification (tant que l'appli tourne), comme sur iOS.
        val seen = mutableSetOf<String>()
        kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.SupervisorJob() + kotlinx.coroutines.Dispatchers.IO).launch {
            while (true) {
                kotlinx.coroutines.delay(120_000)
                if (!fr.trysona.sona.system.Notifs.friends || !fr.trysona.sona.net.Prefs.hasCredentials) continue
                runCatching { with(fr.trysona.sona.net.SonaApi) { partiesActive() } }.getOrNull()?.filter { !it.joined }?.forEach { p ->
                    if (seen.add(p.code)) fr.trysona.sona.system.Notifs.post(this@SonaApp, 100 + seen.size, "Écoute ensemble", "${p.hostName ?: "Un ami"} a lancé une session", "encre://party?code=${p.code}")
                }
            }
        }
        fr.trysona.sona.system.CarMode.register(this)
        fr.trysona.sona.player.Karaoke.start()
        fr.trysona.sona.player.DownloadManager.init(this)
    }

    /** Pochettes et photos rechargées sans cesse en défilant : cache mémoire + disque généreux. */
    override fun newImageLoader(context: PlatformContext): ImageLoader =
        ImageLoader.Builder(context)
            .components { add(OkHttpNetworkFetcherFactory(callFactory = { Api.http })) }
            .memoryCache { MemoryCache.Builder().maxSizePercent(context, 0.25).build() }
            .diskCache { DiskCache.Builder().directory(cacheDir.resolve("covers")).maxSizeBytes(300L * 1024 * 1024).build() }
            .build()
}
