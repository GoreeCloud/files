// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import java.io.FilterInputStream
import java.io.IOException
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.channels.Channels
import java.nio.channels.FileChannel
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.DirectoryIteratorException
import java.nio.file.DirectoryNotEmptyException
import java.nio.file.FileAlreadyExistsException
import java.nio.file.Files
import java.nio.file.InvalidPathException
import java.nio.file.LinkOption.NOFOLLOW_LINKS
import java.nio.file.NoSuchFileException
import java.nio.file.Path
import java.nio.file.StandardCopyOption.ATOMIC_MOVE
import java.nio.file.StandardOpenOption.CREATE_NEW
import java.nio.file.StandardOpenOption.READ
import java.nio.file.StandardOpenOption.WRITE
import java.nio.file.attribute.BasicFileAttributeView
import java.nio.file.attribute.BasicFileAttributes
import java.nio.file.attribute.FileTime

/**
 * The phone's storage, an SD card or a USB drive, below one folder.
 *
 * Known limit: folders are checked for links before each use. Another program with the same
 * rights could swap a folder for a link between the check and the use.
 */
class LocalStorage(override val id: String, root: Path) : Storage {
    private val root: Path = root.toRealPath()

    override fun stat(path: StoragePath): Entry? = safely {
        val at = at(path) ?: return@safely null
        attributes(at)?.let { Entry(if (path.isRoot) "" else path.name, kind(it), it.size(), it.lastModifiedTime().toMillis()) }
    }

    override fun list(path: StoragePath): List<Entry> = safely {
        val folder = needed(path)
        if (attributes(folder)?.isDirectory != true) throw NotThere()
        Files.newDirectoryStream(folder).use { all ->
            all.mapNotNull { child ->
                attributes(child)?.let { Entry(child.fileName.toString(), kind(it), it.size(), it.lastModifiedTime().toMillis()) }
            }
        }
    }

    override fun read(path: StoragePath): InputStream = safely {
        ReadOnly(Channels.newInputStream(FileChannel.open(needed(path), READ, NOFOLLOW_LINKS)))
    }

    override fun create(path: StoragePath): NewFile = safely {
        val channel = FileChannel.open(needed(path), CREATE_NEW, WRITE)
        object : NewFile() {
            override fun write(b: Int) = write(byteArrayOf(b.toByte()), 0, 1)
            override fun write(b: ByteArray, off: Int, len: Int) = safely {
                val rest = ByteBuffer.wrap(b, off, len)
                while (rest.hasRemaining()) channel.write(rest)
            }
            override fun sync() = safely { channel.force(true) }
            override fun close() = safely { channel.close() }
        }
    }

    override fun makeFolder(path: StoragePath) {
        safely { Files.createDirectory(needed(path)) }
    }

    /**
     * Java cannot rename without replacing. So for a file, the new name is first created as a small file
     * that holds the token, which fails if the name is taken. Only that small file is then replaced.
     * A folder needs no such step: the system never replaces a file or a folder with contents by a folder.
     */
    override fun moveNew(from: StoragePath, to: StoragePath, token: String) = safely {
        val source = needed(from)
        val target = needed(to)
        val folder = (attributes(source) ?: throw NotThere()).isDirectory
        if (folder) {
            if (attributes(target) != null) throw NameTaken()
            Files.move(source, target, ATOMIC_MOVE)
            return@safely
        }
        val hold = FileChannel.open(target, CREATE_NEW, WRITE)
        try {
            hold.use { it.write(ByteBuffer.wrap(held(token))) }
        } catch (problem: IOException) {
            Files.deleteIfExists(target) // Created here a moment ago, for example when the storage was just full.
            throw problem
        }
        try {
            Files.move(source, target, ATOMIC_MOVE)
        } catch (problem: IOException) {
            clearHeldName(to, token)
            throw problem
        }
        Unit
    }

    override fun clearHeldName(to: StoragePath, token: String, interrupted: Boolean) = safely {
        val target = at(to) ?: return@safely
        val found = attributes(target) ?: return@safely
        // The size is checked first, so only a tiny file is ever read into memory.
        if (!found.isRegularFile || found.size() > held(token).size) return@safely
        val bytes = read(to).use { it.readBytes() }
        if (isHeld(bytes, token, interrupted)) Files.delete(target)
    }

    override fun delete(path: StoragePath) = safely {
        if (path.isRoot) throw StorageProblem("the storage itself cannot be deleted")
        Files.delete(needed(path))
    }

    override fun setModified(path: StoragePath, time: Long) = safely {
        Files.getFileAttributeView(needed(path), BasicFileAttributeView::class.java, NOFOLLOW_LINKS)
            .setTimes(FileTime.fromMillis(time), null, null)
    }

    override fun isSame(a: StoragePath, b: StoragePath): Boolean = safely {
        if (a == b) return@safely true
        val one = at(a)?.let(::attributes)?.fileKey()
        one != null && one == at(b)?.let(::attributes)?.fileKey()
    }

    override fun syncFolder(path: StoragePath) = safely {
        FileChannel.open(needed(path), READ).use { it.force(true) }
    }

    /** Android forbids Files.getFileStore. This older call says 0 for everything when it cannot tell. */
    override fun freeSpace(): Long? = root.toFile().let { if (it.totalSpace > 0) it.usableSpace else null }

    /** Null if a folder on the way is missing. Refuses if one of them is a link. */
    private fun at(path: StoragePath): Path? {
        if (attributes(root)?.isDirectory != true) throw StorageGone()
        if (path.parts.size > DEEP) {
            // Checking each folder on the way takes minutes in very deep folders on Android 11. Asking the system
            // where the way really leads takes one step. Only the exact same way counts, anything else is checked below.
            val parent = root.resolve(path.parts.dropLast(1).joinToString("/"))
            val real = try { parent.toRealPath() } catch (_: IOException) { null }
            if (real == parent && attributes(parent)?.isDirectory == true) return parent.resolve(path.name)
        }
        var now = root
        path.parts.forEachIndexed { i, name ->
            now = now.resolve(name)
            if (i < path.parts.lastIndex) {
                val step = attributes(now) ?: return null
                if (!step.isDirectory) return if (step.isSymbolicLink) throw StorageProblem("a link is in the way") else null
            }
        }
        return now
    }

    private companion object { const val DEEP = 8 }

    private fun needed(path: StoragePath) = at(path) ?: throw NotThere()

    private fun attributes(at: Path): BasicFileAttributes? = try {
        Files.readAttributes(at, BasicFileAttributes::class.java, NOFOLLOW_LINKS)
    } catch (_: NoSuchFileException) {
        null
    }

    private fun kind(a: BasicFileAttributes) = when {
        a.isSymbolicLink -> Kind.LINK
        a.isDirectory -> Kind.FOLDER
        a.isRegularFile -> Kind.FILE
        else -> Kind.OTHER
    }

    /**
     * Android can report an error when a file is closed that an interrupted app had been writing, even if it was only read.
     * What was read is compared by its checksum anyway, so that error says nothing new.
     */
    private class ReadOnly(from: InputStream) : FilterInputStream(from) {
        override fun read(b: ByteArray, off: Int, len: Int): Int = `in`.read(b, off, len)
        override fun close() { try { super.close() } catch (_: IOException) { } }
    }

    /** Turns system errors into ours. The system's text can contain a path, so it stays in the cause. */
    private inline fun <T> safely(work: () -> T): T = try {
        work()
    } catch (known: StorageProblem) {
        throw known
    } catch (taken: FileAlreadyExistsException) {
        throw NameTaken()
    } catch (_: InvalidPathException) {
        throw UnsafeName()
    } catch (stopped: DirectoryIteratorException) {
        throw if (Files.isDirectory(root, NOFOLLOW_LINKS)) StorageProblem("the storage reported an error", stopped) else StorageGone(stopped)
    } catch (missing: NoSuchFileException) {
        throw if (Files.isDirectory(root, NOFOLLOW_LINKS)) NotThere(missing) else StorageGone(missing)
    } catch (full: DirectoryNotEmptyException) {
        throw StorageProblem("the folder is not empty", full)
    } catch (other: AtomicMoveNotSupportedException) {
        throw StorageProblem("this storage cannot move in one step", other)
    } catch (forbidden: SecurityException) {
        throw StorageProblem("the system does not allow this", forbidden)
    } catch (other: IOException) {
        throw if (Files.isDirectory(root, NOFOLLOW_LINKS)) StorageProblem("the storage reported an error", other) else StorageGone(other)
    }
}
