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

/** Android owns framework policy; raw touch vibration needs affirmative consent. */
internal fun routeC3KeyHaptic(
    viewEnabled: Boolean,
    systemEnabled: Boolean?,
    frameworkTap: () -> Boolean,
    touchFallback: () -> Unit
) {
    if (!viewEnabled || systemEnabled == false) return
    if (frameworkTap()) return
    if (systemEnabled == true) touchFallback()
}
