package fr.sona.tv

import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Cast
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.Headset
import androidx.compose.material.icons.filled.Language
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PhoneIphone
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.Tv
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext

fun kindIcon(kind: String): ImageVector = when (kind) {
    "iphone" -> Icons.Filled.PhoneIphone
    "quest" -> Icons.Filled.Headset
    "tv" -> Icons.Filled.Tv
    "desktop" -> Icons.Filled.Computer
    else -> Icons.Filled.Language
}

// ── Fenêtre de saisie : un champ de texte + le clavier de la TV ──────────────────────────

/** Modifier un texte (nom de la TV, serveur) : le clavier de la TV s'ouvre tout seul. */
@Composable
fun TextEditDialog(title: String, hint: String, initial: String, onSave: (String) -> Unit, onDismiss: () -> Unit) {
    val look = LocalLook.current
    var text by remember { mutableStateOf(initial) }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) {
        delay(150)
        runCatching { focus.requestFocus() }
        keyboard?.show()
    }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Column(
            Modifier.width(640.dp).background(look.background, RoundedCornerShape(26.dp)).glass(26.dp, strong = true).padding(26.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SonaText(title, 26.sp, FontWeight.Bold, title = true)
            SonaText(hint, 16.sp, tone = 1)
            Box(
                Modifier.fillMaxWidth().height(58.dp).glass().border(2.dp, look.accent, RoundedCornerShape(look.corner)).padding(horizontal = 16.dp),
                Alignment.CenterStart,
            ) {
                BasicTextField(
                    value = text, onValueChange = { text = it }, singleLine = true,
                    textStyle = TextStyle(color = look.primary, fontSize = 20.sp, fontFamily = look.font),
                    cursorBrush = SolidColor(look.accent),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { onSave(text) }),
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                PillButton("Enregistrer", { onSave(text) })
                PillButton("Annuler", onDismiss, primary = false)
            }
        }
    }
}

// ── Connexion : « Autoriser » sur l'iPhone, le QR code en secours ───────────────────────

private fun qrBitmap(text: String, size: Int = 520): ImageBitmap {
    val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size, mapOf(EncodeHintType.MARGIN to 1))
    val pixels = IntArray(size * size) { i -> if (matrix[i % size, i / size]) AndroidColor.BLACK else AndroidColor.WHITE }
    return Bitmap.createBitmap(pixels, size, size, Bitmap.Config.ARGB_8888).asImageBitmap()
}

@Composable
fun LoginScreen() {
    val look = LocalLook.current
    var start by remember { mutableStateOf<DeviceStartOut?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var serverVersion by remember { mutableIntStateOf(0) }
    var editServer by remember { mutableStateOf(false) }
    LaunchedEffect(serverVersion) {
        start = null
        while (isActive) {
            try {
                val s = withContext(Dispatchers.IO) { Hub.api.deviceStart(Hub.settings.deviceName) }
                start = s
                error = null
                var waited = 0
                while (waited < s.expiresIn) {
                    val step = s.interval.coerceAtLeast(2)
                    delay(step * 1000L)
                    waited += step
                    val r = withContext(Dispatchers.IO) { Hub.api.devicePoll(s.deviceCode) }
                    if (r.status == "approved" && r.sessionToken != null) {
                        Hub.login(r.sessionToken)
                        return@LaunchedEffect
                    }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // Refus ou code expiré : on en demande un neuf.
                error = e.message
                delay(3000)
            }
        }
    }
    // Tout doit tenir sans défiler : une télécommande ne fait pas glisser l'écran (TV de 960 × 540 dp au plus juste).
    Box(Modifier.fillMaxSize().padding(horizontal = 48.dp, vertical = 20.dp), Alignment.Center) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            SonaText("Sona", 52.sp, FontWeight.ExtraBold, title = true, modifier = Modifier.reveal(0))
            SonaText("Ta musique, en clair — sur ta télé.", 20.sp, tone = 1, modifier = Modifier.reveal(1))
            Spacer(Modifier.height(6.dp))
            val s = start
            if (s == null) {
                CircularProgressIndicator(color = look.accent)
                error?.let { SonaText(it, 16.sp, tone = 2, align = TextAlign.Center) }
            } else {
                Row(
                    Modifier.glass(24.dp).reveal(2).padding(26.dp),
                    horizontalArrangement = Arrangement.spacedBy(36.dp), verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.width(500.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        SonaText("Connecte cette TV à ton compte", 24.sp, FontWeight.Bold, title = true)
                        Step(1, "Ouvre Sona sur ton téléphone ou sur le site, connecté à ton compte.")
                        Step(2, "Appuie sur Autoriser quand la demande « ${Hub.settings.deviceName} » apparaît.")
                        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                            StepNumber(3)
                            SonaText("Vérifie le code :", 18.sp, tone = 1)
                            SonaText(s.userCode, 36.sp, FontWeight.ExtraBold, tone = 3)
                        }
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            CircularProgressIndicator(Modifier.size(20.dp), color = look.accent, strokeWidth = 2.dp)
                            SonaText("En attente de ton autorisation…", 16.sp, tone = 1)
                        }
                    }
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        val bitmap = remember(s.verifyUrl) { qrBitmap(s.verifyUrl) }
                        Image(bitmap, "QR code de connexion", Modifier.size(190.dp).clip(RoundedCornerShape(12.dp)))
                        SonaText("Ou scanne ce code", 14.sp, tone = 2, align = TextAlign.Center, modifier = Modifier.width(190.dp))
                    }
                }
            }
            Spacer(Modifier.height(6.dp))
            PillButton("Changer de serveur", { editServer = true }, Modifier.height(46.dp), primary = false)
        }
    }
    if (editServer) {
        TextEditDialog(
            title = "Serveur Sona", hint = "L'adresse de ton serveur, avec https:// (laisse celle-ci si tu ne sais pas).",
            initial = Hub.settings.server,
            onSave = { Hub.settings.server = it; editServer = false; serverVersion++ },
            onDismiss = { editServer = false },
        )
    }
}

@Composable
private fun StepNumber(n: Int) {
    val look = LocalLook.current
    Box(Modifier.size(30.dp).clip(RoundedCornerShape(50)).background(look.surfaceStrong), Alignment.Center) {
        SonaText("$n", 16.sp, FontWeight.Bold)
    }
}

@Composable
private fun Step(n: Int, text: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.Top) {
        StepNumber(n)
        SonaText(text, 18.sp, tone = 1, modifier = Modifier.weight(1f))
    }
}

// ── Appareils (Sona Connect) ─────────────────────────────────────────────────────────────

@Composable
fun DevicesScreen() {
    val look = LocalLook.current
    val devices by Hub.devices.collectAsState()
    val active by Hub.activeDeviceId.collectAsState()
    val session by Hub.session.collectAsState()
    val me = Hub.settings.deviceId
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 8.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item {
            PageTitle(
                "Appareils",
                "Sona Connect : tous tes appareils se voient. Pilote la musique d'ici, ou lance-la depuis ton téléphone ou le site.",
                Modifier.reveal(0),
            )
        }
        val s = session
        if (s != null && s.deviceId != me && s.track != null) {
            item {
                Row(Modifier.fillMaxWidth().glass(strong = true).padding(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    Cover(s.track.coverUrl, Modifier.size(76.dp))
                    Column(Modifier.weight(1f)) {
                        SonaText("Reprendre ici", 16.sp, FontWeight.Bold, tone = 3)
                        SonaText("${s.track.title} — ${s.track.artist}", 20.sp, FontWeight.SemiBold, maxLines = 1)
                        SonaText("Sur ${s.deviceName}", 15.sp, tone = 1)
                    }
                    PillButton("Écouter ici", { Hub.remote(me, "transfer") }, icon = Icons.Filled.Cast)
                }
            }
        }
        if (devices.isEmpty()) {
            item { SonaText("Aucun appareil connecté pour l'instant.", 18.sp, tone = 2) }
        }
        items(devices, key = { it.id }) { d ->
            Row(Modifier.fillMaxWidth().glass().padding(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Icon(kindIcon(d.kind), null, tint = if (d.id == active) look.accent else look.secondary, modifier = Modifier.size(40.dp))
                Column(Modifier.weight(1f)) {
                    SonaText(if (d.isMe) "${d.name} (cette TV)" else d.name, 20.sp, FontWeight.SemiBold, maxLines = 1)
                    SonaText(
                        d.track?.let { "${if (d.playing) "En lecture" else "En pause"} · ${it.title} — ${it.artist}" } ?: "Rien en lecture",
                        16.sp, tone = 1, maxLines = 1,
                    )
                }
                if (!d.isMe && d.track != null) {
                    TvIconButton(if (d.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, "Lecture / pause", { Hub.remote(d.id, if (d.playing) "pause" else "play") })
                    TvIconButton(Icons.Filled.SkipNext, "Suivant", { Hub.remote(d.id, "next") })
                }
            }
        }
    }
}

// ── Réglages ─────────────────────────────────────────────────────────────────────────────

/** Une ligne de réglage : le nom, sa valeur actuelle, OK pour la changer. */
@Composable
private fun SettingRow(label: String, value: String, hint: String? = null, onClick: () -> Unit) {
    val look = LocalLook.current
    Row(
        Modifier
            .fillMaxWidth()
            .pressable(RoundedCornerShape(look.corner), focusScale = 1.015f, onClick = onClick)
            .glass()
            .padding(horizontal = 20.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.weight(1f)) {
            SonaText(label, 19.sp, FontWeight.SemiBold)
            if (hint != null) SonaText(hint, 14.sp, tone = 1)
        }
        SonaText(value, 18.sp, tone = 3, maxLines = 1)
    }
}

@Composable
fun SettingsScreen() {
    val look = LocalLook.current
    val theme by Hub.theme.collectAsState()
    val keepScreenOn by Hub.keepScreenOn.collectAsState()
    var name by remember { mutableStateOf(Hub.settings.deviceName) }
    var server by remember { mutableStateOf(Hub.settings.server) }
    var editing by remember { mutableStateOf<String?>(null) }
    val version = remember {
        runCatching { Hub.app.packageManager.getPackageInfo(Hub.app.packageName, 0).versionName }.getOrNull().orEmpty()
    }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        PageTitle("Réglages", modifier = Modifier.reveal(0))

        SectionHeader("Apparence")
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
            ThemeId.entries.forEach { id ->
                val l = lookFor(id)
                val on = id == theme
                Column(
                    Modifier
                        .weight(1f)
                        .pressable(RoundedCornerShape(18.dp)) { Hub.setTheme(id) }
                        .clip(RoundedCornerShape(18.dp))
                        .border(if (on) 3.dp else 1.dp, if (on) look.accent else look.separator, RoundedCornerShape(18.dp)),
                ) {
                    Box(
                        Modifier.fillMaxWidth().height(100.dp)
                            .then(if (l.backgroundBrush != null) Modifier.background(l.backgroundBrush) else Modifier.background(l.background)),
                        Alignment.Center,
                    ) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.size(34.dp).clip(RoundedCornerShape(l.corner.coerceAtMost(10.dp))).background(l.surfaceStrong))
                            Box(Modifier.size(width = 70.dp, height = 12.dp).clip(RoundedCornerShape(50)).background(l.accent))
                        }
                    }
                    Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        SonaText(id.label, 19.sp, FontWeight.Bold)
                        SonaText(id.hint, 14.sp, tone = 1, maxLines = 3)
                    }
                }
            }
        }

        SectionHeader("Cette TV")
        SettingRow("Nom dans Sona Connect", name, "Comment cette TV s'appelle dans la liste de tes appareils.") { editing = "name" }
        SettingRow("Serveur Sona", server.removePrefix("https://"), "Sauf si tu as ton propre serveur, ne change rien.") { editing = "server" }
        SettingRow(
            "Écran allumé pendant la lecture", if (keepScreenOn) "Activé" else "Désactivé",
            "Évite l'économiseur d'écran : les paroles restent à l'écran tant que la musique joue.",
        ) { Hub.setKeepScreenOn(!keepScreenOn) }

        SectionHeader("Compte")
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            PillButton("Se déconnecter", { Hub.logout() }, primary = false)
        }
        SonaText("Sona pour Android TV${if (version.isNotBlank()) " · $version" else ""}", 14.sp, tone = 2, modifier = Modifier.padding(top = 8.dp))
        Spacer(Modifier.height(24.dp))
    }
    when (editing) {
        "name" -> TextEditDialog(
            title = "Nom de la TV", hint = "Par exemple « Télé du salon ».", initial = name,
            onSave = { Hub.settings.deviceName = it; name = Hub.settings.deviceName; editing = null },
            onDismiss = { editing = null },
        )
        "server" -> TextEditDialog(
            title = "Serveur Sona", hint = "L'adresse de ton serveur, avec https://. Il faudra te reconnecter si tu la changes.", initial = server,
            onSave = { Hub.settings.server = it; server = Hub.settings.server; editing = null },
            onDismiss = { editing = null },
        )
    }
}
