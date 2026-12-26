// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import java.io.IOException
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.nio.file.Files
import java.nio.file.LinkOption.NOFOLLOW_LINKS
import java.nio.file.Path
import java.nio.file.StandardOpenOption.APPEND
import java.nio.file.StandardOpenOption.CREATE_NEW
import java.nio.file.StandardOpenOption.READ
import java.nio.file.StandardOpenOption.WRITE
import java.util.zip.CRC32

/** Where journals live. A line that was added must survive a power loss. */
interface JournalStore {
    fun ids(): List<String>
    fun create(id: String)
    fun add(id: String, lines: List<String>)
    fun read(id: String): ByteArray

    /** Removes an unfinished end, so that the next line starts cleanly. */
    fun shorten(id: String, length: Int)
    fun delete(id: String)
}

/** The journal is damaged in the middle. Nothing is done on the basis of it. */
class JournalDamaged : IOException("the journal of this operation is damaged")

/** One private folder on the phone, one file for each operation. */
class FolderJournalStore(private val folder: Path) : JournalStore {
    init {
        Files.createDirectories(folder)
        require(Files.isDirectory(folder, NOFOLLOW_LINKS)) { "the journal folder cannot be a link" }
    }

    override fun ids(): List<String> = Files.newDirectoryStream(folder, "*$END").use { all ->
        all.map { it.fileName.toString().removeSuffix(END) }.filter(OperationId::matches).sorted()
    }

    override fun create(id: String) {
        FileChannel.open(at(id), CREATE_NEW, WRITE).close()
        FileChannel.open(folder, READ).use { it.force(true) }
    }

    override fun add(id: String, lines: List<String>) = FileChannel.open(at(id), WRITE, APPEND, NOFOLLOW_LINKS).use {
        val rest = ByteBuffer.wrap(lines.joinToString("") { line -> "$line\n" }.toByteArray())
        while (rest.hasRemaining()) it.write(rest)
        it.force(true)
    }

    override fun read(id: String): ByteArray = Files.readAllBytes(at(id))

    override fun shorten(id: String, length: Int) = FileChannel.open(at(id), WRITE, NOFOLLOW_LINKS).use {
        it.truncate(length.toLong())
        it.force(true)
    }

    override fun delete(id: String) = Files.delete(at(id))

    private fun at(id: String): Path {
        require(OperationId.matches(id))
        return folder.resolve(id + END)
    }

    private companion object { const val END = ".journal" }
}

internal val OperationId = Regex("[0-9a-z]{8,40}")

/** One line: the fields and a checksum. Fields can hold any text, so separators are escaped. */
internal object Line {
    fun write(fields: List<String>): String {
        val text = fields.joinToString("|") { field ->
            buildString { for (c in field) if (c == '|' || c == '%' || c < ' ') append("%%%04x".format(c.code)) else append(c) }
        }
        return "$text|${sum(text)}"
    }

    fun read(line: String): List<String>? {
        val cut = line.lastIndexOf('|')
        if (cut < 0 || line.substring(cut + 1) != sum(line.substring(0, cut))) return null
        return line.substring(0, cut).split('|').map { field ->
            Regex("%([0-9a-f]{4})").replace(field) { it.groupValues[1].toInt(16).toChar().toString() }
        }
    }

    class Lines(val good: List<List<String>>, val goodLength: Int, val damaged: Boolean)

    /** Stops at the first bad line. It is a write that never completed, unless a good line follows it. */
    fun readAll(bytes: ByteArray): Lines {
        val good = ArrayList<List<String>>()
        var start = 0
        var firstBad = -1
        while (start < bytes.size) {
            val end = (start until bytes.size).firstOrNull { bytes[it] == '\n'.code.toByte() }
            val fields = end?.let { read(String(bytes, start, it - start, Charsets.UTF_8)) }
            if (fields == null) {
                if (firstBad < 0) firstBad = start
            } else {
                if (firstBad >= 0) return Lines(good, firstBad, true)
                good += fields
            }
            start = (end ?: break) + 1
        }
        return Lines(good, if (firstBad < 0) bytes.size else firstBad, false)
    }

    private fun sum(text: String) = "%08x".format(CRC32().apply { update(text.toByteArray()) }.value)
}
