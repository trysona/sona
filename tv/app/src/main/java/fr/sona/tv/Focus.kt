package fr.sona.tv

import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged

/**
 * À la télécommande, perdre le focus c'est être coincé. Chaque écran se souvient donc de l'élément sur lequel on
 * était : on y revient après « Retour », après avoir fermé le lecteur, ou en repartant de la barre latérale.
 */
class ScreenFocus {
    /** Clé du dernier élément posé. */
    var last: String? = null

    /** Clé de l'élément qui a le focus en ce moment (null : il est ailleurs). */
    var held: String? = null

    /** L'écran doit encore poser le focus (il vient d'apparaître, ou on y revient). */
    var pending = true

    private class Item(val requester: FocusRequester, val isDefault: Boolean)

    private val items = LinkedHashMap<String, Item>()

    fun add(key: String, requester: FocusRequester, isDefault: Boolean) {
        items[key] = Item(requester, isDefault)
    }

    fun remove(key: String, requester: FocusRequester) {
        if (items[key]?.requester === requester) items.remove(key)
    }

    /** Pose le focus : l'élément quitté, sinon celui par défaut, sinon le premier. False si l'écran n'a rien à viser. */
    fun restore(): Boolean {
        val key = last?.takeIf { it in items }
            ?: items.entries.firstOrNull { it.value.isDefault }?.key
            ?: items.keys.firstOrNull()
            ?: return false
        if (held != key) runCatching { items.getValue(key).requester.requestFocus() }
        // La demande peut rester sans effet (élément pas encore placé) : on ne s'arrête que si le focus est là.
        if (held != key) return false
        pending = false
        return true
    }

    /** Cet élément est-il celui que l'écran attend ? */
    fun wants(key: String, isDefault: Boolean): Boolean = pending && (last == key || (last == null && isDefault))
}

val LocalScreenFocus = compositionLocalOf { ScreenFocus() }

/**
 * Donne un nom à un élément activable, pour y revenir. `default` : celui qu'on vise en arrivant sur l'écran.
 * À placer avant [pressable] dans la chaîne.
 */
fun Modifier.focusKey(key: String, default: Boolean = false): Modifier = composed {
    val screen = LocalScreenFocus.current
    val requester = remember { FocusRequester() }
    DisposableEffect(screen, key) {
        screen.add(key, requester, default)
        onDispose {
            screen.remove(key, requester)
            if (screen.held == key) screen.held = null
        }
    }
    LaunchedEffect(screen, key) {
        if (screen.wants(key, default)) {
            withFrameNanos { } // l'élément doit être placé avant de recevoir le focus
            // `pending` tombe quand le focus arrive vraiment (onFocusChanged).
            if (screen.wants(key, default)) runCatching { requester.requestFocus() }
        }
    }
    this
        .onFocusChanged {
            if (it.isFocused) {
                screen.held = key
                screen.last = key
                screen.pending = false
            } else if (screen.held == key) {
                screen.held = null
            }
        }
        .focusRequester(requester)
}

/**
 * Défilement de télé : l'élément posé reste à la même hauteur (au lieu de coller au bord), on voit toujours ce qui
 * vient avant et après.
 */
class PivotSpec(private val pivot: Float) : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float {
        var target = containerSize * pivot
        // Un grand élément (rangée de pochettes) doit rester entier à l'écran.
        if (size <= containerSize && target + size > containerSize) target = containerSize - size
        return offset - target
    }
}
