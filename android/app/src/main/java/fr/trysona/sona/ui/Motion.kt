package fr.trysona.sona.ui

import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.spring
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlin.math.PI

/** Les ressorts de `Theme.swift` : SwiftUI donne (réponse, amortissement), Compose veut (raideur, amortissement). */
object Motion {
    private fun stiffness(response: Float) = (2 * PI.toFloat() / response).let { it * it }
    fun <T> snappy(): FiniteAnimationSpec<T> = spring(0.85f, stiffness(0.35f))
    fun <T> smooth(): FiniteAnimationSpec<T> = spring(0.9f, stiffness(0.55f))
    fun <T> bouncy(): FiniteAnimationSpec<T> = spring(0.68f, stiffness(0.45f))

    /** La courbe des paroles du site, reprise par l'iPhone. */
    val wave = CubicBezierEasing(0.22f, 0.9f, 0.26f, 1f)
    val lyrics = CubicBezierEasing(0.2f, 0.8f, 0.2f, 1f)
}

/** « Réduire les animations » du téléphone (échelle d'animation à zéro). */
@Composable
fun reduceMotion(): Boolean {
    val context = LocalContext.current
    return remember { android.provider.Settings.Global.getFloat(context.contentResolver, android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
}

/** Retour tactile léger, comme `sensoryFeedback` : à appeler au moment du geste. */
@Composable
fun rememberHaptic(): () -> Unit {
    val haptic = LocalHapticFeedback.current
    return remember(haptic) { { haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove) } }
}

/** Apparition en cascade (`reveal`) : fondu et glissement vers le haut, décalés de 60 ms par rang, une seule fois. */
fun Modifier.reveal(index: Int = 0): Modifier = composed {
    var done by rememberSaveable { mutableStateOf(false) }
    val k = remember { Animatable(if (done) 1f else 0f) }
    LaunchedEffect(Unit) {
        if (done) return@LaunchedEffect
        delay(minOf(index, 8) * 60L)
        k.animateTo(1f, Motion.smooth())
        done = true
    }
    graphicsLayer { alpha = k.value.coerceIn(0f, 1f); translationY = (1 - k.value) * 8.dp.toPx() }
}

/** `carouselItem` : une vignette rétrécit et s'estompe en sortant de l'écran, la rangée respire au défilement. */
fun Modifier.carouselItem(): Modifier = composed {
    val screen = with(LocalDensity.current) { LocalConfiguration.current.screenWidthDp.dp.toPx() }
    var out by remember { mutableFloatStateOf(0f) }
    onGloballyPositioned {
        val x = it.positionInWindow().x
        val w = it.size.width.toFloat()
        // Part de la vignette hors de la marge de 20 points.
        val margin = w * 0.12f
        val hidden = maxOf(margin - x, x + w - (screen - margin), 0f)
        out = if (w > 0) (hidden / w).coerceIn(0f, 1f) else 0f
    }.graphicsLayer { val s = 1 - 0.1f * out; scaleX = s; scaleY = s; alpha = 1 - 0.45f * out; transformOrigin = TransformOrigin.Center }
}

@OptIn(ExperimentalSharedTransitionApi::class)
val LocalSharedScope = compositionLocalOf<SharedTransitionScope?> { null }
val LocalPageScope = compositionLocalOf<AnimatedVisibilityScope?> { null }

/** La transition « zoom » d'iOS : posé sur la vignette ET sur la page ouverte, la première grandit jusqu'à devenir la seconde. */
@OptIn(ExperimentalSharedTransitionApi::class)
fun Modifier.zoom(key: String, corner: androidx.compose.ui.unit.Dp = 12.dp): Modifier = composed {
    val shared = LocalSharedScope.current ?: return@composed Modifier
    val page = LocalPageScope.current ?: return@composed Modifier
    with(shared) {
        Modifier.sharedBounds(
            rememberSharedContentState(key), page,
            boundsTransform = { _, _ -> Motion.smooth() },
            resizeMode = SharedTransitionScope.ResizeMode.ScaleToBounds(androidx.compose.ui.layout.ContentScale.Crop, androidx.compose.ui.Alignment.TopCenter),
            clipInOverlayDuringTransition = OverlayClip(androidx.compose.foundation.shape.RoundedCornerShape(corner)),
        )
    }
}
