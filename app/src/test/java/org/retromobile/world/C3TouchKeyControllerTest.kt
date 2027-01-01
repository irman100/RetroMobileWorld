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

    private class HapticCapture {
        val calls = mutableListOf<String>()
        var frameworkAccepted = true
        fun route(
            mode: C3KeyHapticMode = C3KeyHapticMode.SYSTEM,
            view: Boolean = true, system: Boolean? = true, modern: Boolean = false
        ) = routeC3KeyHaptic(mode, view, system, modern,
            { calls.add("framework"); frameworkAccepted },
            { calls.add("fallback"); C3KeyHapticResult.RAW_REQUESTED },
            { calls.add("pulse"); C3KeyHapticResult.RAW_REQUESTED })
    }

    @Test fun frameworkAcceptanceNeverTriggersFallback() {
        val c = HapticCapture()
        assertEquals(C3KeyHapticResult.FRAMEWORK_ACCEPTED, c.route())
        assertEquals(listOf("framework"), c.calls)
    }

    @Test fun legacyFallbackRequiresConfirmedPreferenceAndFrameworkDecline() {
        val c = HapticCapture()
        c.frameworkAccepted = false
        assertEquals(C3KeyHapticResult.DISABLED, c.route(view = false))
        assertEquals(C3KeyHapticResult.LEGACY_SETTING_OFF, c.route(system = false))
        assertEquals(emptyList<String>(), c.calls)
        assertEquals(C3KeyHapticResult.FRAMEWORK_DECLINED, c.route(system = null))
        assertEquals(listOf("framework"), c.calls)
        c.calls.clear()
        assertEquals(C3KeyHapticResult.RAW_REQUESTED, c.route())
        assertEquals(listOf("framework", "fallback"), c.calls)
    }

    @Test fun compatibleModeRequestsExactlyOnePulseWithoutFrameworkAndNeverOverridesLegacyOff() {
        val c = HapticCapture()
        val mode = C3KeyHapticMode.COMPATIBLE_PULSE
        assertEquals(C3KeyHapticResult.LEGACY_SETTING_OFF, c.route(mode, system = false))
        assertEquals(C3KeyHapticResult.LEGACY_SETTING_UNKNOWN, c.route(mode, system = null))
        assertEquals(emptyList<String>(), c.calls)
        assertEquals(C3KeyHapticResult.RAW_REQUESTED, c.route(mode))
        assertEquals(listOf("pulse"), c.calls)
    }

    @Test fun modernServiceAppliesPolicyInsteadOfDeprecatedFlagAndOffNeverRequests() {
        val c = HapticCapture()
        assertEquals(C3KeyHapticResult.DISABLED, c.route(C3KeyHapticMode.OFF, modern = true))
        assertEquals(emptyList<String>(), c.calls)
        assertEquals(C3KeyHapticResult.RAW_REQUESTED,
            c.route(C3KeyHapticMode.COMPATIBLE_PULSE, system = false, modern = true))
        assertEquals(listOf("pulse"), c.calls)
        c.calls.clear()
        c.frameworkAccepted = false
        assertEquals(C3KeyHapticResult.RAW_REQUESTED, c.route(system = false, modern = true))
        assertEquals(listOf("framework", "fallback"), c.calls)
    }

    @Test fun persistedPreferenceDefaultsSafely() {
        assertEquals(C3KeyHapticMode.SYSTEM, C3KeyHapticMode.fromPreference(null))
        assertEquals(C3KeyHapticMode.SYSTEM, C3KeyHapticMode.fromPreference("unknown"))
        assertEquals(C3KeyHapticMode.COMPATIBLE_PULSE, C3KeyHapticMode.fromPreference("COMPATIBLE_PULSE"))
        assertEquals(C3KeyHapticMode.OFF, C3KeyHapticMode.fromPreference("OFF"))
    }
}
