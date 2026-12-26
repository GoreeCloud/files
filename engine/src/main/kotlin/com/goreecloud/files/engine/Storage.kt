// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import java.io.IOException
import java.io.InputStream
import java.io.OutputStream

enum class Kind { FILE, FOLDER, LINK, OTHER }

/** What a storage says about one item. A link is described itself and never followed. */
data class Entry(val name: String, val kind: Kind, val size: Long, val modified: Long)

/** Messages never contain a file name, so that they are safe to log. */
open class StorageProblem(message: String, cause: Throwable? = null) : IOException(message, cause)
class UnsafeName : StorageProblem("this name cannot be used")
class NameTaken : StorageProblem("something with this name is already there")
class NotThere(cause: Throwable? = null) : StorageProblem("the item is not there", cause)

/** The card was pulled out or the server went away. The operation waits instead of failing file by file. */
class StorageGone(cause: Throwable? = null) : StorageProblem("the storage is not reachable", cause)

abstract class NewFile : OutputStream() {
    /** Returns only after the storage has the contents, not only the memory of the phone. */
    abstract fun sync()
}

/**
 * One kind of place: the phone, a card, a server.
 *
 * Rules for every implementation:
 * - It never follows a link and never leaves its root.
 * - [create], [makeFolder] and [moveNew] never replace anything. They throw [NameTaken].
 * - After [syncFolder] returns, new, moved and deleted names in that folder survive a power loss,
 *   as far as the storage can promise that.
 */
interface Storage {
    val id: String

    fun stat(path: StoragePath): Entry?
    fun list(path: StoragePath): List<Entry>
    fun read(path: StoragePath): InputStream
    fun create(path: StoragePath): NewFile
    fun makeFolder(path: StoragePath)

    /** Moves inside this storage in one step. [token] marks a name that is held for this move. */
    fun moveNew(from: StoragePath, to: StoragePath, token: String)

    /**
     * Removes what an interrupted [moveNew] with this token left at [to]. Anything else there stays.
     * With [interrupted], the mark may be cut off, zeros or empty, because it is never saved to disk by itself.
     */
    fun clearHeldName(to: StoragePath, token: String, interrupted: Boolean = false)

    /** Deletes a file, a link or an empty folder. A folder with contents is refused. */
    fun delete(path: StoragePath)

    fun setModified(path: StoragePath, time: Long)

    /** True if both paths are one item, for example on a card where "A" and "a" are the same name. */
    fun isSame(a: StoragePath, b: StoragePath): Boolean

    fun syncFolder(path: StoragePath)

    /** Null if the storage does not say. */
    fun freeSpace(): Long?
}

/** The mark in a file that only holds a name. */
internal fun held(token: String) = "GoreeCloud Files holds this name: $token\n".toByteArray()

/** True if [found] is the mark of [token], or with [interrupted] what is left of it. */
internal fun isHeld(found: ByteArray, token: String, interrupted: Boolean): Boolean {
    val mark = held(token)
    if (found.contentEquals(mark)) return true
    return interrupted && found.size <= mark.size && (found.all { it == 0.toByte() } || found.contentEquals(mark.copyOf(found.size)))
}
