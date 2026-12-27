package fr.trysona.sona.ui

import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.size
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Map
import androidx.compose.material.icons.rounded.ChevronLeft
import androidx.compose.material.icons.rounded.ChevronRight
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
import androidx.compose.material.icons.filled.Explore
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import fr.trysona.sona.net.updateSosie
import fr.trysona.sona.net.sonadumpInfo
import fr.trysona.sona.net.userPlaylist
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// MARK: - Amis

@Composable
fun FriendsScreen(nav: Nav) {
    val state by load(Unit) { SonaApi.friends() }
    Column(Modifier.fillMaxSize()) {
        PageTitleBar("Amis", nav)
        Loaded(state) { friends ->
            if (friends.isEmpty()) EmptyState("Pas encore d'amis", "Tes amis apparaissent ici avec ce qu'ils écoutent en direct.")
            else LazyColumn(contentPadding = PaddingValues(horizontal = 20.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                // Ceux qui écoutent en ce moment passent devant.
                itemsIndexed(friends.sortedByDescending { it.nowPlaying != null }, key = { _, f -> f.accountId }) { i, f -> Box(Modifier.animateItem().reveal(i)) { FriendCard(f) { nav.friend(f.accountId) } } }
            }
        }
    }
}

@Composable
private fun FriendCard(f: fr.trysona.sona.net.Friend, onClick: () -> Unit) {
    val live = f.nowPlaying?.track
    val title = live?.title?.let { fr.trysona.sona.net.FeatSplit.split(it).first.ifEmpty { it } } ?: f.lastPlay?.title
    val artist = live?.artist ?: f.lastPlay?.artist
    val cover = live?.coverUrl ?: f.lastPlay?.coverUrl
    Row(Modifier.fillMaxWidth().pressable(scale = 0.98f, onClick = onClick).background(Tone.surface, RoundedCornerShape(16.dp)).padding(14.dp), verticalAlignment = Alignment.CenterVertically) {
        Artwork(f.avatarUrl, 52.dp, circle = true)
        Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(f.name, style = Typo.headline, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                if (live != null) EqualizerBars(true, Modifier.padding(start = 8.dp).size(13.dp), Color(0xFF4ADE80))
            }
            Text(if (title == null) "Rien d'écouté récemment" else "$title · $artist", style = Typo.rowSubtitle, color = if (live != null) Color.White else Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (cover != null) Artwork(cover, 48.dp)
    }
}

@Composable
fun FriendScreen(id: Int, nav: Nav) {
    val state by load(id) { SonaApi.friend(id) }
    Loaded(state) { f ->
        LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 16.dp)) {
            item {
                Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    CircleButton(Icons.AutoMirrored.Rounded.ArrowBack, "Retour", nav.back, Modifier.padding(end = 12.dp))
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
                items(list.take(5)) { a -> CardRow(a.name, nb(a.plays, "écoute"), a.coverUrl, circle = true) { if (a.source != null && a.sourceId != null) nav.artist(a.source, a.sourceId) } }
            }
            f.recent?.mapNotNull { it.track }?.takeIf { it.isNotEmpty() }?.let { tracks ->
                item { SectionTitle("Écoutes récentes") }
                itemsIndexed(tracks.take(15)) { i, t -> TrackRow(t, { PlayerManager.play(tracks, i, f.name) }, onArtist = nav::artist, onAlbum = nav::album) }
            }
            f.playlists?.takeIf { it.isNotEmpty() }?.let { list ->
                item { SectionTitle("Playlists") }
                items(list) { p -> CardRow(p.name, nb(p.trackCount, "titre"), p.coverUrl ?: p.covers.firstOrNull()) { nav.userPlaylist(p.id) } }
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
    // Serveur pas à jour ou hors saison : pas de carte.
    val dump by load(Unit) { runCatching { SonaApi.sonadumpInfo() }.getOrNull()?.takeIf { it.available } }
    Column(Modifier.fillMaxSize()) {
        BackHeader("Stats", nav.back) { CircleButton(Icons.Rounded.Map, "Carte d'écoute", { nav.open("map") }) }
        Pills(periods, period) { period = it; offset = 0 }
        (dump as? Load.Done)?.value?.let { d -> SonadumpEntry(d) { nav.open("recap|year|${d.offset}") } }
        Loaded(state) { r ->
            LazyColumn(contentPadding = PaddingValues(bottom = 32.dp)) {
                item {
                    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        if (period != "all") CircleButton(Icons.Rounded.ChevronLeft, "Période précédente", { offset-- }, size = 40.dp)
                        Text(r.label, Modifier.weight(1f), style = Typo.headline, color = Color.White, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
                        if (period != "all") CircleButton(Icons.Rounded.ChevronRight, "Période suivante", { if (offset < 0) offset++ }, size = 40.dp, tint = if (offset < 0) Color.White else Tone.tertiary)
                    }
                    Column(Modifier.reveal(1).padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { Metric("${r.minutes}", "minutes", Modifier.weight(1f)); Metric("${r.plays}", "écoutes", Modifier.weight(1f)) }
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { Metric("${r.artists}", "artistes", Modifier.weight(1f)); Metric("${r.streakDays}", "jours d'affilée", Modifier.weight(1f)) }
                    }
                    if (r.timeline.size > 1) Timeline(r.timeline)
                }
                if (period != "day") item { PillButton("Voir mon récap", { nav.open("recap|$period|$offset") }, Modifier.padding(horizontal = 20.dp, vertical = 12.dp)) }
                if (r.topArtists.isNotEmpty()) item { SectionTitle("Artistes") }
                itemsIndexed(r.topArtists.take(5)) { i, a -> Ranked(i + 1, a.name, "${nb(a.plays, "écoute")} · ${a.minutes} min", a.pictureUrl ?: a.coverUrl, true) { if (a.source != null && a.sourceId != null) nav.artist(a.source, a.sourceId) } }
                if (r.topTracks.isNotEmpty()) item { SectionTitle("Titres") }
                itemsIndexed(r.topTracks.take(5)) { i, t -> Ranked(i + 1, t.name, "${t.subtitle ?: ""} · ${nb(t.plays, "écoute")}", t.coverUrl, false) {} }
                if (r.topAlbums.isNotEmpty()) item { SectionTitle("Albums") }
                itemsIndexed(r.topAlbums.take(5)) { i, a -> Ranked(i + 1, a.name, "${a.subtitle ?: ""} · ${nb(a.plays, "écoute")}", a.coverUrl, false) { if (a.source != null && a.sourceId != null) nav.album(a.source, a.sourceId) } }
            }
        }
    }
}

@Composable
private fun Metric(value: String, label: String, modifier: Modifier) = Column(modifier.background(Tone.surface, RoundedCornerShape(16.dp)).padding(16.dp)) {
    // Le chiffre monte depuis zéro à l'apparition, puis glisse d'une période à l'autre.
    var shown by remember { mutableStateOf(false) }
    androidx.compose.runtime.LaunchedEffect(Unit) { shown = true }
    val number = value.toIntOrNull() ?: 0
    val count by androidx.compose.animation.core.animateIntAsState(if (shown) number else 0, androidx.compose.animation.core.tween(1200, easing = androidx.compose.animation.core.EaseOut), label = "count")
    Text("$count", style = Typo.largeTitle.copy(fontFeatureSettings = "tnum"), fontFamily = DisplayFamily, color = Color.White, maxLines = 1)
    Text(label, style = Typo.rowSubtitle, color = Tone.secondary)
}

/** Minutes écoutées au fil de la période. */
@Composable
private fun Timeline(buckets: List<fr.trysona.sona.net.StatBucket>) {
    val max = buckets.maxOf { it.minutes }.coerceAtLeast(1)
    val grow = remember(buckets) { androidx.compose.animation.core.Animatable(0f) }
    androidx.compose.runtime.LaunchedEffect(buckets) { kotlinx.coroutines.delay(100); grow.animateTo(1f, Motion.smooth()) }
    Column(Modifier.reveal(2).padding(horizontal = 20.dp).padding(top = 20.dp).semantics(mergeDescendants = true) { contentDescription = "Minutes écoutées : " + buckets.joinToString { "${it.label} ${it.minutes}" } }) {
        Row(Modifier.fillMaxWidth().height(110.dp), horizontalArrangement = Arrangement.spacedBy(if (buckets.size > 14) 2.dp else 6.dp), verticalAlignment = Alignment.Bottom) {
            buckets.forEach { b -> Box(Modifier.weight(1f).fillMaxHeight(((b.minutes.toFloat() / max) * grow.value).coerceIn(0.03f, 1f)).background(if (b.minutes == max) Color.White else Color.White.copy(alpha = 0.28f), RoundedCornerShape(4.dp))) }
        }
        Row(Modifier.fillMaxWidth().padding(top = 6.dp), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(buckets.first().label, style = Typo.caption, color = Tone.tertiary)
            Text(buckets.last().label, style = Typo.caption, color = Tone.tertiary)
        }
    }
}

@Composable
private fun Ranked(rank: Int, title: String, subtitle: String, imageUrl: String?, circle: Boolean, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().reveal(rank + 2).clickable(onClick = onClick).padding(horizontal = 20.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text("$rank", style = Typo.title, fontFamily = DisplayFamily, color = if (rank == 1) Color.White else Tone.tertiary, modifier = Modifier.width(32.dp))
        Artwork(imageUrl, 52.dp, circle = circle)
        Column(Modifier.weight(1f).padding(start = 14.dp)) {
            Text(title, style = Typo.rowTitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(subtitle, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

// MARK: - Playlists perso

@Composable
fun MyPlaylistsList(nav: Nav) {
    var refresh by remember { mutableStateOf(0) }
    val state by loadKeeping(Unit, refresh) { SonaApi.playlists() }
    // Import en cours : l'avancement se met à jour tout seul.
    val following = (state as? Load.Done)?.value?.any { it.importing } == true
    LaunchedEffect(following) { while (following) { delay(2000); refresh++ } }
    var creating by remember { mutableStateOf(false) }
    var importing by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize()) {
        Loaded(state) { list ->
            LazyColumn {
                item { PillButton("Nouvelle playlist", { creating = true }, Modifier.padding(horizontal = 20.dp, vertical = 8.dp), icon = Icons.Filled.Add, secondary = true) }
                item { PillButton("Importer depuis un lien", { importing = true }, Modifier.padding(horizontal = 20.dp, vertical = 4.dp), secondary = true) }
                items(list, key = { it.id }) { p ->
                    CardRow(p.name, zoomKey = "mine:${p.id}", subtitle = buildString { append(nb(p.trackCount, "titre")); if (p.importing) append(" · import ${p.importDone}/${p.importTotal ?: "?"}"); if (!p.mine) append(" · ${p.ownerName}") }, imageUrl = p.coverUrl ?: p.covers.firstOrNull()) { nav.userPlaylist(p.id) }
                }
            }
        }
    }
    if (importing) ImportDialog({ importing = false }) { importing = false; refresh++; nav.userPlaylist(it.id) }
    if (creating) NameDialog("Nouvelle playlist", "", { creating = false }) { name -> scope.launch { runCatching { SonaApi.createPlaylist(name) }; refresh++ } }
}

/** Import depuis un lien : le serveur lit la playlist avant de la créer ; s'il n'y arrive pas, la raison s'affiche ici et rien n'est créé. */
@Composable
private fun ImportDialog(onDismiss: () -> Unit, onStarted: (UserPlaylist) -> Unit) {
    var link by remember { mutableStateOf("") }
    var sending by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    AlertDialog(
        onDismissRequest = { if (!sending) onDismiss() }, containerColor = Color(0xFF1C1C1E), title = { Text("Importer une playlist", color = Color.White) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Colle le lien d'une playlist publique Spotify, Apple Music, Deezer ou YouTube.", style = Typo.rowSubtitle, color = Tone.secondary)
                OutlinedTextField(link, { link = it; error = null }, enabled = !sending, singleLine = true, isError = error != null)
                when {
                    sending -> Text("Lecture de la playlist…", style = Typo.rowSubtitle, color = Tone.secondary)
                    error != null -> Text(error!!, style = Typo.rowSubtitle, color = Tone.danger)
                }
            }
        },
        confirmButton = {
            TextButton({
                sending = true; error = null
                scope.launch {
                    try { onStarted(SonaApi.importPlaylist(link.trim())) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (e: Exception) { error = e.message ?: "L'import n'a pas marché." } finally { sending = false }
                }
            }, enabled = !sending && link.isNotBlank()) { Text(if (error == null) "Importer" else "Réessayer") }
        },
        dismissButton = { TextButton(onDismiss, enabled = !sending) { Text("Annuler") } },
    )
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
    val state by loadKeeping(id, refresh) { SonaApi.userPlaylist(id) }
    val following = (state as? Load.Done)?.value?.importing == true
    LaunchedEffect(following) { while (following) { delay(1500); refresh++ } }
    val scope = rememberCoroutineScope()
    Loaded(state) { p ->
        val tracks = p.tracks
        AnnounceTop(tracks)
        LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 24.dp)) {
            item {
                Column(Modifier.fillMaxWidth().padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Row(Modifier.fillMaxWidth().padding(bottom = 12.dp)) { CircleButton(Icons.AutoMirrored.Rounded.ArrowBack, "Retour", nav.back); Spacer(Modifier.weight(1f)); PinButton(fr.trysona.sona.player.Pin.mine(p.id, p.name, p.coverUrl ?: p.covers.firstOrNull())) }
                    Artwork(p.coverUrl ?: p.covers.firstOrNull(), 220.dp, corner = 12.dp)
                    Text(p.name, style = Typo.title, color = Color.White, modifier = Modifier.padding(top = 12.dp))
                    Text("${nb(p.trackCount, "titre")} · ${p.visibilityLabel}", style = Typo.rowSubtitle, color = Tone.secondary)
                    Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        PillButton("Lecture", { PlayerManager.play(tracks, 0, p.name) }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow)
                        PillButton("Aléatoire", { PlayerManager.playShuffled(tracks, p.name) }, Modifier.weight(1f), icon = Icons.Filled.Shuffle, secondary = true)
                    }
                    if (p.origin != null && !p.importing) TextButton({ nav.open("import|${p.id}") }) { Text("Rapport d'import", color = Color.White) }
                    if (p.mine) TextButton({ scope.launch { runCatching { SonaApi.deletePlaylist(id) }; nav.back() } }) { Text("Supprimer la playlist", color = Tone.danger) }
                }
            }
            if (p.importing) item {
                Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp)) {
                    val total = p.importTotal
                    Text(if (total != null) "Import en cours… ${p.importDone} / $total titres" else "Import en cours…", style = Typo.rowSubtitle, color = Tone.secondary)
                    if (total != null && total > 0) LinearProgressIndicator({ (p.importDone.toFloat() / total).coerceIn(0f, 1f) }, Modifier.fillMaxWidth(), color = Color.White, trackColor = Tone.surfaceStrong)
                    else LinearProgressIndicator(Modifier.fillMaxWidth(), color = Color.White, trackColor = Tone.surfaceStrong)
                }
            } else p.importError?.let { reason ->
                item { Text(reason, style = Typo.rowSubtitle, color = if (p.importFailed) Tone.danger else Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp)) }
            }
            if (!p.importing && !p.importFailed && p.entries.isNullOrEmpty()) item {
                Text("Playlist vide : ajoute des titres depuis le lecteur ou d'un appui long sur un titre.", style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp, vertical = 16.dp))
            }
            itemsIndexed(p.entries.orEmpty(), key = { _, e -> e.entryId }) { i, e ->
                TrackRow(e.track, { PlayerManager.play(tracks, i, p.name) }, onArtist = nav::artist, onAlbum = nav::album,
                    onRemove = if (p.editable) ({ scope.launch { runCatching { SonaApi.removeFromPlaylist(id, e.entryId) }; refresh++ } }) else null)
            }
        }
    }
}

/** Enregistre et dit ce qu'il en est : l'ajout continue même si la feuille est déjà refermée. */
private fun savePlaylist(name: String, onDismiss: () -> Unit, action: suspend () -> Unit) {
    onDismiss()
    kotlinx.coroutines.MainScope().launch { runCatching { action() }.onSuccess { PlayerManager.say("Ajouté à « $name »") }.onFailure { PlayerManager.say(it.message ?: "Impossible pour le moment.") } }
}

/** « Ajouter à une playlist » : choix d'une playlist modifiable ou création d'une nouvelle. */
@Composable
fun AddToPlaylistDialog(tracks: List<Track>, onDismiss: () -> Unit) {
    val state by load(Unit) { SonaApi.playlists() }
    var creating by remember { mutableStateOf(false) }
    if (creating) { NameDialog("Nouvelle playlist", "", onDismiss) { name -> savePlaylist(name, onDismiss) { SonaApi.createPlaylist(name, tracks) } }; return }
    AlertDialog(onDismissRequest = onDismiss, containerColor = Color(0xFF1C1C1E), title = { Text("Ajouter à une playlist", color = Color.White) },
        text = {
            Loaded(state) { list ->
                LazyColumn(Modifier.height(320.dp)) {
                    item { TextButton({ creating = true }) { Text("+ Nouvelle playlist") } }
                    items(list.filter { it.editable && !it.importing }) { p ->
                        Text(p.name, color = Color.White, modifier = Modifier.fillMaxWidth().clickable { savePlaylist(p.name, onDismiss) { SonaApi.addToPlaylist(p.id, tracks) } }.padding(vertical = 12.dp))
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
    var sosie by remember { mutableStateOf<Boolean?>(null) }
    var sosieLocation by remember { mutableStateOf(false) }
    // L'interrupteur suit la réponse du serveur : un échec le remet en place.
    fun saveSosie(enabled: Boolean? = null, showLocation: Boolean? = null) = scope.launch {
        val saved = runCatching { SonaApi.updateSosie(enabled, showLocation) }.getOrNull() ?: runCatching { SonaApi.settings() }.getOrNull()
        saved?.let { sosie = it.sosieEnabled; sosieLocation = it.sosieShowLocation == true }
    }
    LaunchedEffectOnce { runCatching { SonaApi.settings() }.getOrNull()?.let { quality = it.quality; PlayerManager.quality = it.quality; sosie = it.sosieEnabled; sosieLocation = it.sosieShowLocation == true } }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp)) {
        item { BackHeader("Réglages", nav.back) }
        item {
            account?.let {
                Row(Modifier.padding(horizontal = 20.dp, vertical = 8.dp).fillMaxWidth().background(Tone.surface, RoundedCornerShape(16.dp)).padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Artwork(it.avatarUrl, 56.dp, circle = true)
                    Column(Modifier.padding(start = 12.dp)) {
                        Text(it.name, style = Typo.headline, color = Color.White)
                        Text(it.kindLabel, style = Typo.rowSubtitle, color = Tone.secondary)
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
        item { LinkRow("Liens de partage") { nav.open("shares") } }
        item { LinkRow("Page « J'écoute » publique") { nav.open("public") } }
        if (account?.managesPlayback == true) {
            item { LinkRow("Santé de la lecture") { nav.open("admin-streaming") } }
        }
        item { SettingsTitle("Compte") }
        item { ToggleRow("Partager mon écoute avec mes amis", "Tes amis voient ce que tu écoutes en direct.", share) { share = it; scope.launch { runCatching { SonaApi.updateMe(shareListening = it) }.getOrNull()?.let(AuthManager::update) } } }
        item { ToggleRow("Envoyer mes écoutes sur Last.fm", "Chaque morceau écouté au moins à moitié est ajouté à ton profil Last.fm.", scrobble) { scrobble = it; scope.launch { runCatching { SonaApi.updateMe(scrobble = it) }.getOrNull()?.let(AuthManager::update) } } }
        sosie?.let { on ->
            item { ToggleRow("Trouver mon sosie musical", "Ton pourcentage de goûts en commun est comparé à d’autres utilisateurs qui ont aussi activé l’option. Jamais d’adresse, jamais ton pseudo sans ton accord.", on) { sosie = it; saveSosie(enabled = it) } }
            if (on) item { ToggleRow("Montrer ma ville approximative à mon sosie", "Seulement à ton sosie, et seulement s’il a activé l’option lui aussi.", sosieLocation) { sosieLocation = it; saveSosie(showLocation = it) } }
        }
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
        if (!BuildConfig.TRIAL) item { UpdateRow() }
        item { PillButton("Se déconnecter", { scope.launch { AuthManager.signOut() } }, Modifier.padding(20.dp), secondary = true) }
    }
}

@Composable
private fun LaunchedEffectOnce(block: suspend () -> Unit) = androidx.compose.runtime.LaunchedEffect(Unit) { block() }

@Composable
private fun SettingsTitle(text: String) = SectionTitle(text)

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
                Text("${nb(tracks.size, "titre")} · ${"%.1f".format(fr.trysona.sona.player.DownloadManager.totalBytes() / 1_048_576.0)} Mo", style = Typo.rowSubtitle, color = Tone.secondary)
                if (tracks.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.padding(top = 8.dp)) {
                    PillButton("Lecture", { PlayerManager.play(tracks, 0, "Téléchargés") }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow)
                    PillButton("Tout supprimer", { fr.trysona.sona.player.DownloadManager.removeAll() }, Modifier.weight(1f), secondary = true)
                }
            }
        }
        if (s.queue.isNotEmpty()) {
            item { SectionTitle("En attente") }
            items(s.queue) { t -> Text("${t.shownTitle} — ${s.failures[t.id] ?: if (s.activeId == t.id) "téléchargement…" else "en file"}", color = Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) }
        }
        itemsIndexed(tracks) { i, t -> TrackRow(t, { PlayerManager.play(tracks, i, "Téléchargés") }, onArtist = nav::artist, onAlbum = nav::album) }
    }
}

@Composable
private fun LinkRow(title: String, onClick: () -> Unit) = Row(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 20.dp, vertical = 15.dp), verticalAlignment = Alignment.CenterVertically) {
    Text(title, style = Typo.rowTitle, color = Color.White, modifier = Modifier.weight(1f))
    Icon(Icons.Rounded.ChevronRight, null, tint = Tone.tertiary)
}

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
