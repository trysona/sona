package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.DirectionsCar
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.People
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.auth.AuthManager

private class Entry(val title: String, val icon: ImageVector, val go: (Nav) -> Unit)

private val groups = listOf(
    listOf(
        Entry("Amis", Icons.Rounded.People) { it.open("friends") },
        Entry("Stats et récaps", Icons.Rounded.BarChart) { it.open("stats") },
        Entry("Écoutes récentes", Icons.Rounded.History) { it.open("recents") },
    ),
    listOf(
        Entry("Écouter ensemble", Icons.Rounded.Groups) { it.party() },
        Entry("Découvrir", Icons.Rounded.Explore) { it.open("discover") },
        Entry("Reconnaître un titre", Icons.Rounded.Mic) { it.open("recognize") },
        Entry("Mode voiture", Icons.Rounded.DirectionsCar) { it.open("car") },
        Entry("Appareils", Icons.Rounded.Devices) { it.open("devices") },
    ),
    listOf(Entry("Réglages", Icons.Rounded.Settings) { it.settings() }),
)

/** La feuille du compte (photo en haut à droite) : amis, stats, écoute à plusieurs, appareils et réglages. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AccountSheet(nav: Nav, close: () -> Unit) {
    ModalBottomSheet(close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Color(0xFF111113)) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 20.dp), Arrangement.spacedBy(18.dp)) {
            AuthManager.account?.let { a ->
                Row(Modifier.fillMaxWidth().background(Tone.surface, RoundedCornerShape(16.dp)).padding(16.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                    Artwork(a.avatarUrl, 58.dp, circle = true)
                    Column {
                        Text(a.name, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, color = Color.White, maxLines = 1)
                        Text(a.kindLabel, style = Typo.rowSubtitle, color = Tone.secondary)
                    }
                }
            }
            groups.forEach { group ->
                Column(Modifier.clip(RoundedCornerShape(16.dp)).background(Tone.surface)) {
                    group.forEachIndexed { i, e ->
                        Row(Modifier.fillMaxWidth().clickable { close(); e.go(nav) }.padding(horizontal = 16.dp, vertical = 13.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                            Icon(e.icon, null, Modifier.size(24.dp), tint = Tone.accent)
                            Text(e.title, Modifier.weight(1f), style = Typo.body, color = Color.White)
                            Icon(Icons.Rounded.ChevronRight, null, tint = Tone.tertiary)
                        }
                        if (i < group.lastIndex) Box(Modifier.padding(start = 56.dp).fillMaxWidth().height(0.5.dp).background(Tone.separator))
                    }
                }
            }
        }
    }
}
