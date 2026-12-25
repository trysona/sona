package fr.trysona.sona

import fr.trysona.sona.auth.SupabaseAuth
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LoginTest {
    @Test fun etapeDuCodeGardeeCinquanteCinqMinutes() {
        val now = 10_000_000L
        assertTrue(Prefs.codeStillValid(now, now))
        assertTrue(Prefs.codeStillValid(now - 54 * 60_000L, now))
        assertFalse(Prefs.codeStillValid(now - 56 * 60_000L, now))
        assertFalse(Prefs.codeStillValid(0, now))
        assertFalse(Prefs.codeStillValid(now + 60_000L, now))
    }

    @Test fun adresseDejaInscrite() {
        fun exists(json: String) = SupabaseAuth.alreadyExists(Api.json.parseToJsonElement(json).jsonObject)
        assertTrue(exists("""{"id":"x","email":"a@b.fr","identities":[]}"""))
        assertFalse(exists("""{"id":"x","email":"a@b.fr","identities":[{"provider":"email"}]}"""))
        assertFalse(exists("""{"id":"x","email":"a@b.fr"}"""))
    }

    @Test fun empreintePourGoogle() =
        assertEquals("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", SupabaseAuth.googleNonce("abc"))

    @Test fun messagesDesCodes() {
        assertEquals(
            "Un code vient déjà de partir : attends 43 s avant d'en redemander un.",
            SupabaseAuth.message("""{"msg":"For security purposes, you can only request this after 43 seconds."}""", 429),
        )
        assertTrue(SupabaseAuth.message("""{"msg":"email rate limit exceeded"}""", 429).startsWith("Trop d'e-mails"))
        assertTrue(SupabaseAuth.message("""{"msg":"Token has expired or is invalid"}""", 403).startsWith("Code incorrect"))
        assertEquals("Trop de tentatives. Réessaie dans quelques minutes.", SupabaseAuth.message("<html>", 429))
    }
}
