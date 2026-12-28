package fr.trysona.sona.player.mix

import java.nio.ByteBuffer

/**
 * Pont vers le cœur AutoMix en C++, le même que sur iOS (automix/core, voir app/src/main/cpp/bridge.cpp).
 * Les objets natifs sont des numéros : celui qui les crée les libère. Les `line…` ne s'appellent que depuis le fil de lecture.
 */
internal object MixCore {
    /** Faux sur un téléphone dont le processeur n'est pas pris en charge : le lecteur reste alors celui d'avant. */
    val available: Boolean = try {
        val path = System.getProperty("sona.automix.lib")
        if (path != null) System.load(path) else System.loadLibrary("sona_automix")
        true
    } catch (_: Throwable) { false }

    external fun version(): Int
    external fun voiceLoad(data: ByteArray): Long

    external fun readerNew(voice: Long, analyze: Boolean, rate: Double): Long
    external fun readerFree(reader: Long)
    external fun readerFormat(reader: Long, rate: Double, channels: Int, encoding: Int, trimStart: Int, trimEnd: Int): Boolean
    external fun readerPush(reader: Long, buffer: ByteBuffer, offset: Int, frames: Int, time: Double): Boolean
    external fun readerFinish(reader: Long, cancelled: Boolean): ByteArray?
    external fun readerEnd(reader: Long): Double

    external fun plan(a: ByteArray, b: ByteArray, request: ByteArray): Long
    external fun planFree(plan: Long)
    external fun planJson(plan: Long): ByteArray?
    external fun planStart(plan: Long): Double
    external fun planEnd(plan: Long): Double

    external fun planFromB(plan: Long): Double
    external fun planToB(plan: Long): Double
    external fun planFarFromB(plan: Long): Double
    external fun planFarToB(plan: Long): Double

    external fun session(plan: Long, tail: Long, head: Long, far: Long, rate: Double, gainA: Double, gainB: Double): Long
    external fun sessionFree(session: Long)

    external fun lineNew(rate: Double): Long
    external fun lineFree(line: Long)
    external fun lineFlush(line: Long)
    external fun lineStream(line: Long, id: Long, offset: Double)
    external fun lineFormat(line: Long, rate: Double, channels: Int, encoding: Int, trimStart: Int, trimEnd: Int): Boolean
    external fun linePush(line: Long, buffer: ByteBuffer, offset: Int, frames: Int, time: Double)
    external fun lineFinish(line: Long)
    external fun lineReady(line: Long): Int
    external fun lineOutTime(line: Long): Double
    external fun lineTake(line: Long, out: ByteBuffer)
    external fun linePosition(line: Long, time: Double): Double
    external fun lineArm(line: Long, session: Long, plan: Long, a: Long, b: Long, lag: Double)
    external fun lineDisarm(line: Long)
    external fun lineGain(line: Long, id: Long, db: Double)
    external fun lineState(line: Long): Int
    external fun lineCut(line: Long): Double
    external fun lineInto(line: Long): Double
    external fun lineListen(line: Long)
    external fun lineHeard(line: Long): Double
    external fun lineMeasure(line: Long, reader: Long, window: Double): Double
}
