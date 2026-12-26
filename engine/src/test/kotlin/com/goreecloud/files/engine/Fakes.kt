// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import java.io.ByteArrayInputStream
import java.io.InputStream

/** The power goes out. It is not an exception that the engine may catch. */
class PowerLoss : Error()

/** Counts every single step of storage and journal, and can fail at any of them. */
class World {
    var steps = 0
    /** How often something waited for the disk. That is the slow part with small files. */
    var saves = 0
    var losePowerAt = -1
    var failAt = -1
    var goneAt = -1
    var goneStorage: String? = null
    var dead = false
    var time = 1_800_000_000_000L

    fun step(storage: String?) {
        if (dead) throw PowerLoss()
        steps++
        if (steps == losePowerAt) { dead = true; throw PowerLoss() }
        if (storage != null && steps == failAt) throw StorageProblem("made to fail")
        if (storage != null && goneAt in 1..steps && storage == goneStorage) throw StorageGone()
    }

    fun restart() { dead = false; losePowerAt = -1; failAt = -1; goneAt = -1; steps = 0 }
}

/**
 * A storage that forgets like a real one. After a power loss, contents that were not synced are zeros of the
 * right length, and names that were not synced may be back as they were.
 */
class FakeStorage(override val id: String, private val world: World, private val ignoreCase: Boolean = false) : Storage {
    class Node(val kind: Kind, var data: ByteArray = ByteArray(0), var modified: Long = 0) { var durable = true }

    val nodes = sortedMapOf<String, Node>()
    private class Change(val folder: String, val revert: () -> Unit)
    private val unsynced = ArrayList<Change>()
    var damageCopies = false
    var free: Long? = null
    var onRead: (String) -> Unit = {}

    private fun key(path: StoragePath) = if (ignoreCase) nodes.keys.firstOrNull { it.equals(path.toString(), true) } ?: path.toString() else path.toString()
    private fun node(path: StoragePath) = if (path.isRoot) Node(Kind.FOLDER) else nodes[key(path)]

    /** [half] forgets only the later half of the names, as a disk does that was just saving. */
    fun powerLoss(forgetNames: Boolean, half: Boolean = false) {
        if (forgetNames) unsynced.drop(if (half) unsynced.size / 2 else 0).asReversed().forEach { it.revert() }
        unsynced.clear()
        nodes.values.filter { !it.durable }.forEach { it.data = ByteArray(it.data.size); it.durable = true }
    }

    override fun stat(path: StoragePath): Entry? {
        world.step(id)
        return node(path)?.let { Entry(if (path.isRoot) "" else key(path).substringAfterLast('/'), it.kind, it.data.size.toLong(), it.modified) }
    }

    override fun list(path: StoragePath): List<Entry> {
        world.step(id)
        if (node(path)?.kind != Kind.FOLDER) throw NotThere()
        val start = if (path.isRoot) "" else key(path) + "/"
        return nodes.filter { it.key.startsWith(start) && '/' !in it.key.removePrefix(start) }
            .map { Entry(it.key.removePrefix(start), it.value.kind, it.value.data.size.toLong(), it.value.modified) }
    }

    override fun read(path: StoragePath): InputStream {
        world.step(id)
        val node = node(path)?.takeIf { it.kind == Kind.FILE } ?: throw NotThere()
        onRead(path.toString())
        return ByteArrayInputStream(node.data.copyOf())
    }

    override fun create(path: StoragePath): NewFile {
        world.step(id)
        needParent(path)
        if (node(path) != null) throw NameTaken()
        val node = Node(Kind.FILE, modified = world.time)
        put(path, node)
        world.step(id)
        return object : NewFile() {
            override fun write(b: Int) = write(byteArrayOf(b.toByte()), 0, 1)
            override fun write(b: ByteArray, off: Int, len: Int) {
                val half = len / 2
                add(b, off, half); world.step(id); add(b, off + half, len - half); world.step(id)
            }
            private fun add(b: ByteArray, off: Int, len: Int) {
                node.data += b.copyOfRange(off, off + len); node.durable = false; node.modified = world.time
            }
            override fun sync() {
                world.step(id)
                if (damageCopies && path.name.endsWith(".part") && node.data.isNotEmpty()) node.data[node.data.size / 2] = (node.data[node.data.size / 2] + 1).toByte()
                node.durable = true
                world.saves++
                world.step(id)
            }
        }
    }

    override fun makeFolder(path: StoragePath) {
        world.step(id)
        needParent(path)
        if (node(path) != null) throw NameTaken()
        put(path, Node(Kind.FOLDER))
        world.step(id)
    }

    override fun moveNew(from: StoragePath, to: StoragePath, token: String) {
        world.step(id)
        needParent(to)
        if (node(from) == null) throw NotThere()
        if (node(to) != null) throw NameTaken()
        if (node(from)!!.kind != Kind.FOLDER) {
            // The name is held by a small file first, as on a real storage. It is never saved by itself.
            val hold = Node(Kind.FILE, modified = world.time)
            put(to, hold)
            try {
                world.step(id)
                hold.data = held(token); hold.durable = false
                world.step(id)
            } catch (problem: StorageProblem) {
                nodes.remove(to.toString())
                throw problem
            }
            nodes.remove(to.toString())
        }
        val old = key(from)
        val moving = nodes.filterKeys { it == old || it.startsWith("$old/") }.toMap()
        moving.forEach { (k, v) -> nodes.remove(k); nodes[to.toString() + k.removePrefix(old)] = v }
        unsynced += Change(to.parent.toString()) { moving.forEach { (k, v) -> nodes.remove(to.toString() + k.removePrefix(old)); nodes[k] = v } }
        world.step(id)
    }

    override fun clearHeldName(to: StoragePath, token: String, interrupted: Boolean) {
        world.step(id)
        if (node(to)?.let { it.kind == Kind.FILE && isHeld(it.data, token, interrupted) } == true) delete(to)
    }

    override fun delete(path: StoragePath) {
        world.step(id)
        val k = key(path)
        val node = nodes[k] ?: throw NotThere()
        if (nodes.keys.any { it.startsWith("$k/") }) throw StorageProblem("the folder is not empty")
        nodes.remove(k)
        unsynced += Change(path.parent.toString()) { nodes[k] = node }
        world.step(id)
    }

    override fun setModified(path: StoragePath, time: Long) { world.step(id); node(path)!!.modified = time; world.step(id) }
    override fun isSame(a: StoragePath, b: StoragePath) = a == b || (node(a) != null && node(a) === node(b))
    override fun freeSpace() = free

    override fun syncFolder(path: StoragePath) {
        world.saves++
        world.step(id)
        // Like a file system with a journal: everything up to the last change in this folder is safe.
        val last = unsynced.indexOfLast { it.folder == path.toString() }
        repeat(last + 1) { unsynced.removeAt(0) }
        world.step(id)
    }

    private fun needParent(path: StoragePath) { if (node(path.parent)?.kind != Kind.FOLDER) throw NotThere() }
    private fun put(path: StoragePath, node: Node) {
        val k = path.toString()
        nodes[k] = node
        unsynced += Change(path.parent.toString()) { nodes.remove(k) }
    }

    fun file(path: String, text: String, modified: Long = 1_700_000_000_000L) = apply {
        path.split('/').dropLast(1).runningReduce { a, b -> "$a/$b" }.forEach { nodes.putIfAbsent(it, Node(Kind.FOLDER)) }
        nodes[path] = Node(Kind.FILE, text.toByteArray(), modified)
    }
    fun folder(path: String) = apply { file("$path/x", ""); nodes.remove("$path/x") }
    fun link(path: String) = apply { nodes[path] = Node(Kind.LINK) }

    /** Everything a person would see: names, kinds, contents and dates. */
    fun seen() = nodes.filterKeys { it != ".goreecloud-trash" && !it.startsWith(".goreecloud-trash/") }
        .map { (k, v) -> "$k ${v.kind} ${String(v.data).hashCode()} ${v.data.size} ${if (v.kind == Kind.FILE) v.modified else 0}" }
    /** Every content that still has a proper name, Trash included. The notes in Trash are not someone's files. */
    fun contents() = nodes.filter { it.value.kind == Kind.FILE && !it.key.endsWith(".part") && !(it.key.startsWith(".goreecloud-trash/") && it.key.endsWith("/note")) }.values.map { String(it.data) }
    fun parts() = nodes.keys.filter { it.endsWith(".part") }
}

class FakeJournal(private val world: World) : JournalStore {
    val all = sortedMapOf<String, ByteArray>()
    override fun ids() = all.keys.toList()
    override fun create(id: String) { world.step(null); check(all.put(id, ByteArray(0)) == null); world.step(null) }
    override fun add(id: String, lines: List<String>) {
        world.saves++
        world.step(null)
        val bytes = lines.joinToString("") { "$it\n" }.toByteArray()
        val before = all[id]!!
        try {
            all[id] = before + bytes.copyOf(bytes.size * 2 / 3) // An interrupted write leaves a torn end.
            world.step(null)
        } finally {
            if (!world.dead) all[id] = before + bytes
        }
        world.step(null)
    }
    override fun read(id: String) = all[id]!!.copyOf()
    override fun shorten(id: String, length: Int) { all[id] = all[id]!!.copyOf(length) }
    override fun delete(id: String) { all.remove(id) }
}
