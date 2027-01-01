package org.retromobile.world

import org.junit.Assert.assertEquals
import org.junit.Test

class C3MatrixInputQueueTest {
    @Test
    fun quickTapRemainsPressedForOneCompleteCpuSlice() {
        val edges = mutableListOf<Pair<Int, Boolean>>()
        val queue = C3MatrixInputQueue { index, pressed -> edges += index to pressed }

        queue.enqueue(29, true)
        queue.enqueue(29, false)
        queue.beginSlice()

        assertEquals(listOf(29 to true), edges)
        queue.completeSlice()
        queue.beginSlice()

        assertEquals(listOf(29 to true, 29 to false), edges)
    }

    @Test
    fun releaseAfterACompletedSliceIsImmediateAtNextBoundary() {
        val edges = mutableListOf<Pair<Int, Boolean>>()
        val queue = C3MatrixInputQueue { index, pressed -> edges += index to pressed }

        queue.enqueue(56, true)
        queue.beginSlice()
        queue.completeSlice()
        queue.enqueue(56, false)
        queue.beginSlice()

        assertEquals(listOf(56 to true, 56 to false), edges)
    }

    @Test
    fun aNewPressCancelsAReleaseThatWasDeferredForTheFirstSlice() {
        val edges = mutableListOf<Pair<Int, Boolean>>()
        val queue = C3MatrixInputQueue { index, pressed -> edges += index to pressed }

        queue.enqueue(43, true)
        queue.enqueue(43, false)
        queue.enqueue(43, true)
        queue.beginSlice()
        queue.completeSlice()
        queue.beginSlice()

        assertEquals(listOf(43 to true), edges)
        queue.completeSlice()
        queue.enqueue(43, false)
        queue.beginSlice()

        assertEquals(listOf(43 to true, 43 to false), edges)
    }

    @Test
    fun failedSessionResetDropsDeferredAndQueuedEdgesThenAcceptsFreshSameKey() {
        val edges = mutableListOf<Pair<Int, Boolean>>()
        val queue = C3MatrixInputQueue { index, pressed -> edges += index to pressed }
        // A failed native slice can leave a short tap's release deferred.
        queue.enqueue(29, true)
        queue.enqueue(29, false)
        queue.beginSlice()
        queue.enqueue(52, true) // Arrives before session reset.
        queue.clear()
        assertEquals(listOf(29 to true, 29 to false), edges)

        // A fresh guest must receive the same key normally, with no leftover
        // release or queued press from its failed predecessor.
        queue.enqueue(29, true)
        queue.beginSlice()
        queue.completeSlice()
        queue.beginSlice()
        assertEquals(listOf(29 to true, 29 to false, 29 to true), edges)
        queue.enqueue(29, false)
        queue.beginSlice()
        assertEquals(listOf(29 to true, 29 to false, 29 to true, 29 to false), edges)
    }

    @Test
    fun clearReleasesAllCurrentlyPressedKeysAndDropsQueuedEvents() {
        val edges = mutableListOf<Pair<Int, Boolean>>()
        val queue = C3MatrixInputQueue { index, pressed -> edges += index to pressed }

        queue.enqueue(38, true)
        queue.beginSlice()
        queue.enqueue(52, true)
        queue.clear()

        assertEquals(listOf(38 to true, 38 to false), edges)
    }
    @Test
    fun dueReleaseIsSentBeforeNewPhysicalTapAtNextSlice() {
        val edges = mutableListOf<Pair<Int, Boolean>>()
        val queue = C3MatrixInputQueue { key, down -> edges += key to down }
        queue.enqueue(56, true)
        queue.enqueue(56, false)
        queue.beginSlice()
        queue.completeSlice()
        queue.enqueue(56, true)
        queue.beginSlice()
        assertEquals(listOf(56 to true, 56 to false, 56 to true), edges)
        queue.completeSlice()
        queue.enqueue(56, false)
        queue.beginSlice()
        assertEquals(listOf(56 to true, 56 to false, 56 to true, 56 to false), edges)
    }

    @Test
    fun traceIsOptInBoundedAndReportsAcceptedVersusNativeEdgesWithoutKeys() {
        val queue = C3MatrixInputQueue { _, _ -> }
        queue.enqueue(56, true)
        queue.beginSlice()
        queue.completeSlice()
        queue.enqueue(56, false)
        queue.beginSlice()
        assertEquals("accepted=0 delivered=0 recent=", queue.traceSnapshot())
        queue.setTracing(true)
        repeat(40) {
            queue.enqueue(56, true)
            queue.beginSlice()
            queue.completeSlice()
            queue.enqueue(56, false)
            queue.beginSlice()
            queue.completeSlice()
        }
        val trace = queue.traceSnapshot()
        assertEquals(32, trace.substringAfter("recent=").split(",").size)
        org.junit.Assert.assertTrue(trace.startsWith("accepted=80 delivered=80"))
        org.junit.Assert.assertTrue(trace.contains("native_down"))
        org.junit.Assert.assertTrue(trace.contains("accepted_up"))
        queue.setTracing(false)
        assertEquals("accepted=0 delivered=0 recent=", queue.traceSnapshot())
    }
    @Test
    fun traceRestartDoesNotMisattributePreviouslyQueuedEdge() {
        val queue = C3MatrixInputQueue { _, _ -> }
        queue.setTracing(true)
        queue.enqueue(56, true)
        queue.setTracing(false)
        queue.setTracing(true)
        queue.beginSlice()
        val trace = queue.traceSnapshot()
        org.junit.Assert.assertTrue(trace.startsWith("accepted=0 delivered=1"))
        org.junit.Assert.assertTrue(trace.contains("native_down:0:-1"))
    }
}
