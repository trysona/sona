package fr.trysona.sona.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.BarChart
import androidx.compose.material.icons.filled.People
import androidx.compose.material.icons.filled.PlayCircle
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector

enum class AppTab(val title: String, val icon: ImageVector) {
    Home("Écouter", Icons.Filled.PlayCircle),
    Library("Bibliothèque", Icons.Filled.Layers),
    Friends("Amis", Icons.Filled.People),
    Stats("Stats", Icons.Filled.BarChart),
    Search("Rechercher", Icons.Filled.Search),
}

/** Coquille de l'appli : cinq onglets comme `RootTabView` (le mini-lecteur viendra s'y poser à l'étape 2). */
@Composable
fun MainShell(startOnLibrary: Boolean = false) {
    var tab by rememberSaveable { mutableStateOf(if (startOnLibrary) AppTab.Library else AppTab.Home) }
    Scaffold(
        containerColor = Tone.background,
        bottomBar = {
            NavigationBar(containerColor = Color(0xFF0B0B0B), contentColor = Color.White) {
                AppTab.entries.forEach { t ->
                    NavigationBarItem(
                        selected = tab == t, onClick = { tab = t },
                        icon = { Icon(t.icon, t.title) }, label = { Text(t.title, style = Typo.caption) },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = Color.White, selectedTextColor = Color.White, indicatorColor = Tone.surfaceStrong,
                            unselectedIconColor = Tone.tertiary, unselectedTextColor = Tone.tertiary,
                        ),
                    )
                }
            }
        },
    ) { padding ->
        Box(Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.Center) {
            Text(tab.title, style = Typo.largeTitle, color = Tone.primary)
        }
    }
}
