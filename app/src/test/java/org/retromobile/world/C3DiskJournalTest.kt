package org.retromobile.world

import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class C3DiskJournalTest {
    @get:Rule val temporary = TemporaryFolder()

    private fun batch(offset: Long, byte: Byte? = null, size: Long = 4 * 65536L): ByteArray =
        ByteBuffer.allocate(24 + if (byte != null) 65536 else 0)
            .order(ByteOrder.LITTLE_ENDIAN)
            .putInt(0).putDouble(offset.toDouble()).putInt(if (byte != null) 1 else 0)
            .putLong(size).apply {
                if (byte != null) put(ByteArray(65536) { byte })
            }.array()

    @Test fun failedAtomicMoveDoesNotDeleteOldData() {
        val target = temporary.newFile("dev_0_0.chunk")
        target.writeBytes(byteArrayOf(1, 2, 3))
        assertThrows(IOException::class.java) {
            atomicFlashWrite(target, byteArrayOf(4, 5, 6)) { staging, _ ->
                assertArrayEquals(byteArrayOf(4, 5, 6), staging.readBytes())
                throw IOException("injected atomic replacement failure")
            }
        }
        assertArrayEquals(byteArrayOf(1, 2, 3), target.readBytes())
        assertEquals(listOf(target.name), target.parentFile!!.list()!!.toList())
        atomicFlashWrite(target, byteArrayOf(7))
        assertArrayEquals(byteArrayOf(7), target.readBytes())
    }

    @Test fun journalRetriesOldBatchBeforeNewDrainAndKeepsDirectoryBound() {
        val directory = temporary.newFolder()
        val other = temporary.newFolder()
        val old = batch(0, 1)
        val newer = batch(0, 2)
        var fail = true
        var drains = 0
        val journal = C3DiskJournal(write = { file, data ->
            // Simulate a failure after the first chunk has reached disk.
            if (fail && file.name.endsWith(".size")) throw IOException("disk full")
            atomicFlashWrite(file, data)
        })
        val drain = { if (++drains == 1) old else newer }
        assertThrows(IOException::class.java) { journal.flush(directory, drain) }
        assertEquals(1, drains)
        assertThrows(IllegalStateException::class.java) { journal.flush(other, drain) }
        assertEquals(1, drains)
        // Failure while retrying must not consume a new batch.
        assertThrows(IOException::class.java) { journal.flush(directory, drain) }
        assertEquals(1, drains)
        fail = false
        journal.flush(directory) {
            assertArrayEquals(ByteArray(65536) { 1 }, File(directory, "dev_0_0.chunk").readBytes())
            assertEquals((4 * 65536L).toString(), File(directory, "dev_0.size").readText())
            drain()
        }
        assertEquals(2, drains)
        assertArrayEquals(ByteArray(65536) { 2 }, File(directory, "dev_0_0.chunk").readBytes())
    }

    @Test fun malformedTailLeavesPriorFilesUntouchedAndIsNotDiscarded() {
        val directory = temporary.newFolder()
        val chunk = File(directory, "dev_0_0.chunk")
        chunk.writeBytes(byteArrayOf(7))
        val journal = C3DiskJournal()
        assertThrows(IllegalArgumentException::class.java) {
            journal.flush(directory) { batch(0, 1) + byteArrayOf(2) }
        }
        assertArrayEquals(byteArrayOf(7), chunk.readBytes())
        assertThrows(IllegalArgumentException::class.java) {
            journal.flush(directory) { error("must not drain after failed batch") }
        }
    }

    @Test fun newJournalRecoversAfterInterruptedMultiChunkCommit() {
        val directory = temporary.newFolder()
        val first = File(directory, "dev_0_0.chunk")
        val second = File(directory, "dev_0_65536.chunk")
        first.writeBytes(byteArrayOf(3))
        second.writeBytes(byteArrayOf(4))
        val interrupted = C3DiskJournal(write = { file, data ->
            if (file == second) throw IOException("simulated crash point")
            atomicFlashWrite(file, data)
        })
        assertThrows(IOException::class.java) {
            interrupted.flush(directory) { batch(0, 1) + batch(65536, 2) }
        }
        assertArrayEquals(ByteArray(65536) { 1 }, first.readBytes())
        assertArrayEquals(byteArrayOf(4), second.readBytes())
        assertTrue(File(directory, C3DiskJournal.REPLAY_NAME).exists())
        C3DiskJournal().recover(directory)
        assertArrayEquals(ByteArray(65536) { 1 }, first.readBytes())
        assertArrayEquals(ByteArray(65536) { 2 }, second.readBytes())
        assertFalse(File(directory, C3DiskJournal.REPLAY_NAME).exists())
    }

    @Test fun invalidOffsetCannotChangeExistingStorage() {
        val directory = temporary.newFolder()
        val journal = C3DiskJournal()
        assertThrows(IllegalArgumentException::class.java) {
            journal.flush(directory) { batch(1, 1) }
        }
        assertTrue(directory.listFiles()!!.isEmpty())
    }

    @Test fun failedReplayStagingDoesNotTouchPreviousChunks() {
        val directory = temporary.newFolder()
        val chunk = File(directory, "dev_0_0.chunk")
        chunk.writeBytes(byteArrayOf(7))
        var fail = true
        val journal = C3DiskJournal(write = { file, data ->
            if (fail && file.name == C3DiskJournal.REPLAY_NAME) throw IOException("disk full")
            atomicFlashWrite(file, data)
        })
        assertThrows(IOException::class.java) {
            journal.flush(directory) { batch(0, 1) }
        }
        assertArrayEquals(byteArrayOf(7), chunk.readBytes())
        fail = false
        journal.flush(directory) { byteArrayOf() }
        assertArrayEquals(ByteArray(65536) { 1 }, chunk.readBytes())
    }

    @Test fun deletionIsIdempotentWhenSizeWriteHasFailed() {
        val directory = temporary.newFolder()
        val chunk = File(directory, "dev_0_0.chunk")
        chunk.writeBytes(byteArrayOf(7))
        var fail = true
        val journal = C3DiskJournal(write = { file, data ->
            if (fail && file.name.endsWith(".size")) throw IOException("disk full")
            atomicFlashWrite(file, data)
        })
        assertThrows(IOException::class.java) { journal.flush(directory) { batch(0) } }
        assertFalse(chunk.exists())
        fail = false
        journal.flush(directory) { byteArrayOf() }
        assertFalse(chunk.exists())
        assertEquals((4 * 65536L).toString(), File(directory, "dev_0.size").readText())
    }
}
