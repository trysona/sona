package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import fr.trysona.sona.net.importPlaylist
import androidx.compose.material.icons.filled.Groups
import androidx.compose.material.icons.filled.EmojiEvents
import androidx.compose.material.icons.filled.Explore
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fr.trysona.sona.BuildConfig
import fr.trysona.sona.auth.AuthManager
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.UserPlaylist
import fr.trysona.sona.net.addToPlaylist
import fr.trysona.sona.net.createPlaylist
import fr.trysona.sona.net.dailyTrack
import fr.trysona.sona.net.deletePlaylist
import fr.trysona.sona.net.friend
import fr.trysona.sona.net.friends
import fr.trysona.sona.net.health
import fr.trysona.sona.net.mixes
import fr.trysona.sona.net.playlists
import fr.trysona.sona.net.recentPlays
import fr.trysona.sona.net.removeFromPlaylist
import fr.trysona.sona.net.stats
import fr.trysona.sona.net.updateMe
import fr.trysona.sona.net.updateSettings
import fr.trysona.sona.net.userPlaylist
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch

// MARK: - Écouter

@Composable
fun HomeScreen(nav: Nav) {
    val scope = rememberCoroutineScope()
    val recent by load(Unit) { runCatching { SonaApi.recentPlays(30) }.getOrDefault(emptyList()) }
    val mixes by load(Unit) { runCatching { SonaApi.mixes() }.getOrDefault(emptyList()) }
    val daily by load(Unit) { runCatching { SonaApi.dailyTrack() }.getOrNull() }
    val radios by load(Unit) { runCatching { SonaApi.radioGroups() }.getOrDefault(emptyList()) }
    LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 16.dp)) {
        item {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { ScreenTitle("Écouter") }
                IconButton({ nav.open("challenges") }) { Icon(Icons.Filled.EmojiEvents, "Défis", tint = Color.White) }
                IconButton({ nav.open("discover") }) { Icon(Icons.Filled.Explore, "Découvrir", tint = Color.White) }
                IconButton(nav.party) { Icon(Icons.Filled.Groups, "Écoute ensemble", tint = Color.White) }
                IconButton(nav.settings) { Icon(Icons.Filled.Settings, "Réglages", tint = Color.White) }
            }
        }
        (daily as? Load.Done)?.value?.track?.let { t ->
            item {
                Column(Modifier.padding(horizontal = 20.dp, vertical = 8.dp).fillMaxWidth().background(Tone.surface, RoundedCornerShape(16.dp)).clickable { PlayerManager.play(listOf(t), 0, "Titre du jour") }.padding(16.dp)) {
                    Text("✨ TITRE DU JOUR", style = Typo.caption, color = Tone.secondary)
                    Row(Modifier.padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Artwork(t.coverUrl, 64.dp)
                        Column(Modifier.padding(start = 12.dp)) {
                            Text(t.title, style = Typo.headline, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(t.artist, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1)
                            (daily as Load.Done).value?.reason?.takeIf { it.isNotBlank() }?.let { Text(it, style = Typo.caption, color = Tone.tertiary, maxLines = 2) }
                        }
                    }
                }
            }
        }
        (recent as? Load.Done)?.value?.mapNotNull { it.track }?.distinctBy { it.id }?.takeIf { it.isNotEmpty() }?.let { tracks ->
            item { SectionTitle("Reprendre l'écoute") }
            item {
                LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    itemsIndexed(tracks.take(12)) { i, t -> Tile(t.title, t.artist, t.coverUrl) { PlayerManager.play(tracks, i, "Écouté récemment") } }
                }
            }
        }
        (mixes as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { list ->
            item { SectionTitle("Faits pour toi") }
            item {
                LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    items(list) { m -> Tile(m.title, m.subtitle, m.covers.firstOrNull(), width = 160.dp) { PlayerManager.play(m.tracks, 0, m.title) } }
                }
            }
        }
        (radios as? Load.Done)?.value?.forEach { g ->
            item { SectionTitle(g.title) }
            item {
                LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    items(g.radios) { r -> Tile(r.title, null, r.pictureUrl) { scope.launch { runCatching { PlayerManager.playStation(r.title) { SonaApi.radioTracks(r.id) } } } } }
                }
            }
        }
    }
}

// MARK: - Amis

@Composable
fun FriendsScreen(nav: Nav) {
    val state by load(Unit) { SonaApi.friends() }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        ScreenTitle("Amis")
        Loaded(state) { friends ->
            if (friends.isEmpty()) EmptyState("Pas encore d'amis", "Tes amis apparaissent ici avec ce qu'ils écoutent en direct.")
            else LazyColumn {
                items(friends) { f ->
                    val np = f.nowPlaying?.track
                    val last = f.lastPlay
                    CardRow(f.name, when {
                        np != null -> "▶ ${np.title} · ${np.artist}"
                        last != null -> "${last.title} · ${last.artist}"
                        else -> "Rien d'écouté récemment"
                    }, f.avatarUrl ?: np?.coverUrl ?: last?.coverUrl, circle = true) { nav.friend(f.accountId) }
                }
            }
        }
    }
}

@Composable
fun FriendScreen(id: Int, nav: Nav) {
    val state by load(id) { SonaApi.friend(id) }
    Loaded(state) { f ->
        LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 16.dp)) {
            item {
                Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(nav.back) { Icon(Icons.Filled.Close, "Retour", tint = Color.White) }
                    Artwork(f.avatarUrl, 56.dp, circle = true)
                    Column(Modifier.padding(start = 12.dp)) {
                        Text(f.name, style = Typo.title, color = Color.White)
                        f.compatibility?.let { Text("$it % de compatibilité", style = Typo.rowSubtitle, color = Tone.secondary) }
                    }
                }
            }
            f.nowPlaying?.track?.let { t -> item { SectionTitle("En ce moment"); TrackRow(t, { PlayerManager.play(listOf(t), 0, f.name) }, onArtist = nav::artist, onAlbum = nav::album) } }
            f.topArtists?.takeIf { it.isNotEmpty() }?.let { list ->
                item { SectionTitle("Artistes préférés") }
                items(list.take(5)) { a -> CardRow(a.name, "${a.plays} écoutes", a.coverUrl, circle = true) { if (a.source != null && a.sourceId != null) nav.artist(a.source, a.sourceId) } }
            }
            f.recent?.mapNotNull { it.track }?.takeIf { it.isNotEmpty() }?.let { tracks ->
                item { SectionTitle("Écoutes récentes") }
                itemsIndexed(tracks.take(15)) { i, t -> TrackRow(t, { PlayerManager.play(tracks, i, f.name) }, onArtist = nav::artist, onAlbum = nav::album) }
            }
            f.playlists?.takeIf { it.isNotEmpty() }?.let { list ->
                item { SectionTitle("Playlists") }
                items(list) { p -> CardRow(p.name, "${p.trackCount} titres", p.coverUrl ?: p.covers.firstOrNull()) { nav.userPlaylist(p.id) } }
            }
        }
    }
}

// MARK: - Stats

@Composable
fun StatsScreen(nav: Nav) {
    val periods = listOf("day" to "Jour", "week" to "Semaine", "month" to "Mois", "year" to "Année", "all" to "Toujours")
    var period by rememberSaveable { mutableStateOf("week") }
    var offset by rememberSaveable { mutableStateOf(0) }
    val state by load(period to offset) { SonaApi.stats(period, offset) }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        ScreenTitle("Stats")
        LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(periods) { (k, label) ->
                androidx.compose.material3.FilterChip(period == k, { period = k; offset = 0 }, { Text(label) }, colors = androidx.compose.material3.FilterChipDefaults.filterChipColors(
                    selectedContainerColor = Color.White, selectedLabelColor = Color.Black, containerColor = Tone.surface, labelColor = Color.White))
            }
        }
        Loaded(state) { r ->
            LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                item {
                    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        if (period != "all") TextButton({ offset-- }) { Text("‹", color = Color.White) }
                        Text(r.label, Modifier.weight(1f), style = Typo.headline, color = Color.White, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
                        if (period != "all") TextButton({ if (offset < 0) offset++ }, enabled = offset < 0) { Text("›", color = if (offset < 0) Color.White else Tone.tertiary) }
                    }
                    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                        Metric("${r.plays}", "écoutes"); Metric("${r.minutes}", "minutes"); Metric("${r.artists}", "artistes"); Metric("${r.streakDays}", "jours d'affilée")
                    }
                }
                item { PillButton("Carte d'écoute", { nav.open("map") }, Modifier.padding(horizontal = 20.dp, vertical = 4.dp), secondary = true) }
                if (period != "day") item { PillButton("Voir mon récap", { nav.open("recap|$period|$offset") }, Modifier.padding(horizontal = 20.dp, vertical = 8.dp), secondary = true) }
                if (r.topArtists.isNotEmpty()) item { SectionTitle("Artistes") }
                items(r.topArtists.take(5)) { a -> CardRow(a.name, "${a.plays} écoutes · ${a.minutes} min", a.pictureUrl ?: a.coverUrl, circle = true) { if (a.source != null && a.sourceId != null) nav.artist(a.source, a.sourceId) } }
                if (r.topTracks.isNotEmpty()) item { SectionTitle("Titres") }
                items(r.topTracks.take(5)) { t -> CardRow(t.name, "${t.subtitle ?: ""} · ${t.plays} écoutes", t.coverUrl) {} }
                if (r.topAlbums.isNotEmpty()) item { SectionTitle("Albums") }
                items(r.topAlbums.take(5)) { a -> CardRow(a.name, "${a.subtitle ?: ""} · ${a.plays} écoutes", a.coverUrl) { if (a.source != null && a.sourceId != null) nav.album(a.source, a.sourceId) } }
            }
        }
    }
}

@Composable
private fun Metric(value: String, label: String) = Column(horizontalAlignment = Alignment.CenterHorizontally) {
    Text(value, style = Typo.title, color = Color.White)
    Text(label, style = Typo.caption, color = Tone.secondary)
}

// MARK: - Playlists perso

@Composable
fun MyPlaylistsList(nav: Nav) {
    var refresh by remember { mutableStateOf(0) }
    val state by load(refresh) { SonaApi.playlists() }
    var creating by remember { mutableStateOf(false) }
    var importing by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize()) {
        Loaded(state) { list ->
            LazyColumn {
                item { PillButton("Nouvelle playlist", { creating = true }, Modifier.padding(horizontal = 20.dp, vertical = 8.dp), icon = Icons.Filled.Add, secondary = true) }
                item { PillButton("Importer depuis un lien", { importing = true }, Modifier.padding(horizontal = 20.dp, vertical = 4.dp), secondary = true) }
                items(list, key = { it.id }) { p ->
                    CardRow(p.name, buildString { append("${p.trackCount} titres"); if (p.importing) append(" · import ${p.importDone}/${p.importTotal ?: "?"}"); if (!p.mine) append(" · ${p.ownerName}") }, p.coverUrl ?: p.covers.firstOrNull()) { nav.userPlaylist(p.id) }
                }
            }
        }
    }
    if (importing) NameDialog("Importer (lien Spotify, Apple Music, Deezer, YouTube…)", "", { importing = false }) { url -> scope.launch { runCatching { SonaApi.importPlaylist(url) }; refresh++ } }
    if (creating) NameDialog("Nouvelle playlist", "", { creating = false }) { name -> scope.launch { runCatching { SonaApi.createPlaylist(name) }; refresh++ } }
}

@Composable
fun NameDialog(title: String, initial: String, onDismiss: () -> Unit, onOk: (String) -> Unit) {
    var text by remember { mutableStateOf(initial) }
    AlertDialog(onDismissRequest = onDismiss, containerColor = Color(0xFF1C1C1E), title = { Text(title, color = Color.White) },
        text = { OutlinedTextField(text, { text = it }, singleLine = true) },
        confirmButton = { TextButton({ if (text.isNotBlank()) { onOk(text.trim()); onDismiss() } }) { Text("OK") } },
        dismissButton = { TextButton(onDismiss) { Text("Annuler") } })
}

@Composable
fun UserPlaylistScreen(id: Int, nav: Nav) {
    var refresh by remember { mutableStateOf(0) }
    val state by load(id to refresh) { SonaApi.userPlaylist(id) }
    val scope = rememberCoroutineScope()
    Loaded(state) { p ->
        val tracks = p.tracks
        LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 24.dp)) {
            item {
                Column(Modifier.fillMaxWidth().padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Row(Modifier.fillMaxWidth()) { IconButton(nav.back) { Icon(Icons.Filled.Close, "Retour", tint = Color.White) } }
                    Artwork(p.coverUrl ?: p.covers.firstOrNull(), 220.dp, corner = 12.dp)
                    Text(p.name, style = Typo.title, color = Color.White, modifier = Modifier.padding(top = 12.dp))
                    Text("${p.trackCount} titres · ${p.visibilityLabel}", style = Typo.rowSubtitle, color = Tone.secondary)
                    Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        PillButton("Lecture", { PlayerManager.play(tracks, 0, p.name) }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow)
                        PillButton("Aléatoire", { PlayerManager.playShuffled(tracks, p.name) }, Modifier.weight(1f), icon = Icons.Filled.Shuffle, secondary = true)
                    }
                    if (p.origin != null && !p.importing) TextButton({ nav.open("import|${p.id}") }) { Text("Rapport d'import", color = Color.White) }
                    if (p.mine) TextButton({ scope.launch { runCatching { SonaApi.deletePlaylist(id) }; nav.back() } }) { Text("Supprimer la playlist", color = Tone.danger) }
                }
            }
            itemsIndexed(p.entries.orEmpty(), key = { _, e -> e.entryId }) { i, e ->
                TrackRow(e.track, { PlayerManager.play(tracks, i, p.name) }, onArtist = nav::artist, onAlbum = nav::album,
                    onRemove = if (p.editable) ({ scope.launch { runCatching { SonaApi.removeFromPlaylist(id, e.entryId) }; refresh++ } }) else null)
            }
        }
    }
}

/** « Ajouter à une playlist » : choix d'une playlist modifiable ou création d'une nouvelle. */
@Composable
fun AddToPlaylistDialog(tracks: List<Track>, onDismiss: () -> Unit) {
    val state by load(Unit) { SonaApi.playlists() }
    val scope = rememberCoroutineScope()
    var creating by remember { mutableStateOf(false) }
    if (creating) { NameDialog("Nouvelle playlist", "", onDismiss) { name -> scope.launch { runCatching { SonaApi.createPlaylist(name, tracks) } } }; return }
    AlertDialog(onDismissRequest = onDismiss, containerColor = Color(0xFF1C1C1E), title = { Text("Ajouter à une playlist", color = Color.White) },
        text = {
            Loaded(state) { list ->
                LazyColumn(Modifier.height(320.dp)) {
                    item { TextButton({ creating = true }) { Text("+ Nouvelle playlist") } }
                    items(list.filter { it.editable && !it.importing }) { p ->
                        Text(p.name, color = Color.White, modifier = Modifier.fillMaxWidth().clickable { scope.launch { runCatching { SonaApi.addToPlaylist(p.id, tracks) } }; onDismiss() }.padding(vertical = 12.dp))
                    }
                }
            }
        },
        confirmButton = {}, dismissButton = { TextButton(onDismiss) { Text("Fermer") } })
}

// MARK: - Réglages

@Composable
fun SettingsScreen(nav: Nav) {
    val scope = rememberCoroutineScope()
    val account = AuthManager.account
    var scrobble by remember { mutableStateOf(account?.scrobbleToLastfm ?: false) }
    var share by remember { mutableStateOf(account?.shareListening ?: true) }
    var quality by remember { mutableStateOf(PlayerManager.quality) }
    var autoplay by remember { mutableStateOf(Prefs.getBool("autoplay", true)) }
    val version by load(Unit) { runCatching { SonaApi.health().version }.getOrNull() }
    val qualities = listOf("lossless" to ("Lossless" to "Le fichier sans perte quand il existe"), "best" to ("Meilleure disponible" to "La meilleure qualité trouvée"), "standard" to ("Standard" to "Débit réduit, pour économiser les données"))
    var server by remember { mutableStateOf(Prefs.baseUrl) }
    LaunchedEffectOnce { runCatching { SonaApi.settings() }.getOrNull()?.let { quality = it.quality; PlayerManager.quality = it.quality } }
    LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 24.dp)) {
        item {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(nav.back) { Icon(Icons.Filled.Close, "Fermer", tint = Color.White) }
                Text("Réglages", style = Typo.largeTitle, color = Color.White)
            }
        }
        item {
            account?.let {
                Row(Modifier.padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
                    Artwork(it.avatarUrl, 56.dp, circle = true)
                    Column(Modifier.padding(start = 12.dp)) {
                        Text(it.name, style = Typo.headline, color = Color.White)
                        Text(if (it.isAdmin) "Admin · ${it.username}" else it.username, style = Typo.rowSubtitle, color = Tone.secondary)
                    }
                }
            }
        }
        item { LovedImportRow() }
        item { SettingsTitle("Plus") }
        item { LinkRow("Appareils (Sona Connect, TV)") { nav.open("devices") } }
        item { LinkRow("Mode voiture") { nav.open("car") } }
        item { LinkRow("Réveil musical") { nav.open("wake") } }
        item { LinkRow("Reconnaître un titre") { nav.open("recognize") } }
        item { LinkRow("Exclus") { nav.open("exclusives") } }
        item { LinkRow("Liens de partage") { nav.open("shares") } }
        item { LinkRow("Page « J'écoute » publique") { nav.open("public") } }
        if (account?.isAdmin == true) {
            item { LinkRow("Santé de la lecture") { nav.open("admin-streaming") } }
            item { LinkRow("Accès à l'app") { nav.open("admin-accounts") } }
        }
        item { SettingsTitle("Compte") }
        item { ToggleRow("Partager mon écoute avec mes amis", "Tes amis voient ce que tu écoutes en direct.", share) { share = it; scope.launch { runCatching { SonaApi.updateMe(shareListening = it) }.getOrNull()?.let(AuthManager::update) } } }
        item { ToggleRow("Envoyer mes écoutes sur Last.fm", "Chaque morceau écouté au moins à moitié est ajouté à ton profil Last.fm.", scrobble) { scrobble = it; scope.launch { runCatching { SonaApi.updateMe(scrobble = it) }.getOrNull()?.let(AuthManager::update) } } }
        item { SettingsTitle("Lecture") }
        items(qualities) { (id, label) ->
            Row(Modifier.fillMaxWidth().clickable { quality = id; PlayerManager.quality = id; scope.launch { runCatching { SonaApi.updateSettings(quality = id) } } }.padding(horizontal = 20.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                androidx.compose.material3.RadioButton(quality == id, { quality = id; PlayerManager.quality = id; scope.launch { runCatching { SonaApi.updateSettings(quality = id) } } })
                Column { Text(label.first, style = Typo.rowTitle, color = Color.White); Text(label.second, style = Typo.rowSubtitle, color = Tone.secondary) }
            }
        }
        item { ToggleRow("Lecture automatique", "Quand la file se termine, la radio du dernier titre continue.", autoplay) { autoplay = it; Prefs.putBool("autoplay", it); scope.launch { runCatching { SonaApi.updateSettings(autoplay = it) } } } }
        item { LocationToggle() }
        item { SettingsTitle("Notifications") }
        item { var v by remember { mutableStateOf(fr.trysona.sona.system.Notifs.recaps) }; ToggleRow("Récaps de la semaine et du mois", "Le lundi et le 1er du mois.", v) { v = it; fr.trysona.sona.system.Notifs.recaps = it } }
        item { var v by remember { mutableStateOf(fr.trysona.sona.system.Notifs.releases) }; ToggleRow("Nouvelles sorties de mes artistes", "Quand un artiste de ta bibliothèque sort un titre.", v) { v = it; fr.trysona.sona.system.Notifs.releases = it } }
        item { var v by remember { mutableStateOf(fr.trysona.sona.system.Notifs.friends) }; ToggleRow("Parties lancées par mes amis", "Une notification quand un ami lance une écoute ensemble (appli ouverte ou en lecture).", v) { v = it; fr.trysona.sona.system.Notifs.friends = it } }
        item { var v by remember { mutableStateOf(fr.trysona.sona.system.Notifs.dailyTrack) }; ToggleRow("Titre du jour", "Chaque matin vers 9 h 30.", v) { v = it; fr.trysona.sona.system.Notifs.dailyTrack = it } }
        item { SettingsTitle("Apparence") }
        item { var v by remember { mutableStateOf(Look.gtaEnabled) }; ToggleRow("Thème GTA VI", "Toute l'appli passe à Vice City quand un titre de GTA VI joue.", v) { v = it; Look.gtaEnabled = it } }
        item { var v by remember { mutableStateOf(Look.archiveEnabled) }; ToggleRow("Thème archive", "Monospace et noir bleuté pour les artistes à identités.", v) { v = it; Look.archiveEnabled = it } }
        item { SettingsTitle("Téléchargements") }
        item { var wifi by remember { mutableStateOf(fr.trysona.sona.player.DownloadManager.wifiOnly) }; ToggleRow("Télécharger en Wi-Fi uniquement", "Pas de téléchargement en données mobiles.", wifi) { wifi = it; fr.trysona.sona.player.DownloadManager.wifiOnly = it } }
        item { var v by remember { mutableStateOf(fr.trysona.sona.player.DownloadManager.smart) }; ToggleRow("Téléchargements intelligents", "À l'ouverture en Wi-Fi, ton Mix du jour est téléchargé d'avance.", v) { v = it; fr.trysona.sona.player.DownloadManager.smart = it } }
        item { SettingsTitle("Serveur") }
        item {
            Column(Modifier.padding(horizontal = 20.dp)) {
                OutlinedTextField(server, { server = it }, Modifier.fillMaxWidth(), singleLine = true, label = { Text("Adresse du serveur") })
                TextButton({ Prefs.baseUrl = server; scope.launch { AuthManager.refresh() } }) { Text("Enregistrer") }
                Text("Version du serveur : ${(version as? Load.Done)?.value ?: "…"}  ·  appli ${BuildConfig.VERSION_NAME}", style = Typo.caption, color = Tone.tertiary)
            }
        }
        item { PillButton("Se déconnecter", { scope.launch { AuthManager.signOut() } }, Modifier.padding(20.dp), secondary = true) }
    }
}

@Composable
private fun LaunchedEffectOnce(block: suspend () -> Unit) = androidx.compose.runtime.LaunchedEffect(Unit) { block() }

@Composable
private fun SettingsTitle(text: String) = Text(text.uppercase(), style = Typo.caption, color = Tone.tertiary, modifier = Modifier.padding(start = 20.dp, top = 20.dp, bottom = 4.dp))

@Composable
private fun ToggleRow(title: String, detail: String, value: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = Typo.rowTitle, color = Color.White)
            Text(detail, style = Typo.rowSubtitle, color = Tone.secondary)
        }
        Switch(value, onChange, colors = SwitchDefaults.colors(checkedTrackColor = Color.White, checkedThumbColor = Color.Black))
    }
}

// MARK: - Téléchargements

@Composable
fun DownloadsList(nav: Nav) {
    val s by fr.trysona.sona.player.DownloadManager.state.collectAsState()
    val tracks = s.items.map { it.track }
    LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
        item {
            Column(Modifier.padding(horizontal = 20.dp, vertical = 8.dp)) {
                Text("${tracks.size} titres · ${"%.1f".format(fr.trysona.sona.player.DownloadManager.totalBytes() / 1_048_576.0)} Mo", style = Typo.rowSubtitle, color = Tone.secondary)
                if (tracks.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.padding(top = 8.dp)) {
                    PillButton("Lecture", { PlayerManager.play(tracks, 0, "Téléchargés") }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow)
                    PillButton("Tout supprimer", { fr.trysona.sona.player.DownloadManager.removeAll() }, Modifier.weight(1f), secondary = true)
                }
            }
        }
        if (s.queue.isNotEmpty()) {
            item { SectionTitle("En attente") }
            items(s.queue) { t -> Text("${t.title} — ${s.failures[t.id] ?: if (s.activeId == t.id) "téléchargement…" else "en file"}", color = Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) }
        }
        itemsIndexed(tracks) { i, t -> TrackRow(t, { PlayerManager.play(tracks, i, "Téléchargés") }, onArtist = nav::artist, onAlbum = nav::album) }
    }
}

@Composable
private fun LinkRow(title: String, onClick: () -> Unit) = Text(title, style = Typo.rowTitle, color = Color.White, modifier = Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 20.dp, vertical = 14.dp))

@Composable
private fun LocationToggle() {
    val context = androidx.compose.ui.platform.LocalContext.current
    var on by remember { mutableStateOf(fr.trysona.sona.player.Scrobbler.mapPlays) }
    val permission = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { }
    ToggleRow("Placer mes écoutes sur la carte", "Lieu arrondi à ~1 km, jamais plus précis.", on) {
        on = it; fr.trysona.sona.player.Scrobbler.mapPlays = it
        if (it && androidx.core.content.ContextCompat.checkSelfPermission(context, android.Manifest.permission.ACCESS_COARSE_LOCATION) != android.content.pm.PackageManager.PERMISSION_GRANTED) permission.launch(android.Manifest.permission.ACCESS_COARSE_LOCATION)
    }
}
