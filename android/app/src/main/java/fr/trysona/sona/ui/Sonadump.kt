package fr.trysona.sona.ui

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.provider.Settings
import android.view.accessibility.AccessibilityManager
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.VolumeOff
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.NightsStay
import androidx.compose.material.icons.filled.Place
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.FileProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import coil3.compose.AsyncImage
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.Recap
import fr.trysona.sona.net.SdClip
import fr.trysona.sona.net.SdScreen
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Sonadump
import fr.trysona.sona.net.SonadumpInfo
import fr.trysona.sona.net.preview
import fr.trysona.sona.net.sdClip
import fr.trysona.sona.net.sdClips
import fr.trysona.sona.net.sdScreens
import fr.trysona.sona.net.sosieHello
import fr.trysona.sona.net.updateSosie
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.io.File
import java.text.NumberFormat
import java.util.Locale
import kotlin.math.ceil
import kotlin.math.pow
import kotlin.math.roundToInt

// Sonadump : le récap de l'année en story, noir, blanc, gris. Mêmes écrans que `SonadumpView.swift`.

private val SdWhite = Color(0xFFF5F5F7)
private val Silver = Color(0xFFD2D1D8)
private val Light = Color(0xFFABABB2)
private val Grey = Color(0xFF8E8E93)
private val Dark = Color(0xFF48484D)
private val Ink = Color(0xFF111111)

private const val TAGLINE = "Ton année musicale, sans filtre."
private const val PAGE_SECONDS = 6.5f

private val months = listOf("janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre")

private fun number(v: Int) = NumberFormat.getIntegerInstance(Locale.FRANCE).format(v)
private fun span(m: Int) = if (m < 60) "$m min" else if (m % 60 == 0) "${m / 60} h" else "${m / 60} h %02d".format(m % 60)
private fun plural(n: Int, word: String) = "${number(n)} $word${if (n > 1) "s" else ""}"
private fun day(iso: String?): String {
    val p = (iso ?: "").split("-").mapNotNull { it.toIntOrNull() }
    return if (p.size == 3 && p[1] in 1..12) "${if (p[2] == 1) "1er" else "${p[2]}"} ${months[p[1] - 1]}" else ""
}

/** Montées de 0,5 s (première) à 1,3 s (dernière). */
private fun climb(i: Int, count: Int) = if (count > 1) 0.5f + 0.8f * i / (count - 1) else 1.3f

private fun animationsOff(context: Context) =
    Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f

/** Lecteur à part : la file d'écoute est mise en pause, puis reprise à la fermeture. */
private class Soundtrack(context: Context, recap: Recap) {
    var current by mutableStateOf<SdClip?>(null)
        private set
    var muted by mutableStateOf(Prefs.getBool("sona.sdMute", false))
        private set

    private val clips = sdClips(recap)
    private val topArtist = recap.topArtists.firstOrNull()?.name ?: ""
    private var wanted: SdClip? = null
    private var held = false
    private val player = ExoPlayer.Builder(context)
        .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
        .build().apply { repeatMode = Player.REPEAT_MODE_ONE }
    private var resumeMain = false
    private var handedOver = false

    suspend fun show(screen: SdScreen) {
        if (handedOver) return
        val clip = sdClip(clips, screen, topArtist) ?: return
        if (clip == wanted) return
        // Extrait introuvable ou route absente du serveur : l'écran reste muet.
        val url = try { SonaApi.preview(clip) } catch (e: CancellationException) { throw e } catch (e: Exception) { null }
        wanted = clip
        silence()
        if (url == null || handedOver) return
        // Ta musique n'est coupée que si un extrait démarre vraiment.
        if (PlayerManager.player.isPlaying) { resumeMain = true; PlayerManager.player.pause() }
        player.setMediaItem(MediaItem.fromUri(url))
        player.prepare()
        current = clip
        apply()
    }

    fun toggleMute() { muted = !muted; Prefs.putBool("sona.sdMute", muted); apply() }

    /** Appui long, ou appli en arrière-plan. */
    fun hold(value: Boolean) { held = value; apply() }

    /** La file d'écoute reprend la main : la bande-son se tait. */
    fun handOver() { handedOver = true; resumeMain = false; silence() }

    fun close() {
        player.release()
        if (resumeMain) PlayerManager.player.play()
    }

    private fun silence() { player.stop(); player.clearMediaItems(); current = null }

    private fun apply() {
        player.volume = if (muted) 0f else 1f
        player.playWhenReady = !held && current != null
    }
}

/** La carte d'entrée, en haut des Stats. */
@Composable
fun SonadumpEntry(info: SonadumpInfo, open: () -> Unit) {
    Column(
        Modifier.padding(horizontal = 20.dp, vertical = 8.dp).fillMaxWidth()
            .hardShadow(Color.Black, Silver, 18).clip(RoundedCornerShape(18.dp))
            .clickable(onClickLabel = "Ouvrir ${info.name}, ton récap de l'année", onClick = open).padding(18.dp),
    ) {
        Text("SONADUMP", style = title(34), color = Color.White)
        Text("$TAGLINE Découvrir →", style = Typo.rowSubtitle, color = Silver)
    }
}

/** Toucher à droite : écran suivant ; à gauche : précédent ; appui long : pause. */
@Composable
fun SonadumpStory(recap: Recap, sd: Sonadump, close: () -> Unit) {
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val context = LocalContext.current
        val screens = remember { sdScreens(recap, sd) }
        var page by remember { mutableIntStateOf(0) }
        var progress by remember { mutableFloatStateOf(0f) }
        var pressed by remember { mutableStateOf(false) }
        var background by remember { mutableStateOf(false) }
        // Lecteur d'écran : pas de défilement automatique.
        val talkBack = remember { context.getSystemService(AccessibilityManager::class.java).isTouchExplorationEnabled }
        val soundtrack = remember { Soundtrack(context.applicationContext, recap) }
        val screen = screens[page.coerceIn(0, screens.lastIndex)]

        fun go(delta: Int) {
            val target = page + delta
            if (target >= screens.size) close() else { progress = 0f; page = target.coerceAtLeast(0) }
        }

        DisposableEffect(Unit) { onDispose { soundtrack.close() } }
        LifecycleEventEffect(Lifecycle.Event.ON_STOP) { background = true }
        LifecycleEventEffect(Lifecycle.Event.ON_START) { background = false }
        LaunchedEffect(pressed, background) { soundtrack.hold(pressed || background) }
        LaunchedEffect(screen) { soundtrack.show(screen) }
        LaunchedEffect(page) {
            // La dernière page (partage) reste affichée.
            if (page >= screens.lastIndex) { progress = 1f; return@LaunchedEffect }
            if (talkBack) return@LaunchedEffect
            var seconds = PAGE_SECONDS
            if (screen == SdScreen.Minutes && !animationsOff(context)) {
                val n = sd.minutesLadder.size
                seconds = (0 until n).fold(2.5f) { total, i -> total + climb(i, n) + 0.8f }
            }
            while (progress < 1f) {
                delay(50)
                if (!pressed && !background) progress += 0.05f / seconds
            }
            go(1)
        }

        Box(
            Modifier.fillMaxSize().background(Color.Black)
                .pointerInput(Unit) {
                    detectTapGestures(
                        onPress = {
                            if (withTimeoutOrNull(250) { tryAwaitRelease() } == null) {
                                pressed = true
                                tryAwaitRelease()
                                pressed = false
                            }
                        },
                        onLongPress = {},
                        onTap = { go(if (it.x < size.width * 0.3f) -1 else 1) },
                    )
                }
                .semantics {
                    customActions = listOf(
                        CustomAccessibilityAction("Écran suivant") { go(1); true },
                        CustomAccessibilityAction("Écran précédent") { go(-1); true },
                    )
                },
        ) {
            AnimatedContent(
                screen, Modifier.fillMaxSize().systemBarsPadding().padding(top = 72.dp), label = "sonadump",
                transitionSpec = { (fadeIn(tween(450)) + scaleIn(tween(450), 1.05f)) togetherWith fadeOut(tween(300)) using SizeTransform(clip = false) },
            ) { shown ->
                BoxWithConstraints(Modifier.fillMaxSize().padding(horizontal = 28.dp)) {
                    val height = maxHeight
                    when (shown) {
                        SdScreen.Minutes -> Ladder(sd)
                        SdScreen.Share -> ShareScreen(recap, sd)
                        else -> Column(
                            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = height).padding(bottom = 24.dp),
                            Arrangement.spacedBy(18.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
                        ) { Content(shown, recap, sd, soundtrack::handOver) { go(1) } }
                    }
                }
            }
            Column(Modifier.systemBarsPadding().padding(horizontal = 14.dp, vertical = 8.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    screens.indices.forEach { i ->
                        val filled = if (i < page) 1f else if (i == page) progress.coerceIn(0f, 1f) else 0f
                        Box(Modifier.weight(1f).height(3.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.25f))) {
                            Box(Modifier.fillMaxWidth(filled).height(3.dp).background(Color.White))
                        }
                    }
                }
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text("Sona · ${recap.label}", Modifier.weight(1f), style = Typo.caption, color = Color.White.copy(alpha = 0.8f), maxLines = 1)
                    soundtrack.current?.let { clip ->
                        val action = if (soundtrack.muted) "Remettre le son" else "Couper le son, ${clip.title} de ${clip.artist}"
                        Row(
                            Modifier.widthIn(max = 180.dp).heightIn(min = 48.dp)
                                .clickable { soundtrack.toggleMute() }
                                .semantics(mergeDescendants = true) { contentDescription = action }.padding(horizontal = 10.dp),
                            Arrangement.spacedBy(6.dp), Alignment.CenterVertically,
                        ) {
                            Icon(if (soundtrack.muted) Icons.AutoMirrored.Filled.VolumeOff else Icons.AutoMirrored.Filled.VolumeUp, null, Modifier.size(18.dp), Color.White)
                            Text(clip.title, style = Typo.caption, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    IconButton(close) { Icon(Icons.Filled.Close, "Fermer le récap", tint = Color.White) }
                }
            }
        }
    }
}

// MARK: - Briques

private fun title(size: Int) = TextStyle(fontFamily = DisplayFamily, fontWeight = FontWeight.Bold, fontSize = size.sp, lineHeight = (size * 1.08f).sp)

private val mono = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 11.sp)

/** Ombre franche (aucun flou). */
private fun Modifier.hardShadow(fill: Color = SdWhite, shadow: Color = Silver, corner: Int = 14) = drawBehind {
    val radius = CornerRadius(corner.dp.toPx())
    drawRoundRect(shadow, Offset(4.dp.toPx(), 4.dp.toPx()), size, radius)
    drawRoundRect(fill, Offset.Zero, size, radius)
}

@Composable
private fun Big(text: String, size: Int = 44, color: Color = SdWhite) =
    Text(text.uppercase(), style = title(size), color = color, textAlign = TextAlign.Center, maxLines = 5)

@Composable
private fun Lead(text: String) = Text(text, style = title(20), color = SdWhite, textAlign = TextAlign.Center)

@Composable
private fun Note(text: String) = Text(text, style = Typo.rowSubtitle, color = Light, textAlign = TextAlign.Center)

@Composable
private fun Label(text: String) = Text(text.uppercase(), style = mono.copy(fontSize = 13.sp, letterSpacing = 1.5.sp), color = Light, textAlign = TextAlign.Center)

@Composable
private fun Sticker(text: String, tilt: Float = -3f) =
    Text(text.uppercase(), Modifier.rotate(tilt).hardShadow(Silver, Light).padding(horizontal = 14.dp, vertical = 8.dp), style = title(15), color = Color.Black)

@Composable
private fun Chip(text: String, size: Int = 16) =
    Text(text, Modifier.hardShadow().padding(horizontal = 14.dp, vertical = 10.dp), style = title(size), color = Color.Black, textAlign = TextAlign.Center)

@Composable
private fun SdButton(text: String, ghost: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    val look = if (ghost) Modifier.border(2.dp, SdWhite, RoundedCornerShape(14.dp)) else Modifier.hardShadow()
    Box(look.clip(RoundedCornerShape(14.dp)).clickable(enabled, onClick = onClick).heightIn(min = 48.dp).padding(horizontal = 22.dp, vertical = 12.dp), Alignment.Center) {
        Text(text.uppercase(), style = title(16), color = if (ghost) SdWhite else Color.Black, textAlign = TextAlign.Center)
    }
}

// MARK: - L'échelle des minutes

@Composable
private fun Ladder(sd: Sonadump) {
    val context = LocalContext.current
    val haptic = LocalHapticFeedback.current
    val steps = sd.minutesLadder
    var shown by remember { mutableIntStateOf(0) }
    var step by remember { mutableStateOf<Sonadump.Step?>(null) }
    var done by remember { mutableStateOf(false) }
    val flash = remember { Animatable(0f) }
    val shake = remember { Animatable(0f) }

    LaunchedEffect(Unit) {
        if (animationsOff(context)) { step = steps.lastOrNull(); shown = step?.minutes ?: 0; done = true; return@LaunchedEffect }
        var from = 0
        steps.forEachIndexed { i, next ->
            val duration = climb(i, steps.size) * 1_000_000_000f
            val start = withFrameNanos { it }
            var x = 0f
            while (x < 1f) {
                x = withFrameNanos { ((it - start) / duration).coerceAtMost(1f) }
                shown = from + ((next.minutes - from) * (1f - (1f - x).pow(3))).toInt()
            }
            val intensity = next.intensity.toFloat()
            val last = i == steps.lastIndex
            step = next; shown = next.minutes; done = last
            haptic.performHapticFeedback(if (intensity >= 0.85f) HapticFeedbackType.LongPress else HapticFeedbackType.TextHandleMove)
            launch { flash.snapTo(if (last) 0.9f else 0.08f + 0.4f * intensity * intensity); flash.animateTo(0f, tween(if (last) 700 else 320)) }
            if (intensity >= 0.6f) launch { shake.snapTo(if (intensity >= 0.85f) 9f else 4f); shake.animateTo(0f, spring(0.15f, 900f)) }
            from = next.minutes
            delay(800)
        }
    }

    val intensity = (step?.intensity ?: 0.0).toFloat()
    val grey = 0.56f + 0.44f * intensity
    Box(Modifier.fillMaxSize().semantics { contentDescription = "${number(steps.lastOrNull()?.minutes ?: 0)} minutes. ${steps.lastOrNull()?.phrase ?: ""}" }) {
        Column(Modifier.fillMaxSize().offset(x = shake.value.dp), Arrangement.spacedBy(14.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
            Label("Ton temps d’écoute")
            Text(
                number(shown), maxLines = 1, softWrap = false, color = Color(grey, grey, grey),
                style = title(if (shown >= 100_000) 66 else 80).copy(fontFeatureSettings = "tnum", shadow = Shadow(Color.White.copy(alpha = 0.7f * intensity), blurRadius = 1f + 60f * intensity)),
            )
            Label("minutes")
            Text(step?.phrase ?: " ", style = title((20 + 14 * intensity).roundToInt()), color = SdWhite, textAlign = TextAlign.Center)
            if (done) Column(Modifier.hardShadow().padding(14.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text("Ça fait ${span(sd.minutesPerDay)} par jour.", style = title(17), color = Color.Black)
                sd.listenersPercentile?.let { Text("Plus que $it % des auditeurs Sona.", style = Typo.rowSubtitle, color = Color.Black) }
            } else Label("ça continue…")
        }
        Box(Modifier.fillMaxSize().drawBehind { // L'éclair déborde de la page pour couvrir tout l'écran.
            drawRect(Color.White, Offset(-size.width, -size.height), size * 3f, alpha = flash.value.coerceIn(0f, 1f)) })
    }
}

// MARK: - Les écrans

@Composable
private fun Content(screen: SdScreen, recap: Recap, sd: Sonadump, handOver: () -> Unit, next: () -> Unit) {
    when (screen) {
        SdScreen.Intro -> {
            Label(sd.name)
            Column(Modifier.semantics(mergeDescendants = true) { contentDescription = "Sonadump" }, horizontalAlignment = Alignment.CenterHorizontally) {
                Text("SONA", style = title(84), color = SdWhite)
                Text("DUMP", Modifier.hardShadow(Silver, Light).padding(horizontal = 12.dp), style = title(84), color = Color.Black)
            }
            Box(Modifier.size(78.dp).background(SdWhite, CircleShape), Alignment.Center) { Text("${sd.year % 100}", style = title(34), color = Color.Black) }
            Lead(TAGLINE)
            SdButton("Touche pour lancer →", onClick = next)
        }
        SdScreen.Artist -> recap.topArtists.firstOrNull()?.let { a ->
            Sticker("Ton n°1", -5f)
            Big(a.name, color = Silver)
            AsyncImage(
                a.pictureUrl ?: a.coverUrl, null, Modifier.size(210.dp).clip(CircleShape).border(14.dp, Dark, CircleShape),
                contentScale = ContentScale.Crop, colorFilter = ColorFilter.colorMatrix(ColorMatrix().apply { setToSaturation(0f) }),
            )
            Chip("${plural(a.plays, "écoute")} · ${if (a.minutes >= 60) "${(a.minutes / 60f).roundToInt()} h" else "${a.minutes} min"} ensemble")
        }
        SdScreen.Tracks -> {
            Big("Tes 5 titres", 38)
            recap.topTracks.take(5).forEachIndexed { i, t ->
                Row(
                    Modifier.fillMaxWidth().hardShadow(if (i == 0) Silver else SdWhite, if (i == 0) Light else Silver)
                        .padding(horizontal = 14.dp, vertical = 11.dp).semantics(mergeDescendants = true) {},
                    Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
                ) {
                    Text("${i + 1}", Modifier.width(26.dp), style = title(22), color = Color.Black, textAlign = TextAlign.Center)
                    Column(Modifier.weight(1f)) {
                        Text(t.name, style = title(17), color = Color.Black, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(t.subtitle ?: "", style = Typo.rowSubtitle, color = Color.Black, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Text(plural(t.plays, "écoute"), style = mono, color = Color.Black)
                }
            }
            recap.favouriteTrack?.takeIf { it.sourceId.isNotEmpty() }?.let { favourite ->
                SdButton("Écouter ton titre préféré") { handOver(); PlayerManager.play(favourite, listOf(favourite), sd.name) }
            }
        }
        SdScreen.Hour -> {
            val peak = sd.topHour ?: 0
            val highest = (sd.hourHistogram.maxOrNull() ?: 1).coerceAtLeast(1)
            val moment = if (peak >= 22 || peak < 5) "de nuit" else if (peak < 12) "du matin" else if (peak < 18) "de l’après-midi" else "du soir"
            Big("T’es un oiseau $moment", 38, Light)
            Sticker("Pic : $peak h", 4f)
            Row(
                Modifier.fillMaxWidth().height(160.dp).semantics { contentDescription = "Tes minutes d’écoute selon l’heure, avec un pic à $peak heures" },
                Arrangement.spacedBy(3.dp), Alignment.Bottom,
            ) {
                sd.hourHistogram.forEachIndexed { i, m ->
                    Box(Modifier.weight(1f).height((160f * m / highest).coerceAtLeast(5f).dp).background(if (i == peak) SdWhite else Dark, CircleShape))
                }
            }
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) { listOf("0 h", "6 h", "12 h", "18 h", "23 h").forEach { Label(it) } }
            sd.longestSession?.let { Lead("Ton record : ${span(it.minutes)} d’affilée le ${day(it.date)}.") }
        }
        SdScreen.Streak -> {
            Big("${sd.streak.days}", 130, Silver)
            Big("jours d’affilée", 36, Silver)
            Label("du ${day(sd.streak.start)} au ${day(sd.streak.end)}")
            // Les 15 dernières semaines, en colonnes de 7 jours.
            val played = sd.dailyMinutes.map { it.minutes }.filter { it > 0 }.sorted()
            val top = if (played.isEmpty()) 1 else played[((played.size - 1) * 0.9).toInt()].coerceAtLeast(1)
            Row(Modifier.semantics { contentDescription = "Calendrier de tes écoutes des 15 dernières semaines" }, Arrangement.spacedBy(3.dp)) {
                sd.dailyMinutes.takeLast(105).chunked(7).forEach { week ->
                    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                        week.forEach { d ->
                            val level = if (d.minutes == 0) 0 else ceil(d.minutes * 4f / top).toInt().coerceAtMost(4)
                            val shade = 0.5f + 0.115f * level
                            Box(Modifier.size(14.dp).background(if (level == 0) Dark else Color(shade, shade, shade), RoundedCornerShape(3.dp)))
                        }
                    }
                }
            }
        }
        SdScreen.Pioneer -> sd.pioneer?.let { found ->
            Big("T’étais là avant tout le monde.", 38)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.Bottom) {
                listOf(0.18f, 0.26f, 0.38f, 0.55f, 0.76f, 1f).forEach { v ->
                    Box(Modifier.width(34.dp).height((140 * v).dp).background(if (v == 1f) SdWhite else Silver, RoundedCornerShape(8.dp)))
                }
            }
            Lead("Tu écoutais ${found.artist} bien avant que ${number(found.listenersNow)} personnes l’écoutent sur Sona.")
            Label("${plural(sd.discoveredCount, "découverte")} cette année")
            sd.pioneerPercentile?.let { Sticker("Top $it % des découvreurs", 3f) }
        }
        SdScreen.Discoveries -> {
            Sticker("Découvertes")
            Big("${sd.discoveredCount}", 130, Light)
            Lead("nouveaux artistes cette année")
            recap.discoveries.take(4).forEach { Chip(it.name, 17) }
        }
        SdScreen.Sosie -> Sosie(sd)
        SdScreen.Sonotype -> sd.sonotype?.let { type ->
            Sticker("Ton Sonotype", 4f)
            Icon(Icons.Filled.NightsStay, null, Modifier.size(88.dp), Silver)
            Big(type.name, 40)
            Lead(type.description)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { type.tags.forEach { Chip(it, 14) } }
        }
        SdScreen.Months -> {
            Big("Un titre par mois.", 36, Light)
            sd.monthlyTracks.chunked(2).forEach { pair ->
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                    pair.forEach { item ->
                        Column(Modifier.weight(1f).hardShadow().padding(10.dp).semantics(mergeDescendants = true) {}) {
                            Text(months[(item.month - 1).coerceIn(0, 11)].uppercase(), style = mono, color = Color.Black)
                            Text(item.title, style = title(14), color = Color.Black, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(item.artist, style = Typo.caption, color = Color.Black, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    if (pair.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
        SdScreen.Friends -> recap.friendsRank?.let { rank ->
            Sticker("Parmi tes amis")
            Text("${rank.rank}${if (rank.rank == 1) "er" else "e"}", style = title(120), color = Silver)
            Lead("sur ${rank.total} au temps d’écoute")
        }
        SdScreen.Minutes, SdScreen.Share -> Unit
    }
}

/** Jamais d'adresse ni de pseudo avant acceptation : le serveur n'envoie `display_name` qu'aux amis. */
@Composable
private fun Sosie(sd: Sonadump) {
    val scope = rememberCoroutineScope()
    var hello by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var showShared by remember { mutableStateOf(false) }
    var activated by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf<Job?>(null) }
    fun run(block: suspend () -> Unit) {
        if (busy?.isActive == true) return
        busy = scope.launch {
            try { block(); error = null } catch (e: CancellationException) { throw e } catch (e: Exception) { error = e.message ?: "Impossible pour l'instant." }
        }
    }

    Sticker("Ton sosie musical", -4f)
    val twin = sd.sosie
    when {
        sd.sosieStatus == "disabled" -> {
            Big("Active le sosie musical pour trouver quelqu’un qui écoute comme toi", 30, Silver)
            Note("Désactivé tant que tu ne le choisis pas. Jamais d’adresse, jamais ton pseudo sans ton accord.")
            Note("Ton pourcentage de goûts en commun est comparé à d’autres utilisateurs qui ont aussi activé l’option. Ta ville approximative n’est montrée qu’à ton sosie, et seulement s’il a activé l’option lui aussi.")
            if (activated) Lead("C’est activé. Reviens un peu plus tard.")
            else SdButton("Activer") { run { SonaApi.updateSosie(enabled = true); activated = true } }
        }
        twin != null && sd.sosieStatus == "ready" -> {
            Box(Modifier.size(182.dp, 110.dp)) {
                Box(Modifier.size(110.dp).background(Silver, CircleShape))
                Box(Modifier.align(Alignment.CenterEnd).size(110.dp).background(Grey.copy(alpha = 0.9f), CircleShape))
            }
            Big("${twin.percent} %", 76, Silver)
            Lead("de goûts en commun")
            Note("Quelqu’un, quelque part, écoute comme toi.")
            val place = twin.area ?: twin.country?.let { Locale("", it).getDisplayCountry(Locale.FRANCE) }
            place?.let {
                Column(Modifier.hardShadow().padding(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Filled.Place, null, Modifier.size(18.dp), Color.Black)
                        Text(it, style = title(16), color = Color.Black)
                    }
                    Text("Position floue, jamais d’adresse.", style = mono, color = Color.Black)
                }
            }
            if ((hello ?: twin.state) == "friends") Lead("Vous êtes amis : ${twin.displayName ?: ""}")
            else {
                val canSay = hello == null && twin.canSayHello
                SdButton(if (canSay) "Lui dire coucou" else "Coucou envoyé", enabled = canSay) { run { hello = SonaApi.sosieHello() } }
            }
            SdButton("Ses titres", ghost = true) { showShared = !showShared }
            if (showShared) Note("Vous écoutez tous les deux : ${twin.sharedArtists.joinToString(", ")}")
        }
        sd.sosieStatus == "not_enough_people" -> Lead(sd.sosieMessage ?: "")
        sd.sosieStatus == "computing" -> Lead("On cherche ton sosie. Reviens un peu plus tard.")
        else -> Lead("Personne n’écoute assez comme toi pour l’instant.")
    }
    error?.let { Note(it) }
}

// MARK: - Carte à partager

@Composable
private fun ShareScreen(recap: Recap, sd: Sonadump) {
    val context = LocalContext.current
    val layer = rememberGraphicsLayer()
    val scope = rememberCoroutineScope()
    var failed by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().padding(bottom = 20.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth(), Alignment.Center) {
            // La carte est dessinée en 360 × 640, quelles que soient la place et la taille de police du téléphone.
            val pixels = minOf(constraints.maxWidth / 360f, constraints.maxHeight / 640f)
            CompositionLocalProvider(LocalDensity provides Density(pixels, 1f)) { ShareCard(recap, sd, layer) }
        }
        SdButton("Partager en story") {
            scope.launch {
                failed = try {
                    share(context, layer.toImageBitmap().asAndroidBitmap(), sd.name)
                    false
                } catch (e: CancellationException) { throw e } catch (e: Exception) { true }
            }
        }
        if (failed) Note("Impossible de partager l’image.")
    }
}

/** Format story 9:16. Jamais le nom ni la zone du sosie. */
@Composable
private fun ShareCard(recap: Recap, sd: Sonadump, layer: GraphicsLayer) {
    val rows = listOfNotNull(
        recap.topArtists.firstOrNull()?.let { "Artiste n°1" to it.name },
        recap.topTracks.firstOrNull()?.let { "Titre n°1" to it.name },
        "Minutes" to number(recap.minutes),
        sd.sonotype?.let { "Sonotype" to it.name },
        sd.sosie?.let { "Sosie" to "${it.percent} % en commun" },
    )
    Column(
        Modifier.size(360.dp, 640.dp)
            .drawWithContent { layer.record { this@drawWithContent.drawContent() }; drawLayer(layer) }
            .background(Color.Black).padding(26.dp),
        Arrangement.spacedBy(18.dp),
    ) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("SONA", style = title(60), color = SdWhite)
                Text("DUMP", Modifier.hardShadow(Silver, Light).padding(horizontal = 8.dp), style = title(60), color = Color.Black)
            }
            Box(Modifier.size(70.dp).background(SdWhite, CircleShape), Alignment.Center) { Text("${sd.year % 100}", style = title(34), color = Color.Black) }
        }
        Column(Modifier.fillMaxWidth().hardShadow().padding(20.dp), Arrangement.spacedBy(10.dp)) {
            Text("MON ${sd.name.uppercase()}", style = title(20), color = Color.Black)
            rows.forEach { (label, value) ->
                Column {
                    Text(label.uppercase(), style = mono.copy(fontSize = 10.sp), color = Dark)
                    Text(value, style = title(23), color = Ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        Spacer(Modifier.weight(1f))
        Text("trysona.fr", style = mono.copy(fontSize = 13.sp), color = Light)
    }
}

private suspend fun share(context: Context, image: Bitmap, name: String) {
    val file = withContext(Dispatchers.IO) {
        File(context.cacheDir, "share").apply { mkdirs() }.resolve("sonadump.png").also { f ->
            f.outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
    }
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.share", file)
    val send = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, uri)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newRawUri(name, uri)
    context.startActivity(Intent.createChooser(send, "Mon $name"))
}
