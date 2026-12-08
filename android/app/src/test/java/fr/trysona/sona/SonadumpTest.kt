package fr.trysona.sona

import fr.trysona.sona.net.RankedStat
import fr.trysona.sona.net.Recap
import fr.trysona.sona.net.SdScreen
import fr.trysona.sona.net.Sonadump
import fr.trysona.sona.net.sdClip
import fr.trysona.sona.net.sdClips
import fr.trysona.sona.net.sdScreens
import org.junit.Assert.assertEquals
import org.junit.Test

class SonadumpTest {
    @Test fun ecransSansDonneesSautes() {
        assertEquals(listOf(SdScreen.Intro, SdScreen.Minutes, SdScreen.Share), sdScreens(Recap(), Sonadump()))
    }

    @Test fun bandeSonSansDoublonSixAuPlus() {
        val recap = Recap(topTracks = (listOf("A", "a") + ('B'..'H').map { "$it" }).map { RankedStat(name = it, subtitle = "X") })
        val clips = sdClips(recap)
        assertEquals(listOf("A", "B", "C", "D", "E", "F"), clips.map { it.title })
        assertEquals("A", sdClip(clips, SdScreen.Tracks, "")?.title)
        assertEquals("E", sdClip(clips, SdScreen.Sosie, "")?.title)
    }
}
