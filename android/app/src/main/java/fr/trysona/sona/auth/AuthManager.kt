package fr.trysona.sona.auth

import android.content.Context
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.ApiError
import fr.trysona.sona.net.AppAccount
import fr.trysona.sona.net.AuthConfig
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.loginWithLastfm
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** État de connexion : comme `AuthManager.swift` (connecté, en attente d'un admin, refusé, sanctionné, injoignable). */
sealed interface AuthState {
    data object Checking : AuthState
    data object SignedOut : AuthState
    data class Unreachable(val message: String) : AuthState
    data class Sanctioned(val status: String, val reason: String?, val until: String?) : AuthState
    data class Pending(val account: AppAccount) : AuthState
    data class Rejected(val account: AppAccount) : AuthState
    data class Approved(val account: AppAccount) : AuthState
}

object AuthManager {
    private val _state = MutableStateFlow<AuthState>(AuthState.Checking)
    val state: StateFlow<AuthState> = _state
    val error = MutableStateFlow<String?>(null)
    val working = MutableStateFlow(false)
    /** Serveur injoignable mais l'utilisateur entre quand même pour écouter ses téléchargements. */
    val offline = MutableStateFlow(false)
    val supabaseEnabled = MutableStateFlow(false)

    val account: AppAccount?
        get() = when (val s = _state.value) {
            is AuthState.Pending -> s.account
            is AuthState.Rejected -> s.account
            is AuthState.Approved -> s.account
            else -> null
        }

    private var cached: AppAccount?
        get() = Prefs.cachedAccount?.let { runCatching { Api.json.decodeFromString<AppAccount>(it) }.getOrNull() }
        set(v) { Prefs.cachedAccount = v?.let { Api.json.encodeToString(AppAccount.serializer(), it) } }

    fun init(context: Context) {
        Prefs.init(context)
        SupabaseAuth.restore()
        supabaseEnabled.value = SupabaseAuth.configured
    }

    /** Relit l'état du compte auprès du serveur (au lancement, au retour dans l'appli, pendant l'attente). */
    suspend fun refresh() {
        // Réglages déjà connus : on n'attend pas le serveur pour les redonner, ils sont relus à la fin.
        val known = SupabaseAuth.configured
        if (!Prefs.hasCredentials) { _state.value = AuthState.SignedOut; if (!known) loadSupabaseConfig(); return }
        // Démarrage instantané : compte déjà accepté la dernière fois → on entre, la vérification se fait derrière.
        if (_state.value == AuthState.Checking) cached?.takeIf { it.status == "approved" }?.let { _state.value = AuthState.Approved(it) }
        if (!known) loadSupabaseConfig()
        check()
        if (known) loadSupabaseConfig()
    }

    private suspend fun check(renewed: Boolean = false) {
        try {
            apply(Api.get<AppAccount>("/auth/me", client = Api.quick))
        } catch (e: ApiError.Sanctioned) {
            _state.value = AuthState.Sanctioned(e.status, e.reason, e.until)
        } catch (e: ApiError.Server) {
            if (e.status == 401) {
                // Session expirée ou révoquée : on retombe sur l'ancien jeton s'il y en a un, sinon connexion.
                if (SupabaseAuth.hasSession) {
                    // D'abord un jeton neuf : le refus vient peut-être seulement d'un jeton périmé.
                    if (!renewed) { SupabaseAuth.expire(); check(renewed = true); return }
                    SupabaseAuth.signOut()
                    if (Prefs.token.isNotEmpty()) { refresh(); return }
                } else if (Prefs.sessionToken.isNotEmpty()) {
                    Prefs.sessionToken = ""
                    if (Prefs.token.isNotEmpty()) { refresh(); return }
                } else Prefs.token = ""
                cached = null
                _state.value = AuthState.SignedOut
            } else keepOrUnreachable(e.message)
        } catch (e: Exception) {
            // Serveur injoignable ou en panne : jamais une raison de renvoyer à la connexion.
            keepOrUnreachable(e.message ?: "Erreur réseau.")
        }
    }

    private fun keepOrUnreachable(message: String?) {
        when (_state.value) {
            AuthState.Checking, is AuthState.Unreachable, AuthState.SignedOut -> _state.value = AuthState.Unreachable(message ?: "Serveur injoignable.")
            else -> Unit
        }
    }

    private fun apply(account: AppAccount) {
        cached = account
        _state.value = when (account.status) {
            "approved" -> AuthState.Approved(account)
            "rejected" -> AuthState.Rejected(account)
            else -> AuthState.Pending(account)
        }
    }

    /** Adresse du projet Supabase et clé publique, fournies par le serveur. */
    suspend fun loadSupabaseConfig() {
        val config = runCatching { Api.get<AuthConfig>("/auth/config", authenticated = false, client = Api.quick) }.getOrNull() ?: return
        SupabaseAuth.configure(config.supabaseUrl, config.supabaseAnonKey, config.googleClientId)
        supabaseEnabled.value = SupabaseAuth.configured
        lastfmEnabled.value = config.lastfmEnabled
    }

    /** Action sur le compte Sona (erreur affichée) ; vrai si elle a réussi. */
    suspend fun account(action: suspend () -> Unit): Boolean { run(action); return error.value == null }
    suspend fun signIn(provider: String, context: Context) = run { SupabaseAuth.signIn(provider, context) }

    /** Retour arrivé après coup (appli fermée ou revenue au premier plan entre-temps). */
    suspend fun resumeOAuth(callback: android.net.Uri) = run { SupabaseAuth.finishOAuth(callback) }

    private suspend fun run(action: suspend () -> Unit) {
        working.value = true; error.value = null
        try {
            if (!SupabaseAuth.configured) loadSupabaseConfig()
            action(); refresh()
        } catch (e: AuthFailure) {
            if (!e.cancelled) error.value = e.message
        } catch (e: Exception) {
            error.value = e.message
        } finally { working.value = false }
    }

    val lastfmEnabled = MutableStateFlow(false)
    private var lastfmWait: kotlinx.coroutines.CompletableDeferred<android.net.Uri>? = null

    /** Retour dans l'appli sans avoir fini chez Google, Discord, GitHub ou Last.fm : les boutons redeviennent utilisables. */
    suspend fun cancelAbandoned() {
        val lastfm = lastfmWait
        SupabaseAuth.cancelIfAbandoned()
        if (lastfm != null) { kotlinx.coroutines.delay(1500); lastfm.completeExceptionally(AuthFailure(null, cancelled = true)) }
    }

    /** « Se connecter avec Last.fm » : page Last.fm dans un onglet, retour du serveur sur `encre://lastfm?token=…`, puis échange. */
    suspend fun signInWithLastfm(context: Context) {
        working.value = true; error.value = null
        try {
            val config = Api.get<AuthConfig>("/auth/config", authenticated = false)
            val key = config.apiKey
            if (!config.lastfmEnabled || key == null) { error.value = "La connexion Last.fm n'est pas configurée sur le serveur."; return }
            val wait = kotlinx.coroutines.CompletableDeferred<android.net.Uri>().also { lastfmWait = it }
            fr.trysona.sona.system.DeepLinks.lastfm = { wait.complete(it) }
            val url = android.net.Uri.parse("https://www.last.fm/api/auth/").buildUpon().appendQueryParameter("api_key", key)
                .appendQueryParameter("cb", Prefs.baseUrl + "/auth/lastfm/callback").build()
            androidx.browser.customtabs.CustomTabsIntent.Builder().build().launchUrl(context, url)
            val back = try { wait.await() } finally { fr.trysona.sona.system.DeepLinks.lastfm = null; lastfmWait = null }
            val token = back.getQueryParameter("token")
            if (token == null) { error.value = "Last.fm n'a pas renvoyé d'autorisation."; return }
            val login = fr.trysona.sona.net.SonaApi.let { with(it) { loginWithLastfm(token) } }
            Prefs.sessionToken = login.sessionToken
            apply(login.account)
        } catch (e: Exception) { error.value = e.message } finally { working.value = false }
    }

    /** « J'ai un jeton » : l'ancien jeton unique du serveur, réservé à l'administrateur. */
    suspend fun useToken(token: String) {
        Prefs.token = token
        working.value = true; error.value = null
        refresh()
        if (_state.value == AuthState.SignedOut) error.value = "Jeton refusé par le serveur."
        working.value = false
    }

    suspend fun signOut() {
        // La musique s'arrête et la file n'est pas reproposée au compte suivant.
        fr.trysona.sona.player.PlayerManager.forgetAccount()
        fr.trysona.sona.connect.ConnectManager.reset()
        SupabaseAuth.signOut()
        Prefs.sessionToken = ""; Prefs.token = ""; cached = null
        _state.value = AuthState.SignedOut
    }

    fun update(account: AppAccount) = apply(account)
}
