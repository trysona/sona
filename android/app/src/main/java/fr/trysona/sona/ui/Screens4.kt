package fr.trysona.sona.ui

import android.app.TimePickerDialog
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.recap
import fr.trysona.sona.player.PlayerManager
import fr.trysona.sona.system.WakeAlarm
import java.util.Calendar

// MARK: - Récap

/** Récap d'une période : cartes qui se suivent (minutes, artiste n° 1, titre n° 1, découvertes, personnalité). */
@Composable
fun RecapScreen(period: String, offset: Int, nav: Nav) {
    val state by load(period to offset) { SonaApi.recap(period, offset) }
    (state as? Load.Done)?.value?.let { r ->
        val sd = r.sonadump
        if (sd != null && r.plays > 0) { SonadumpStory(r, sd, nav.back); return }
    }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageTitleBar("Récap", nav)
        Loaded(state) { r ->
            LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                item { RecapCard(listOf(Color(0xFF3A1C71), Color(0xFFD76D77)), r.label, "${r.minutes} min", "${r.plays} écoutes · ${r.artists} artistes" + (if (r.previousMinutes > 0) " · avant : ${r.previousMinutes} min" else "")) }
                r.topArtists.firstOrNull()?.let { a -> item { RecapCard(listOf(Color(0xFF134E5E), Color(0xFF71B280)), "Ton artiste n° 1", a.name, "${a.plays} écoutes · ${a.minutes} min") } }
                r.topTracks.firstOrNull()?.let { t -> item { RecapCard(listOf(Color(0xFF42275A), Color(0xFF734B6D)), "Ton titre n° 1", t.name, "${t.subtitle ?: ""} · ${t.plays} écoutes") } }
                if (r.discoveredCount > 0) item { RecapCard(listOf(Color(0xFF0F2027), Color(0xFF2C5364)), "Découvertes", "${r.discoveredCount}", r.discoveries.take(3).joinToString(", ") { it.name }) }
                if (r.streakDays > 0) item { RecapCard(listOf(Color(0xFF8E2DE2), Color(0xFF4A00E0)), "Série", "${r.streakDays} jours", listOfNotNull(r.topWeekday?.let { "Jour favori : $it" }, r.topHour?.let { "Heure favorite : $it h" }).joinToString(" · ")) }
                r.personality?.let { p -> item { RecapCard(listOf(Color(0xFFEB3349), Color(0xFFF45C43)), "Ta personnalité", "${p.emoji} ${p.title}", p.description) } }
                r.friendsRank?.let { fr -> item { RecapCard(listOf(Color(0xFF283048), Color(0xFF859398)), "Entre amis", "n° ${fr.rank}", "sur ${fr.total} personnes") } }
            }
        }
    }
}

@Composable
private fun RecapCard(colors: List<Color>, kicker: String, big: String, detail: String) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(Brush.linearGradient(colors)).padding(24.dp)) {
        Text(kicker.uppercase(), style = Typo.caption, color = Color.White.copy(alpha = 0.8f))
        Text(big, style = Typo.hero, color = Color.White, modifier = Modifier.padding(vertical = 8.dp))
        if (detail.isNotBlank()) Text(detail, style = Typo.body, color = Color.White.copy(alpha = 0.85f))
    }
}

// MARK: - Mode voiture

/** Écran à très gros boutons (rien à viser en roulant) ; l'écran reste allumé. */
@Composable
fun CarScreen(nav: Nav) {
    val s by PlayerManager.state.collectAsStateCompat()
    val view = LocalView.current
    androidx.compose.runtime.DisposableEffect(Unit) { view.keepScreenOn = true; onDispose { view.keepScreenOn = false } }
    Column(Modifier.fillMaxSize().background(Color.Black).statusBarsPadding().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(Modifier.fillMaxWidth()) { IconButton(nav.back) { Icon(Icons.Filled.Close, "Fermer", tint = Color.White) } }
        CarDevicePicker()
        Artwork(s.current?.coverUrl, 220.dp, corner = 20.dp)
        Text(s.current?.title ?: "Rien en lecture", style = Typo.largeTitle, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 20.dp))
        Text(s.current?.artistLine ?: "", style = Typo.title, color = Tone.secondary, maxLines = 1)
        Row(Modifier.fillMaxWidth().weight(1f), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
            CarButton(Icons.Filled.SkipPrevious, PlayerManager::previous)
            CarButton(if (s.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, PlayerManager::togglePlayPause, big = true)
            CarButton(Icons.Filled.SkipNext, PlayerManager::next)
        }
    }
}

@Composable
private fun CarButton(icon: ImageVector, onClick: () -> Unit, big: Boolean = false) {
    Box(Modifier.size(if (big) 130.dp else 100.dp).clip(CircleShape).background(if (big) Color.White else Tone.surfaceStrong).clickable(onClick = onClick), Alignment.Center) {
        Icon(icon, null, tint = if (big) Color.Black else Color.White, modifier = Modifier.size(if (big) 72.dp else 56.dp))
    }
}

// MARK: - Réveil musical

@Composable
fun WakeScreen(nav: Nav) {
    val context = LocalContext.current
    var enabled by remember { mutableStateOf(WakeAlarm.enabled) }
    var hour by remember { mutableStateOf(WakeAlarm.hour) }
    var minute by remember { mutableStateOf(WakeAlarm.minute) }
    var days by remember { mutableStateOf(WakeAlarm.days) }
    fun save() { WakeAlarm.enabled = enabled; WakeAlarm.hour = hour; WakeAlarm.minute = minute; WakeAlarm.days = days; WakeAlarm.schedule(context) }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageTitleBar("Réveil musical", nav)
        Column(Modifier.padding(20.dp)) {
            Text("Une vraie alarme, qui sonne même en veille, avec un bouton « Écouter » qui lance ton mix du jour, le son montant doucement.", style = Typo.body, color = Tone.secondary)
            Row(Modifier.fillMaxWidth().padding(vertical = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Activer", Modifier.weight(1f), style = Typo.headline, color = Color.White)
                Switch(enabled, { enabled = it; save() }, colors = SwitchDefaults.colors(checkedTrackColor = Color.White, checkedThumbColor = Color.Black))
            }
            TextButton({ TimePickerDialog(context, { _, h, m -> hour = h; minute = m; save() }, hour, minute, true).show() }) { Text("%02d:%02d".format(hour, minute), fontSize = 44.sp, color = Color.White) }
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                listOf(Calendar.MONDAY to "L", Calendar.TUESDAY to "M", Calendar.WEDNESDAY to "M", Calendar.THURSDAY to "J", Calendar.FRIDAY to "V", Calendar.SATURDAY to "S", Calendar.SUNDAY to "D").forEach { (d, l) ->
                    FilterChip(d in days, { days = if (d in days) days - d else days + d; save() }, { Text(l) }, colors = FilterChipDefaults.filterChipColors(selectedContainerColor = Color.White, selectedLabelColor = Color.Black, containerColor = Tone.surface, labelColor = Color.White))
                }
            }
            if (enabled) WakeAlarm.next()?.let { Text("Prochaine sonnerie : ${java.text.SimpleDateFormat("EEEE d MMMM à HH:mm", java.util.Locale.FRANCE).format(it.time)}", style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(top = 16.dp)) }
        }
    }
}
