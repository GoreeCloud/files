// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import com.goreecloud.files.engine.Refused.Reason

/** Turns a wish into a list of steps. It only looks and asks. Nothing is changed here. */
internal class Planner(private val storage: (String) -> Storage, private val decide: Decide, private val id: String) {
    private val items = ArrayList<Item>()
    private val claimed = HashSet<Place>()

    fun bring(chosen: List<Place>, into: Place, move: Boolean): List<Item> {
        val to = storage(into.storage)
        if (into.path.touchesTrash) throw Refused(Reason.IN_TRASH)
        if (!into.path.isRoot && to.stat(into.path)?.kind != Kind.FOLDER) throw Refused(Reason.NOT_A_FOLDER)
        for (from in withoutNested(chosen)) {
            val source = storage(from.storage)
            val entry = check(source, from)
            if (entry.kind == Kind.FOLDER && from.storage == into.storage) {
                var up = into.path
                while (true) {
                    if (source.isSame(up, from.path)) throw Refused(Reason.INTO_ITSELF)
                    if (up.isRoot) break
                    up = up.parent
                }
            }
            val target = Place(into.storage, into.path.child(from.path.name))
            if (move && target == from) throw Refused(Reason.ALREADY_THERE)
            node(from, entry, target, move)
        }
        return items
    }

    fun toTrash(chosen: List<Place>): List<Item> {
        for (from in withoutNested(chosen)) trashItem(from, check(storage(from.storage), from))
        return items
    }

    /** The opposite of [done]. What was replaced comes back last, when its place is free again. */
    fun back(done: Operation): List<Item> {
        done.items.filter { it.action == Action.FOLDER && it.removeFrom && it.state.arrived && (it.state == State.DONE || existing(it.from) == null) }
            .forEach { items += Item(Action.FOLDER, it.to, it.from, Kind.FOLDER, 0, 0) }
        for (item in done.items.asReversed()) {
            if (!item.state.arrived) continue
            when (item.action) {
                Action.RENAME, Action.TRASH -> present(item) { items += Item(Action.RENAME, item.to, item.from, it.kind, it.size, it.modified) }
                Action.TRANSFER, Action.COPY -> present(item) {
                    // The place itself decides: an original can be gone although the journal could not say so any more.
                    val only = item.action == Action.TRANSFER && existing(item.from) == null
                    if (item.leftBehindNothing || only) items += Item(Action.TRANSFER, item.to, item.from, it.kind, it.size, it.modified)
                    else trashItem(item.to, it)
                }
                else -> Unit
            }
        }
        for (item in done.items.asReversed()) {
            if (item.action == Action.FOLDER && item.made) items += Item(Action.DROP_FOLDER, item.to, item.to, Kind.FOLDER, 0, 0, late = true)
        }
        done.items.forEachIndexed { i, item ->
            item.trashed.forEachIndexed { n, place ->
                val kept = Place(place.storage, Trash.FOLDER.child(oldKey(done.id, i, n)).child(Trash.CONTENT))
                storage(place.storage).stat(kept.path)?.let {
                    items += Item(Action.RENAME, kept, place, it.kind, it.size, it.modified, late = true)
                }
            }
        }
        return items
    }

    private fun present(item: Item, use: (Entry) -> Unit) {
        val now = storage(item.to.storage).stat(item.to.path)
        if (now == null) items += Item(Action.LEAVE, item.to, item.from, item.kind, 0, 0, note = Note.NOT_THERE) else use(now)
    }

    private fun trashItem(from: Place, entry: Entry) {
        val content = Trash.FOLDER.child("$id-${items.size}").child(Trash.CONTENT)
        items += Item(Action.TRASH, from, Place(from.storage, content), entry.kind, entry.size, entry.modified)
    }

    private fun node(from: Place, entry: Entry, target: Place, move: Boolean) {
        // A harmful server could invent folders without end. Refused before anything happens.
        if (items.size >= MAX_ITEMS || from.path.parts.size > MAX_DEPTH) throw Refused(Reason.TOO_LARGE)
        val sameStorage = from.storage == target.storage
        when {
            move && sameStorage -> {
                if (entry.kind == Kind.FOLDER && existing(target)?.kind == Kind.FOLDER) return folder(from, target, true)
                settle(from, entry, target) { to, replace ->
                    items += Item(Action.RENAME, from, to, entry.kind, entry.size, entry.modified, replace)
                }
            }
            entry.kind == Kind.FOLDER -> folder(from, target, move)
            entry.kind == Kind.FILE -> settle(from, entry, target) { to, replace ->
                val action = if (move) Action.TRANSFER else Action.COPY
                items += Item(action, from, to, entry.kind, entry.size, entry.modified, replace)
            }
            else -> leave(from, target, entry, Note.CANNOT_COPY_KIND)
        }
    }

    private fun folder(from: Place, target: Place, move: Boolean) {
        val source = storage(from.storage)
        fun fill(to: Place, replace: Boolean) {
            items += Item(Action.FOLDER, from, to, Kind.FOLDER, 0, 0, replace, removeFrom = move)
            for (child in source.list(from.path).sortedBy { it.name }) {
                // A name that cannot be used here keeps its file, and with it the folder, where it is.
                if (!StoragePath.isSafeName(child.name)) leave(from, to, child, Note.UNSAFE_NAME)
                else node(Place(from.storage, from.path.child(child.name)), child, Place(to.storage, to.path.child(child.name)), move)
            }
        }
        val there = existing(target)
        if (there == null || there.kind == Kind.FOLDER) {
            if (there == null) claimed += target
            fill(target, false)
        } else settle(from, Entry(from.path.name, Kind.FOLDER, 0, 0), target, ::fill)
    }

    private fun settle(from: Place, entry: Entry, target: Place, use: (Place, Boolean) -> Unit) {
        val to = storage(target.storage)
        val there = existing(target)
        if (there == null) {
            // Two chosen items with one name: both are kept, without asking.
            val free = if (claimed.add(target)) target else another(to, target)
            return use(free, false)
        }
        val same = from.storage == target.storage && to.isSame(from.path, target.path)
        val canReplace = !same && !(there.kind == Kind.FOLDER && entry.kind != Kind.FOLDER) && target !in claimed
        when (decide.choose(Conflict(target, there, from, entry, canReplace))) {
            Choice.SKIP -> leave(from, target, entry, Note.SKIPPED_BY_CHOICE)
            Choice.KEEP_BOTH -> use(another(to, target), false)
            Choice.REPLACE -> if (canReplace) { claimed += target; use(target, true) }
                else leave(from, target, entry, if (same) Note.SAME_ITEM else Note.NAME_TAKEN)
        }
    }

    private fun another(to: Storage, target: Place): Place =
        Place(to.id, Engine.freeName(to, target.path) { Place(to.id, it) in claimed }).also { claimed += it }

    /** A folder that this plan will make does not count as existing yet. */
    private fun existing(place: Place) = try {
        storage(place.storage).stat(place.path)
    } catch (_: NotThere) {
        null
    }

    private fun leave(from: Place, to: Place, entry: Entry, why: Note) {
        items += Item(Action.LEAVE, from, to, entry.kind, entry.size, entry.modified, note = why)
    }

    private fun check(storage: Storage, place: Place): Entry {
        if (place.path.isRoot) throw Refused(Reason.WHOLE_STORAGE)
        if (place.path.touchesTrash) throw Refused(Reason.IN_TRASH)
        return storage.stat(place.path) ?: throw Refused(Reason.NOT_THERE)
    }

    private fun withoutNested(chosen: List<Place>): List<Place> {
        val all = chosen.toSet()
        return all.filter { one ->
            var up = one.path
            while (!up.isRoot) {
                up = up.parent
                if (Place(one.storage, up) in all) return@filter false
            }
            true
        }
    }

    private companion object {
        const val MAX_ITEMS = 1_000_000
        const val MAX_DEPTH = 1_000
    }

    private val StoragePath.touchesTrash get() = this == Trash.FOLDER || isInside(Trash.FOLDER)
}

internal fun oldKey(id: String, i: Int, n: Int) = "$id-$i-$n"
