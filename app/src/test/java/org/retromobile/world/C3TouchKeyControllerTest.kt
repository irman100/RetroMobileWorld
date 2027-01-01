package org.retromobile.world

import org.junit.Assert.assertEquals
import org.junit.Test

class C3TouchKeyControllerTest {
    private class Capture {
        val edges = mutableListOf<Pair<Int, Boolean>>()
        val taps = mutableListOf<Int>()
        var accept = true
        val controller = C3TouchKeyController(
            submitEdge = { key, pressed ->
                edges.add(key to pressed)
                accept
            },
            onAcceptedDown = { taps.add(it) }
        )
    }

    @Test fun samePointerCannotCreateAnotherPressBeforeLift() {
        val c = Capture()
        c.controller.down(1, 20)
        // Even if a caller accidentally forwards a repeated DOWN at a new
        // position, the original key remains captured until lift.
        c.controller.down(1, null)
        c.controller.down(1, 20)
        c.controller.down(1, 21)
        c.controller.up(1)
        c.controller.up(1)
        assertEquals(listOf(20 to true, 20 to false), c.edges)
        assertEquals(listOf(20), c.taps)
    }

    @Test fun distinctRapidTapsAreNotSuppressedByTimeDebouncing() {
        val c = Capture()
        repeat(2) {
            c.controller.down(1, 20)
            c.controller.up(1)
        }
        assertEquals(listOf(20 to true, 20 to false, 20 to true, 20 to false), c.edges)
        assertEquals(listOf(20, 20), c.taps)
    }

    @Test fun twoPointersOnSameKeyShareSingleGuestPressAndHaptic() {
        val c = Capture()
        c.controller.down(1, 20)
        c.controller.down(2, 20)
        c.controller.up(1)
        assertEquals(listOf(20 to true), c.edges)
        assertEquals(listOf(20), c.taps)
        c.controller.up(2)
        assertEquals(listOf(20 to true, 20 to false), c.edges)
    }

    @Test fun chordAndCancelReleaseAllKeysWithoutAnotherHaptic() {
        val c = Capture()
        c.controller.down(1, C3KeyMatrix.SHIFT)
        c.controller.down(2, 20)
        c.controller.cancel()
        c.controller.cancel()
        assertEquals(listOf(C3KeyMatrix.SHIFT to true, 20 to true,
            C3KeyMatrix.SHIFT to false, 20 to false), c.edges)
        assertEquals(listOf(C3KeyMatrix.SHIFT, 20), c.taps)
        c.controller.down(1, 20) // A fresh gesture after cancel remains valid.
        assertEquals(listOf(C3KeyMatrix.SHIFT, 20, 20), c.taps)
    }

    @Test fun offKeyAndRejectedEngineDownProduceNoHapticOrDanglingRelease() {
        val c = Capture()
        c.controller.down(1, null)
        c.controller.down(1, 20)
        c.controller.up(1)
        assertEquals(emptyList<Pair<Int, Boolean>>(), c.edges)
        c.accept = false
        c.controller.down(1, 20)
        c.controller.up(1)
        assertEquals(listOf(20 to true), c.edges)
        assertEquals(emptyList<Int>(), c.taps)
    }

    @Test fun frameworkAcceptanceNeverTriggersFallback() {
        val calls = mutableListOf<String>()
        routeC3KeyHaptic(true, true, { calls.add("framework"); true }, { calls.add("fallback") })
        assertEquals(listOf("framework"), calls)
    }

    @Test fun directFallbackRequiresConfirmedPreferenceAndFrameworkDecline() {
        val calls = mutableListOf<String>()
        fun route(view: Boolean, system: Boolean?) = routeC3KeyHaptic(view, system,
            { calls.add("framework"); false }, { calls.add("fallback") })
        route(false, true)
        route(true, false)
        assertEquals(emptyList<String>(), calls)
        route(true, null)
        assertEquals(listOf("framework"), calls)
        calls.clear()
        route(true, true)
        assertEquals(listOf("framework", "fallback"), calls)
    }
}
