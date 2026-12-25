package fr.trysona.sona.ui

import android.graphics.Paint
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Visibility
import androidx.compose.material.icons.filled.VisibilityOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.R
import kotlin.math.pow

// Les pièces de l'écran de connexion (Login.kt), les mêmes que sur iPhone (`LoginParts.swift`).

/** Bricolage Grotesque, la police de Sona sur iPhone, Windows et le site (licence OFL : res/raw/ofl_bricolage.txt). */
val Bricolage = FontFamily(
    Font(R.font.bricolage_medium, FontWeight.Medium),
    Font(R.font.bricolage_semibold, FontWeight.SemiBold),
    Font(R.font.bricolage_extrabold, FontWeight.ExtraBold),
)

object LoginType {
    val button = TextStyle(fontFamily = Bricolage, fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
    val body = TextStyle(fontFamily = Bricolage, fontWeight = FontWeight.Medium, fontSize = 16.sp, lineHeight = 22.sp)
    val tagline = TextStyle(fontFamily = Bricolage, fontWeight = FontWeight.Medium, fontSize = 19.sp)
    val small = TextStyle(fontFamily = Bricolage, fontWeight = FontWeight.Medium, fontSize = 14.sp, lineHeight = 19.sp)
    val legal = TextStyle(fontFamily = Bricolage, fontWeight = FontWeight.SemiBold, fontSize = 12.sp, lineHeight = 17.sp)
}

private val round = RoundedCornerShape(16.dp)

/** Un titre qui s'écrit lettre par lettre : chacune monte à sa place. En dégradé, comme `v3Title`. */
@Composable
fun LoginTitle(text: String, size: Int, shown: Boolean = true, modifier: Modifier = Modifier) {
    val still = reduceMotion()
    val progress = remember(text) { Animatable(0f) }
    LaunchedEffect(text, shown) { if (shown) if (still) progress.snapTo(1f) else progress.animateTo(1f, tween(350 + text.length * 50, easing = LinearEasing)) }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    val veil = remember { Paint() }
    Text(
        text, maxLines = 1, softWrap = false, onTextLayout = { layout = it },
        style = TextStyle(
            brush = Brush.verticalGradient(0f to Color.White, 0.52f to Color.White.copy(alpha = 0.68f), 1f to Color.White),
            fontFamily = Bricolage, fontWeight = FontWeight.ExtraBold, fontSize = size.sp, lineHeight = size.sp, letterSpacing = (-size * 0.05f).sp,
        ),
        modifier = modifier.semantics { heading() }.drawWithContent {
            val lines = layout
            if (progress.value >= 1f || lines == null) { if (progress.value > 0f) drawContent(); return@drawWithContent }
            for (i in text.indices) {
                val p = ((progress.value * (text.length + 5) - i) / 5f).coerceIn(0f, 1f)
                if (p == 0f) continue
                val out = 1f - (1f - (1f - p).pow(3))
                val box = lines.getBoundingBox(i)
                veil.alpha = (255 * (1f - out)).toInt()
                val native = drawContext.canvas.nativeCanvas
                translate(top = out * box.height * 0.35f) {
                    native.saveLayer(box.left, box.top - box.height, box.right, box.bottom + box.height, veil)
                    clipRect(box.left, box.top - box.height, box.right, box.bottom + box.height) { this@drawWithContent.drawContent() }
                    native.restore()
                }
            }
        },
    )
}

/** Entrée en cascade : flou (Android 12 et plus), fondu et montée, décalés par rang. */
fun Modifier.enter(index: Int, shown: Boolean): Modifier = composed {
    val still = reduceMotion()
    val k = remember { Animatable(0f) }
    LaunchedEffect(shown) {
        if (!shown) return@LaunchedEffect
        if (still) { k.snapTo(1f); return@LaunchedEffect }
        kotlinx.coroutines.delay(index * 70L)
        k.animateTo(1f, spring(dampingRatio = 0.82f, stiffness = 110f))
    }
    graphicsLayer {
        val left = 1f - k.value
        alpha = k.value.coerceIn(0f, 1f)
        translationY = left * 26.dp.toPx()
        renderEffect = if (left > 0.03f && android.os.Build.VERSION.SDK_INT >= 31) (left * 8.dp.toPx()).let { BlurEffect(it, it, TileMode.Decal) } else null
    }
}

/** Secoue de gauche à droite à chaque changement de [trigger] (adresse ou code refusé). */
fun Modifier.shake(trigger: Int): Modifier = composed {
    val x = remember { Animatable(0f) }
    LaunchedEffect(trigger) { if (trigger > 0) x.animateTo(0f, keyframes { durationMillis = 420; -10f at 60; 9f at 140; -6f at 220; 3f at 310 }) }
    graphicsLayer { translationX = x.value.dp.toPx() }
}

/** Bouton de l'écran de connexion : plein (blanc) ou translucide, avec le logo de la plateforme ou un symbole. */
@Composable
fun LoginButton(
    title: String, onClick: () -> Unit, modifier: Modifier = Modifier, @DrawableRes logo: Int? = null, icon: ImageVector? = null,
    solid: Boolean = false, loading: Boolean = false, enabled: Boolean = true, dim: Boolean = false,
) {
    val ink = if (solid) loginBackground else Color.White
    val shownAlpha by animateFloatAsState(if (dim) 0.4f else 1f, Motion.smooth(), label = "dim")
    Row(
        modifier.fillMaxWidth().alpha(shownAlpha).pressable(enabled && !loading, scale = 0.97f, onClick = onClick).height(56.dp)
            .background(Color.White.copy(alpha = if (solid) 1f else 0.08f), round)
            .border(1.dp, Color.White.copy(alpha = if (solid) 0f else 0.08f), round).padding(horizontal = 12.dp),
        Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
    ) {
        if (loading) CircularProgressIndicator(Modifier.size(20.dp), ink, 2.dp)
        else if (logo != null) Image(painterResource(logo), null, Modifier.size(20.dp))
        else if (icon != null) Icon(icon, null, Modifier.size(20.dp), ink)
        Text(title, style = LoginType.button, color = ink, maxLines = 1)
    }
}

/** Champ de saisie : le contour s'allume quand on y écrit, une coche apparaît quand la saisie est bonne. */
@Composable
fun LoginField(
    label: String, value: String, onChange: (String) -> Unit, keyboard: KeyboardType, modifier: Modifier = Modifier, secret: Boolean = false,
    valid: Boolean = false, focus: FocusRequester? = null, action: ImeAction = ImeAction.Done, onAction: () -> Unit = {},
) {
    var visible by remember { mutableStateOf(false) }
    var focused by remember { mutableStateOf(false) }
    val edge by animateColorAsState(Color.White.copy(alpha = if (focused) 0.75f else 0.12f), tween(220), label = "edge")
    val inside by animateColorAsState(Color.White.copy(alpha = if (focused) 0.09f else 0.06f), tween(220), label = "inside")
    // Champ déjà rempli : le curseur se place à la fin, pas au début.
    var held by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    BasicTextField(
        held.copy(text = value), { held = it; if (it.text != value) onChange(it.text) },
        modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused }.then(if (focus != null) Modifier.focusRequester(focus) else Modifier),
        singleLine = true, textStyle = LoginType.body.copy(color = Color.White, fontSize = 18.sp), cursorBrush = SolidColor(Color.White),
        visualTransformation = if (secret && !visible) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(keyboardType = keyboard, autoCorrectEnabled = false, imeAction = action),
        keyboardActions = KeyboardActions { onAction() },
        decorationBox = { inner ->
            Row(Modifier.height(60.dp).background(inside, round).border(if (focused) 1.5.dp else 1.dp, edge, round).padding(start = 18.dp, end = if (secret) 6.dp else 18.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) {
                    if (value.isEmpty()) Text(label, style = LoginType.body.copy(fontSize = 18.sp), color = Color.White.copy(alpha = 0.4f), maxLines = 1)
                    inner()
                }
                if (secret) Box(Modifier.size(46.dp).clip(CircleShape).clickable { visible = !visible }, Alignment.Center) {
                    Icon(if (visible) Icons.Filled.VisibilityOff else Icons.Filled.Visibility, if (visible) "Masquer le mot de passe" else "Afficher le mot de passe", Modifier.size(20.dp), Tone.secondary)
                }
                AnimatedVisibility(valid && !secret, enter = scaleIn(Motion.bouncy(), 0.3f) + fadeIn(), exit = scaleOut() + fadeOut()) {
                    Icon(Icons.Filled.CheckCircle, null, Modifier.size(20.dp), Color.White)
                }
            }
        },
    )
}

/** Six chiffres (réglage de Supabase) ; les cases suivent si le code collé est plus long. */
const val CODE_LENGTH = 6
const val CODE_LONGEST = 8

/** Le code reçu par e-mail, un chiffre par case ; un seul vrai champ dessous, le collage marche. */
@Composable
fun CodeField(code: String, onChange: (String) -> Unit, focus: FocusRequester, modifier: Modifier = Modifier) {
    var focused by remember { mutableStateOf(false) }
    val box = RoundedCornerShape(14.dp)
    BasicTextField(
        code, { typed -> onChange(typed.filter { it.isDigit() }.take(CODE_LONGEST)) },
        modifier.fillMaxWidth().focusRequester(focus).onFocusChanged { focused = it.isFocused }.semantics { contentDescription = "Code reçu par e-mail" },
        singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword, imeAction = ImeAction.Done),
        decorationBox = { inner ->
            Box {
                Box(Modifier.size(1.dp).alpha(0f)) { inner() }
                val count = maxOf(CODE_LENGTH, code.length)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    repeat(count) { i ->
                        val active = focused && i == minOf(code.length, count - 1)
                        val grow by animateFloatAsState(if (active) 1.05f else 1f, Motion.bouncy(), label = "grow")
                        Box(
                            Modifier.weight(1f).height(64.dp).graphicsLayer { scaleX = grow; scaleY = grow }
                                .background(Color.White.copy(alpha = if (i < code.length) 0.12f else 0.06f), box)
                                .border(if (active) 1.5.dp else 1.dp, Color.White.copy(alpha = if (active) 0.85f else 0.12f), box),
                            Alignment.Center,
                        ) {
                            // Le dernier chiffre reste affiché le temps de disparaître.
                            var last by remember { mutableStateOf("") }
                            code.getOrNull(i)?.let { last = it.toString() }
                            androidx.compose.animation.AnimatedVisibility(i < code.length, enter = scaleIn(Motion.bouncy(), 0.4f) + fadeIn(), exit = scaleOut(tween(140), 0.6f) + fadeOut(tween(140))) {
                                Text(last, fontFamily = Bricolage, fontWeight = FontWeight.ExtraBold, fontSize = 28.sp, color = Color.White)
                            }
                        }
                    }
                }
            }
        },
    )
}

/** Onglets « Connexion / Créer un compte » : une pastille blanche glisse (avec un léger rebond) vers l'onglet choisi. */
@Composable
fun LoginTabs(signup: Boolean, onSelect: (Boolean) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxWidth().height(48.dp).clip(round).background(Color.White.copy(alpha = 0.06f)).padding(4.dp)) {
        val half = maxWidth / 2
        val x: Dp by animateDpAsState(if (signup) half else 0.dp, spring(dampingRatio = 0.72f, stiffness = 340f), label = "pill")
        val inner = RoundedCornerShape(12.dp)
        Box(Modifier.offset(x = x).width(half).fillMaxHeight().clip(inner).background(Color.White))
        Row(Modifier.fillMaxSize()) {
            listOf(false to "Connexion", true to "Créer un compte").forEach { (value, label) ->
                val color by animateColorAsState(if (signup == value) loginBackground else Tone.secondary, tween(250), label = "tab")
                Box(Modifier.weight(1f).fillMaxHeight().clip(inner).clickable { onSelect(value) }, Alignment.Center) {
                    Text(label, style = LoginType.button.copy(fontSize = 15.sp), color = color)
                }
            }
        }
    }
}

/** Lien discret sous le bouton principal. */
@Composable
fun QuietLink(label: String, modifier: Modifier = Modifier, onClick: () -> Unit) =
    Box(modifier.heightIn(min = 44.dp).pressable(onClick = onClick), Alignment.Center) { Text(label, style = LoginType.button.copy(fontSize = 15.sp), color = Tone.secondary) }
