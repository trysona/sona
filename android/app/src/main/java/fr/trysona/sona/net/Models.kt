package fr.trysona.sona.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class AppAccount(
    val id: Int? = null,
    val username: String = "",
    @SerialName("display_name") val displayName: String? = null,
    @SerialName("avatar_url") val avatarUrl: String? = null,
    val status: String = "pending",
    @SerialName("is_admin") val isAdmin: Boolean = false,
    @SerialName("scrobble_to_lastfm") val scrobbleToLastfm: Boolean = false,
    @SerialName("created_at") val createdAt: String? = null,
    @SerialName("share_listening") val shareListening: Boolean? = null,
    /** Compte Sona (et non un ancien compte Last.fm). */
    val sona: Boolean? = null,
    /** Propriétaire de Sona ; absent des anciens serveurs : les administrateurs en tiennent lieu. */
    @SerialName("is_owner") val isOwner: Boolean? = null,
) {
    val managesPlayback: Boolean get() = isOwner ?: isAdmin
    val kindLabel: String get() = if (sona == true) "Compte Sona" else "Last.fm · $username"
    val name: String get() = displayName ?: username
}

@Serializable
data class AuthConfig(
    @SerialName("lastfm_enabled") val lastfmEnabled: Boolean = false,
    @SerialName("api_key") val apiKey: String? = null,
    @SerialName("supabase_url") val supabaseUrl: String? = null,
    @SerialName("supabase_anon_key") val supabaseAnonKey: String? = null,
    @SerialName("google_client_id") val googleClientId: String? = null,
)
