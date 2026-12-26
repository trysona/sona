package fr.trysona.sona.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.player.Karaoke
import fr.trysona.sona.player.PlayerManager
import fr.trysona.sona.player.Separation
import fr.trysona.sona.player.mix.MixEngine
import fr.trysona.sona.player.mix.MixJournal

/** Réglages du son (⋯ « Son » du lecteur iOS) : AutoMix, ancien fondu et mode chant. */
@Composable
fun SoundDialog(onDismiss: () -> Unit) {
    var fade by remember { mutableStateOf(PlayerManager.fadeSeconds) }
    val mix by MixEngine.on.collectAsState()
    var style by remember { mutableStateOf(MixEngine.style) }
    var albums by remember { mutableStateOf(MixEngine.mixAlbums) }
    var journal by remember { mutableStateOf(false) }
    val karaoke by Karaoke.on.collectAsState()
    val sepState by Karaoke.separation.collectAsState()
    val sep = sepState
    val level by Karaoke.vocalLevel.collectAsState()
    val chip = FilterChipDefaults.filterChipColors(selectedContainerColor = Color.White, selectedLabelColor = Color.Black, containerColor = Tone.surface, labelColor = Color.White)
    if (journal) { MixJournalDialog { journal = false }; return }
    AlertDialog(onDismissRequest = onDismiss, containerColor = Color(0xFF1C1C1E), title = { Text("Son", color = Color.White) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                if (MixEngine.available) Setting("AutoMix", "Les titres se mêlent comme sur une platine : même tempo, sans couper le chant.", mix) { MixEngine.setOn(it) }
                if (mix) {
                    FlowRow(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        MixEngine.Style.entries.forEach { s -> FilterChip(style == s, { style = s; MixEngine.style = s }, { Text(s.title) }, colors = chip) }
                    }
                    Text(style.detail, style = Typo.rowSubtitle, color = Tone.secondary)
                    Setting("Mixer aussi les albums", "Sinon, un album écouté dans l'ordre s'enchaîne tel qu'il a été fait.", albums, Modifier.padding(top = 12.dp)) { albums = it; MixEngine.mixAlbums = it }
                    Text("Journal de mix ›", style = Typo.rowTitle, color = Color.White, modifier = Modifier.fillMaxWidth().clickable { journal = true }.padding(vertical = 12.dp))
                    Text("AutoMix n'agit pas pendant le mode chant, la répétition d'un titre ou l'écoute à plusieurs.", style = Typo.rowSubtitle, color = Tone.tertiary)
                } else {
                    Text(if (MixEngine.available) "Ancien fondu" else "Fondu enchaîné", style = Typo.headline, color = Color.White, modifier = Modifier.padding(top = 12.dp))
                    Text("Le titre s'efface et le suivant monte, sur la durée choisie.", style = Typo.rowSubtitle, color = Tone.secondary)
                    FlowRow(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf(0, 3, 6, 9, 12).forEach { s -> FilterChip(fade == s, { fade = s; PlayerManager.fadeSeconds = s }, { Text(if (s == 0) "Non" else "$s s") }, colors = chip) }
                    }
                }
                Setting("Mode chant", "Retire la voix du titre (séparation faite par le serveur).", karaoke, Modifier.padding(top = 12.dp)) { Karaoke.setOn(it) }
                if (karaoke) {
                    Text(when (sep) {
                        Separation.Idle -> ""
                        is Separation.Waiting -> if (sep.ahead > 0) "En attente (${sep.ahead} avant toi)…" else "En attente…"
                        is Separation.Running -> "Séparation… ${(sep.progress * 100).toInt()} %"
                        Separation.Downloading -> "Téléchargement des pistes…"
                        Separation.Ready -> "Prêt"
                        is Separation.Failed -> sep.message
                    }, style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(top = 4.dp))
                    Text("Voix : ${(level * 100).toInt()} %", style = Typo.rowSubtitle, color = Color.White, modifier = Modifier.padding(top = 8.dp))
                    Slider(level, { Karaoke.setVocalLevel(it) }, colors = androidx.compose.material3.SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = Color.White))
                }
            }
        },
        confirmButton = { TextButton(onDismiss) { Text("OK") } })
}

@Composable
private fun Setting(title: String, detail: String, on: Boolean, modifier: Modifier = Modifier, change: (Boolean) -> Unit) {
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) { Text(title, style = Typo.headline, color = Color.White); Text(detail, style = Typo.rowSubtitle, color = Tone.secondary) }
        Switch(on, change, colors = SwitchDefaults.colors(checkedTrackColor = Color.White, checkedThumbColor = Color.Black))
    }
}

/** Les cinquante derniers enchaînements et la raison de chaque choix. */
@Composable
private fun MixJournalDialog(onBack: () -> Unit) {
    val entries = MixJournal.entries.collectAsState().value.orEmpty()
    val clipboard = LocalClipboardManager.current
    AlertDialog(onDismissRequest = onBack, containerColor = Color(0xFF1C1C1E), title = { Text("Journal de mix", color = Color.White) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(18.dp)) {
                if (entries.isEmpty()) Text("Les prochains enchaînements s'afficheront ici, avec la raison de chaque choix.", style = Typo.rowSubtitle, color = Tone.secondary)
                entries.forEach { e ->
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text("${e.from}\n→ ${e.to}", style = Typo.caption, color = Tone.secondary, maxLines = 4, overflow = TextOverflow.Ellipsis)
                        Text(e.summary, style = Typo.rowTitle, color = Color.White)
                        if (e.plan != null && e.plan.score > 0) Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            MixJournal.NAMES.forEach { (key, name) ->
                                Column(Modifier.weight(1f)) {
                                    Box(Modifier.fillMaxWidth().height(4.dp).background(Tone.surfaceStrong, CircleShape)) {
                                        Box(Modifier.fillMaxWidth((e.plan.scores[key] ?: 0.0).toFloat().coerceIn(0f, 1f)).height(4.dp).background(Color.White, CircleShape))
                                    }
                                    Text(name, style = Typo.caption.copy(fontSize = 9.sp), color = Tone.secondary, maxLines = 1)
                                }
                            }
                        }
                        if (e.plan != null && e.plan.reasons.isNotEmpty()) Text(e.plan.reasons.joinToString("\n"), style = Typo.caption, color = Tone.secondary)
                        if (e.outcome != "Joué") Text(e.outcome, style = Typo.caption, color = Tone.secondary)
                    }
                }
            }
        },
        dismissButton = {
            if (entries.isNotEmpty()) Row {
                TextButton({ MixJournal.clear() }) { Text("Effacer", color = Tone.danger) }
                TextButton({ clipboard.setText(AnnotatedString(MixJournal.text)) }) { Text("Copier") }
            }
        },
        confirmButton = { TextButton(onBack) { Text("Retour") } })
}
