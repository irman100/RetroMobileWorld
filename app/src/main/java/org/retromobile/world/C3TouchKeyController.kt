package org.retromobile.world

/**
 * Physical-key gesture policy: a touch starts on one key and owns that key
 * until lift/cancel. Finger jitter across a hit-area boundary cannot create
 * a fresh down/up pair. A second finger can still hold a modifier or another
 * key, and multiple fingers on one key share one matrix edge.
 *
 * Guest keyboard auto-repeat is unaffected; this class only emits edges.
 */
internal class C3TouchKeyController(
    private val submitEdge: (Int, Boolean) -> Boolean,
    private val onAcceptedDown: (Int) -> Unit
) {
    private val activePointers = mutableSetOf<Int>()
    private val acceptedKeys = mutableSetOf<Int>()
    private val ledger = C3KeyPressLedger { key, pressed ->
        if (pressed) {
            if (submitEdge(key, true)) {
                acceptedKeys.add(key)
                onAcceptedDown(key)
            }
        } else if (acceptedKeys.remove(key)) {
            submitEdge(key, false)
        }
    }

    fun down(pointerId: Int, key: Int?) {
        if (activePointers.add(pointerId)) ledger.move(pointerId, key)
    }

    fun up(pointerId: Int) {
        if (activePointers.remove(pointerId)) ledger.release(pointerId)
    }

    fun cancel() {
        ledger.clear()
        activePointers.clear()
        acceptedKeys.clear()
    }
}

/** Persisted host-key vibration preference; it is never a guest OS setting. */
internal enum class C3KeyHapticMode {
    SYSTEM, COMPATIBLE_PULSE, OFF;

    companion object {
        fun fromPreference(value: String?): C3KeyHapticMode =
            entries.firstOrNull { it.name == value } ?: SYSTEM
    }
}

internal enum class C3KeyHapticResult {
    DISABLED, LEGACY_SETTING_OFF, LEGACY_SETTING_UNKNOWN,
    FRAMEWORK_ACCEPTED, FRAMEWORK_DECLINED,
    RAW_REQUESTED, RAW_UNAVAILABLE, RAW_FAILED
}

/**
 * On API 33+, the touch vibration service applies the user's current system
 * policy; the legacy setting is deprecated and can be stale. On earlier
 * releases raw feedback is attempted only after affirmative legacy consent.
 * Framework acceptance means an accepted request, not measured motor motion.
 */
internal fun routeC3KeyHaptic(
    mode: C3KeyHapticMode,
    viewEnabled: Boolean,
    systemEnabled: Boolean?,
    serviceOwnsPolicy: Boolean,
    frameworkTap: () -> Boolean,
    predefinedFallback: () -> C3KeyHapticResult,
    compatiblePulse: () -> C3KeyHapticResult
): C3KeyHapticResult {
    if (!viewEnabled || mode == C3KeyHapticMode.OFF) return C3KeyHapticResult.DISABLED
    if (!serviceOwnsPolicy && systemEnabled == false) return C3KeyHapticResult.LEGACY_SETTING_OFF
    val rawAllowed = serviceOwnsPolicy || systemEnabled == true
    if (mode == C3KeyHapticMode.COMPATIBLE_PULSE) {
        // Explicit direct mode, no framework attempt and no retry after the
        // request. This avoids the silent-but-accepted framework path on OEMs.
        return if (rawAllowed) compatiblePulse() else C3KeyHapticResult.LEGACY_SETTING_UNKNOWN
    }
    if (frameworkTap()) return C3KeyHapticResult.FRAMEWORK_ACCEPTED
    return if (rawAllowed) predefinedFallback() else C3KeyHapticResult.FRAMEWORK_DECLINED
}
