package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.net.Album
import fr.trysona.sona.net.Mix
import fr.trysona.sona.player.Station
import fr.trysona.sona.player.StationLauncher

/** Une grande carte (3:4) : le visuel occupe tout, les textes sont posés en bas (`PosterCard` sur iPhone). */
@Composable
fun PosterCard(overline: String, title: String, subtitle: String?, modifier: Modifier = Modifier, marked: Boolean = false, loading: Boolean = false, onClick: () -> Unit, background: @Composable BoxScope.() -> Unit) {
    val shape = RoundedCornerShape(Shelf.posterRadius)
    Box(modifier.size(Shelf.posterWidth, Shelf.posterHeight).pressable(scale = 0.97f, onClick = onClick).clip(shape).border(0.5.dp, Color.White.copy(alpha = 0.1f), shape)) {
        background()
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.52f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.48f))))
        Column(Modifier.align(Alignment.BottomStart).padding(16.dp)) {
            Text(overline, fontSize = 14.sp, color = Color.White.copy(alpha = 0.82f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(title, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (!subtitle.isNullOrBlank()) Text(subtitle, fontSize = 14.sp, color = Color.White.copy(alpha = 0.92f), maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        if (marked) ArtMark(20.dp, Modifier.align(Alignment.TopEnd).padding(14.dp))
        if (loading) LoadingVeil()
    }
}

/** La pochette d'un album, prolongée vers le bas dans ses couleurs ; sa pochette animée par-dessus quand il en a une. */
@Composable
fun AlbumPoster(overline: String, album: Album, nav: Nav, modifier: Modifier = Modifier) =
    PosterCard(overline, album.shownTitle, album.artistLine, modifier, onClick = { nav.album(album.source, album.sourceId) }) {
        val mesh = rememberMesh(album.coverUrl)
        Box(Modifier.fillMaxSize().background(Color(mesh[13])))
        Box(
            Modifier.fillMaxWidth().aspectRatio(1f).graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                .drawWithContent { drawContent(); drawRect(Brush.verticalGradient(0.78f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn) },
        ) { FillArt(album.coverUrl) }
        MotionCover(album.source, album.sourceId, Modifier.fillMaxSize())
    }

@Composable
fun StationPoster(station: Station, modifier: Modifier = Modifier, overline: String = station.overline) {
    val loading by StationLauncher.loadingId.collectAsStateCompat()
    val haptic = rememberHaptic()
    PosterCard(overline, station.title, station.tagline, modifier, marked = true, loading = loading == station.id, onClick = { haptic(); StationLauncher.start(station) }) {
        LivingArt(station.motif, station.hexes.colors, Modifier.fillMaxSize())
    }
}

private val discoveries = listOf(0xF5452F, 0xE8395B, 0xF4A08C, 0xC9283A, 0xFF6B57, 0xF7B3A5, 0xF08C8C, 0xEE5F70, 0xF6A6A6)
private val repeat = listOf(0x5B2BD9, 0x7E3FF2, 0xF05FB0, 0x2D1B88, 0xA44BF0, 0xFF8A6B, 0x1D1460, 0x5A35C8, 0xE0559B)
private val daily = listOf(0x123C7A, 0x1E7F8C, 0x4CB944, 0x0F2A66, 0x2AA9B8, 0x62D26F, 0x14406F, 0x49BFD0, 0x3A9DB5)
private val yearly = listOf(0xF2C14E, 0xF78154, 0xE84855, 0xF6AE2D, 0xF25C54, 0xB5179E, 0xF26419, 0x9D4EDD, 0x5A189A)

val Mix.hexes: List<Int> get() = when (id) { "discoveries" -> discoveries; "repeat" -> repeat; else -> daily }
val Mix.artistNames: String get() = tracks.map { it.artist }.distinct().let { it.take(6).joinToString(", ") + if (it.size > 6) " et plus" else "" }

/** Une playlist sur mesure : un dégradé qui ondule, son nom au centre, ses artistes en bas. */
@Composable
fun MixPoster(mix: Mix, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Box(
        modifier.size(Shelf.posterWidth, Shelf.posterHeight).clearAndSetSemantics { contentDescription = "${mix.title}, ${mix.artistNames}" }
            .pressable(scale = 0.97f, onClick = onClick).clip(RoundedCornerShape(Shelf.posterRadius)),
    ) {
        LivingMesh(mix.hexes, Modifier.fillMaxSize())
        FitText(mix.title, 42f, FontWeight.SemiBold, Modifier.align(Alignment.Center).padding(horizontal = 12.dp), tracking = -1f, align = TextAlign.Center, maxLines = 2, min = 0.5f)
        Text(mix.artistNames, Modifier.align(Alignment.BottomStart).padding(16.dp), fontSize = 14.sp, fontWeight = FontWeight.Medium, color = Color.White, maxLines = 3, overflow = TextOverflow.Ellipsis)
        ArtMark(20.dp, Modifier.align(Alignment.TopEnd).padding(14.dp))
    }
}

/** La grande carte de fin d'année, sur toute la largeur. */
@Composable
fun YearCard(heading: String, year: String, caption: String, onClick: () -> Unit) {
    Box(
        Modifier.padding(horizontal = Shelf.margin).padding(bottom = Shelf.spacing).fillMaxWidth().aspectRatio(4f / 5f)
            .clearAndSetSemantics { contentDescription = "$heading, $year. $caption" }.pressable(scale = 0.98f, onClick = onClick).clip(RoundedCornerShape(18.dp)),
    ) {
        LivingMesh(yearly, Modifier.fillMaxSize())
        FitText(year, 150f, FontWeight.Black, Modifier.align(Alignment.Center).fillMaxWidth().padding(horizontal = 16.dp), tracking = -10f, align = TextAlign.Center)
        Row(Modifier.fillMaxWidth().padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(heading, Modifier.weight(1f), fontSize = 26.sp, fontWeight = FontWeight.Bold, color = Color.White)
            ArtMark(24.dp)
        }
        Text(caption, Modifier.align(Alignment.BottomCenter).padding(20.dp), fontSize = 17.sp, fontWeight = FontWeight.Medium, color = Color.White, textAlign = TextAlign.Center)
    }
}

/** Une carte de « Nouveautés » : textes au-dessus, grande image large en dessous. */
@Composable
fun WideCard(overline: String, title: String, subtitle: String, caption: String, coverUrl: String?, width: Dp, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Column(modifier.width(width).pressable(scale = 0.98f, onClick = onClick)) {
        Text(overline.uppercase(), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = Tone.secondary, maxLines = 1)
        Text(title, fontSize = 20.sp, color = Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(subtitle, fontSize = 20.sp, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Box(Modifier.padding(top = 10.dp).fillMaxWidth().aspectRatio(1.5f).clip(RoundedCornerShape(Shelf.radius)).background(Tone.surfaceStrong)) {
            FillArt(coverUrl)
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.5f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.65f))))
            Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().padding(12.dp), Arrangement.spacedBy(12.dp), Alignment.Bottom) {
                Text(caption, Modifier.weight(1f), fontSize = 14.sp, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Artwork(coverUrl, 54.dp, corner = 6.dp)
            }
        }
    }
}
