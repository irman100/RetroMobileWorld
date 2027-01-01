package org.retromobile.world

import java.io.File
import java.io.FileOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/** Write through a same-directory temporary file; never unlink the previous save first. */
internal fun atomicFlashWrite(
    destination: File,
    data: ByteArray,
    move: (File, File) -> Unit = { source, target ->
        Files.move(source.toPath(), target.toPath(),
            StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
    }
) {
    val parent = checkNotNull(destination.absoluteFile.parentFile)
    check(parent.isDirectory || parent.mkdirs()) { "Unable to create flash directory: $parent" }
    val staging = File.createTempFile(".${destination.name}.", ".tmp", parent)
    try {
        FileOutputStream(staging).use { stream ->
            stream.write(data)
            stream.fd.sync()
        }
        // If the filesystem cannot atomically replace the target, fail and retry
        // later rather than falling back to delete + move or direct overwrite.
        move(staging, destination.absoluteFile)
    } finally {
        staging.delete()
    }
}

/**
 * Owns every native batch immediately after its destructive drain. Retry the
 * complete, idempotent batch before accepting any newer writes. The old storage
 * directory remains bound until that batch is committed. Called only on the
 * native owner thread.
 */
internal class C3DiskJournal(
    private val write: (File, ByteArray) -> Unit = { file, bytes -> atomicFlashWrite(file, bytes) },
    private val remove: (File) -> Unit = { file -> Files.deleteIfExists(file.toPath()) }
) {
    private data class Batch(val directory: File, val bytes: ByteArray, var staged: Boolean = false)
    private data class Record(val device: Int, val offset: Long, val size: Long, val data: ByteArray?)
    private var pending: Batch? = null

    fun flush(directory: File, drain: () -> ByteArray) {
        val target = directory.absoluteFile
        recover(target)
        val encoded = drain()
        if (encoded.isNotEmpty()) {
            pending = Batch(target, encoded)
            commitPending()
        }
    }

    /** Call before restoring native flash so a prior interrupted commit is replayed. */
    fun recover(directory: File) {
        val target = directory.absoluteFile
        pending?.let {
            check(it.directory == target) { "Finish saving previous C: storage before switching directories." }
        }
        commitPending()
        val replay = File(target, REPLAY_NAME)
        if (replay.exists()) {
            pending = Batch(target, replay.readBytes(), staged = true)
            commitPending()
        }
    }

    private fun commitPending() {
        val batch = pending ?: return
        // Validate the entire byte stream before touching any previous files.
        val records = decode(batch.bytes)
        val directory = batch.directory
        check(directory.isDirectory || directory.mkdirs()) { "Unable to create flash directory: $directory" }
        val replay = File(directory, REPLAY_NAME)
        if (!batch.staged) {
            // Before modifying any chunk, retain a synced, atomically installed
            // replay file. If staging itself fails, the batch is still in RAM.
            write(replay, batch.bytes)
            batch.staged = true
        }
        records.forEach { record ->
            val chunkFile = File(directory, "dev_${record.device}_${record.offset}.chunk")
            if (record.data != null) write(chunkFile, record.data) else remove(chunkFile)
            write(File(directory, "dev_${record.device}.size"), record.size.toString().toByteArray(Charsets.UTF_8))
        }
        // Any failure above deliberately retains the whole batch for retry.
        remove(replay)
        pending = null
    }

    private fun decode(bytes: ByteArray): List<Record> {
        val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        val records = mutableListOf<Record>()
        while (buffer.hasRemaining()) {
            require(buffer.remaining() >= RECORD_HEADER_BYTES) {
                "Native flash journal contains a truncated record header."
            }
            val device = buffer.int
            val offsetValue = buffer.double
            val flags = buffer.int
            val diskSize = buffer.long
            require(device >= 0 && offsetValue.isFinite() && offsetValue >= 0.0 &&
                offsetValue < Long.MAX_VALUE.toDouble() && diskSize >= 0L && flags in 0..1) {
                "Native flash journal contains invalid metadata."
            }
            val offset = offsetValue.toLong()
            require(offsetValue == offset.toDouble() && offset % CHUNK_BYTES == 0L) {
                "Native flash journal contains an invalid or unaligned chunk offset."
            }
            val data = if (flags == 1) {
                require(buffer.remaining() >= CHUNK_BYTES) {
                    "Native flash journal contains a truncated 64 KiB chunk."
                }
                ByteArray(CHUNK_BYTES).also { buffer.get(it) }
            } else null
            records.add(Record(device, offset, diskSize, data))
        }
        return records
    }

    companion object {
        internal const val REPLAY_NAME = ".c3emu-flash-replay"
        private const val CHUNK_BYTES = 64 * 1024
        private const val RECORD_HEADER_BYTES = 4 + 8 + 4 + 8
    }
}
