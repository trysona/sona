package fr.trysona.sona

import android.app.Application
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.disk.DiskCache
import coil3.disk.directory
import coil3.memory.MemoryCache
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import fr.trysona.sona.auth.AuthManager
import fr.trysona.sona.net.Api
import fr.trysona.sona.player.PlayerManager

class SonaApp : Application(), SingletonImageLoader.Factory {
    override fun onCreate() {
        super.onCreate()
        AuthManager.init(this)
        PlayerManager.init(this)
        fr.trysona.sona.system.Notifs.schedule(this)
        fr.trysona.sona.system.WakeAlarm.schedule(this)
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
