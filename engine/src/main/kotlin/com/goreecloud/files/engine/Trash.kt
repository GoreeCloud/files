// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

/** [original] and [deleted] are null if the note is missing or damaged. The item can still be rescued. */
data class TrashItem(val storage: String, val key: String, val original: StoragePath?, val deleted: Long?, val entry: Entry)

/**
 * Trash lies on the same storage as the file, so putting something there is one step and needs no space.
 * Each item has its own folder with a note of where it was. The note also works without the journal.
 */
class Trash(private val clock: () -> Long) {
    internal fun content(key: String) = FOLDER.child(key).child(CONTENT)

    internal fun put(storage: Storage, path: StoragePath, key: String) {
        val folder = FOLDER.child(key)
        val note = folder.child(NOTE)
        makeIfMissing(storage, FOLDER)
        makeIfMissing(storage, folder)
        if (storage.stat(content(key)) != null) throw NameTaken()
        if (storage.stat(note) != null) storage.delete(note) // From an interrupted try. The content is not here yet.
        storage.create(note).use {
            it.write((Line.write(listOf("1", path.toString(), clock().toString())) + "\n").toByteArray())
            it.sync()
        }
        storage.syncFolder(folder)
        storage.moveNew(path, content(key), key)
        storage.syncFolder(folder)
        storage.syncFolder(path.parent)
    }

    fun list(storage: Storage): List<TrashItem> {
        if (storage.stat(FOLDER)?.kind != Kind.FOLDER) return emptyList()
        return storage.list(FOLDER).mapNotNull { entry -> if (StoragePath.isSafeName(entry.name)) item(storage, entry.name) else null }
    }

    /** Deletes for good. Only items older than [days], and never one without a date or with a date in the future. */
    fun empty(storage: Storage, days: Int): Int {
        require(days >= 0)
        val limit = days * 24L * 60 * 60 * 1000
        return list(storage).count { item ->
            val age = clock() - (item.deleted ?: return@count false)
            (age >= limit).also { if (it) deleteForGood(storage, item.key) }
        }
    }

    fun deleteForGood(storage: Storage, key: String) {
        val folder = FOLDER.child(key)
        deleteTree(storage, content(key))
        if (storage.stat(folder.child(NOTE)) != null) storage.delete(folder.child(NOTE))
        storage.delete(folder)
        storage.syncFolder(FOLDER)
    }

    /** After an item was put back, its empty folder goes too. */
    internal fun tidy(storage: Storage, key: String) {
        if (storage.stat(content(key)) == null && storage.stat(FOLDER.child(key)) != null) deleteForGood(storage, key)
    }

    private fun item(storage: Storage, key: String): TrashItem? {
        val entry = storage.stat(content(key)) ?: return null
        val unknown = TrashItem(storage.id, key, null, null, entry)
        val note = FOLDER.child(key).child(NOTE)
        val size = storage.stat(note)?.takeIf { it.kind == Kind.FILE }?.size ?: return unknown
        if (size > MAX_NOTE) return unknown
        val text = storage.read(note).use { String(it.readBytes(), Charsets.UTF_8) }
        val fields = Line.read(text.trimEnd('\n'))?.takeIf { it.size == 3 } ?: return unknown
        val original = try { StoragePath.of(fields[1]) } catch (_: UnsafeName) { return unknown }
        return TrashItem(storage.id, key, original, fields[2].toLongOrNull(), entry)
    }

    /** Never follows a link: a link is deleted, not what it points to. */
    private fun deleteTree(storage: Storage, path: StoragePath) {
        val entry = storage.stat(path) ?: return
        if (entry.kind == Kind.FOLDER) storage.list(path).forEach { deleteTree(storage, path.child(it.name)) }
        storage.delete(path)
    }

    companion object {
        val FOLDER = StoragePath.of(".goreecloud-trash")
        internal const val CONTENT = "content"
        private const val NOTE = "note"
        private const val MAX_NOTE = 64L * 1024

        private fun makeIfMissing(storage: Storage, path: StoragePath) {
            if (storage.stat(path)?.kind == Kind.FOLDER) return
            try {
                storage.makeFolder(path)
            } catch (taken: NameTaken) {
                if (storage.stat(path)?.kind != Kind.FOLDER) throw taken
            }
            storage.syncFolder(path.parent)
        }
    }
}
