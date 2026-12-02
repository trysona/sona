package fr.trysona.sona.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.ui.unit.dp
import fr.trysona.sona.player.DjVoice
import fr.trysona.sona.player.Karaoke
import fr.trysona.sona.player.PlayerManager
import fr.trysona.sona.player.Separation

/** Réglages du son (⋯ « Son » du lecteur iOS) : fondu enchaîné, voix de DJ, mode chant. */
@Composable
fun SoundDialog(onDismiss: () -> Unit) {
    var fade by remember { mutableStateOf(PlayerManager.fadeSeconds) }
    var dj by remember { mutableStateOf(DjVoice.enabled) }
    var voice by remember { mutableStateOf(DjVoice.voice) }
    val karaoke by Karaoke.on.collectAsState()
    val sepState by Karaoke.separation.collectAsState()
    val sep = sepState
    val level by Karaoke.vocalLevel.collectAsState()
    val chip = FilterChipDefaults.filterChipColors(selectedContainerColor = Color.White, selectedLabelColor = Color.Black, containerColor = Tone.surface, labelColor = Color.White)
    AlertDialog(onDismissRequest = onDismiss, containerColor = Color(0xFF1C1C1E), title = { Text("Son", color = Color.White) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Text("Fondu enchaîné", style = Typo.headline, color = Color.White)
                Text("Le titre s'efface et le suivant monte, sur la durée choisie.", style = Typo.rowSubtitle, color = Tone.secondary)
                Row(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf(0, 3, 6, 9, 12).forEach { s -> FilterChip(fade == s, { fade = s; PlayerManager.fadeSeconds = s }, { Text(if (s == 0) "Non" else "$s s") }, colors = chip) }
                }
                Row(Modifier.fillMaxWidth().padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) { Text("Voix de DJ", style = Typo.headline, color = Color.White); Text("Une voix annonce le titre qui arrive.", style = Typo.rowSubtitle, color = Tone.secondary) }
                    Switch(dj, { dj = it; DjVoice.enabled = it }, colors = SwitchDefaults.colors(checkedTrackColor = Color.White, checkedThumbColor = Color.Black))
                }
                if (dj) {
                    Row(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        DjVoice.voices.forEach { (id, name) -> FilterChip(voice == id, { voice = id; DjVoice.voice = id }, { Text(name) }, colors = chip) }
                    }
                    TextButton({ DjVoice.preview() }) { Text("Essayer la voix") }
                }
                Row(Modifier.fillMaxWidth().padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) { Text("Mode chant", style = Typo.headline, color = Color.White); Text("Retire la voix du titre (séparation faite par le serveur).", style = Typo.rowSubtitle, color = Tone.secondary) }
                    Switch(karaoke, { Karaoke.setOn(it) }, colors = SwitchDefaults.colors(checkedTrackColor = Color.White, checkedThumbColor = Color.Black))
                }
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
