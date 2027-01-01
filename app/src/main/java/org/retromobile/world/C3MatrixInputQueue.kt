package org.retromobile.world

import java.util.concurrent.ConcurrentLinkedQueue

/**
 * Transfers touch-key edges onto c3emu's single owner thread.
 *
 * A short tap can produce down/up between two emulator slices. In that case the
 * release is deferred until one complete CPU slice has observed the pressed key,
 * matching a physical keypad scan instead of dropping the tap between slices.
 */
internal class C3MatrixInputQueue(
    private val sendNativeKey: (matrixIndex: Int, pressed: Boolean) -> Unit
) {
    private data class Edge(val index: Int, val pressed: Boolean, val seq: Long = 0, val atNs: Long = 0, val traceGeneration: Long = 0)

    private val incoming = ConcurrentLinkedQueue<Edge>()
    private val pressedAtSlice = mutableMapOf<Int, Long>()
    private val deferredReleases = mutableMapOf<Int, Edge>()
    private var completedSlices = 0L
    private val traceLock = Any()
    @Volatile private var tracing = false
    private val trace = ArrayDeque<String>()
    private var accepted = 0L
    private var delivered = 0L
    private var traceStartNs = 0L
    private var traceGeneration = 0L

    fun setTracing(enabled: Boolean) = synchronized(traceLock) {
        if (tracing != enabled) {
            trace.clear()
            accepted = 0
            delivered = 0
            traceStartNs = System.nanoTime()
            traceGeneration++
            tracing = enabled
        }
    }

    private fun row(event: String, edge: Edge?) {
        if (!tracing) return
        synchronized(traceLock) {
            if (!tracing) return
            val now = System.nanoTime()
            val ms = (now - traceStartNs) / 1_000_000
            val current = edge?.takeIf { it.traceGeneration == traceGeneration && it.seq != 0L }
            val delay = current?.let { (now - it.atNs) / 1_000_000 } ?: -1L
            if (trace.size == 32) trace.removeFirst()
            // Sequence zero denotes cleanup or an edge accepted before this capture.
            trace.addLast("$ms:$event:${current?.seq ?: 0L}:$delay")
        }
    }

    fun traceSnapshot(): String = synchronized(traceLock) {
        "accepted=$accepted delivered=$delivered recent=${trace.joinToString(",")}"
    }

    private fun deliver(index: Int, pressed: Boolean, edge: Edge?) {
        sendNativeKey(index, pressed)
        if (tracing) synchronized(traceLock) {
            if (tracing) {
                delivered++
                row(if (pressed) "native_down" else "native_up", edge)
            }
        }
    }

    fun enqueue(index: Int, pressed: Boolean) {
        if (index !in 0..255) return
        val edge = if (tracing) synchronized(traceLock) {
            if (!tracing) Edge(index, pressed) else {
                accepted++
                Edge(index, pressed, accepted, System.nanoTime(), traceGeneration).also {
                    row(if (pressed) "accepted_down" else "accepted_up", it)
                }
            }
        } else Edge(index, pressed)
        incoming.add(edge)
    }

    /** Called on the native owner thread immediately before c3_run. */
    fun beginSlice() {
        // A due release from a completed slice must be delivered before a new
        // genuine down arriving in the next slice. Otherwise the new down
        // cancels the already-due release and turns two taps into one hold.
        deferredReleases.toList().forEach { (index, edge) ->
            val downAt = pressedAtSlice[index]
            if (downAt == null || completedSlices > downAt) release(index, edge)
        }
        while (true) {
            val edge = incoming.poll() ?: break
            if (edge.pressed) {
                if (!pressedAtSlice.containsKey(edge.index)) {
                    deliver(edge.index, true, edge)
                    pressedAtSlice[edge.index] = completedSlices
                } else {
                    row("coalesced_down", edge)
                }
                // Only releases not yet eligible can be coalesced; an eligible
                // previous release was delivered at the start of this slice.
                deferredReleases.remove(edge.index)?.let { row("coalesced_up", it) }
            } else {
                val downAt = pressedAtSlice[edge.index]
                if (downAt == null) {
                    row("ignored_up", edge)
                    continue
                }
                if (completedSlices > downAt) {
                    release(edge.index, edge)
                } else {
                    deferredReleases.put(edge.index, edge)?.let { row("coalesced_up", it) }
                    row("deferred_up", edge)
                }
            }
        }
    }

    /** Called after the native CPU slice returns. */
    fun completeSlice() {
        completedSlices += 1
    }

    /** Release every key before nativeStop and discard stale queued edges. */
    fun clear() {
        if (tracing) {
            // The native session is ending: rows explain why accepted edges
            // may not have a matching native delivery.
            while (true) row("discarded", incoming.poll() ?: break)
            deferredReleases.values.forEach { row("discarded", it) }
        }
        incoming.clear()
        pressedAtSlice.keys.toList().forEach { index ->
            deliver(index, false, null)
        }
        pressedAtSlice.clear()
        deferredReleases.clear()
    }

    private fun release(index: Int, edge: Edge) {
        if (pressedAtSlice.remove(index) != null) {
            deliver(index, false, edge)
        }
        deferredReleases.remove(index)
    }
}
