// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import java.io.IOException
import java.security.MessageDigest

/**
 * Copies, moves, deletes and undoes, without ever losing the only copy of a file.
 *
 * The rules:
 * 1. Nothing starts before the whole plan is in the journal.
 * 2. Nothing is ever replaced. An old file with the same name goes to Trash first, and only if a person said so.
 * 3. An original is removed only after every copy of the operation was read back and matched.
 * 4. After an interruption, the real files are looked at again. If the answer is not clear, nothing is removed.
 *
 * Only one engine may use a journal at a time. It never runs two operations at once.
 */
class Engine(
    storages: List<Storage>,
    private val journal: JournalStore,
    private val clock: () -> Long = System::currentTimeMillis,
    private val newId: () -> String = { java.util.UUID.randomUUID().toString().replace("-", "") },
) {
    private val storages = storages.associateBy { it.id }
    val trash = Trash(clock)

    /** How many finished steps are saved to disk together. */
    internal var saveTogether = 64

    fun copy(from: List<Place>, into: Place, decide: Decide, pause: Pause = Pause(), watch: Watch = Watch {}) =
        start(Work.COPY, null, decide, pause, watch) { Planner(this::storage, decide, it).bring(from, into, move = false) }

    fun move(from: List<Place>, into: Place, decide: Decide, pause: Pause = Pause(), watch: Watch = Watch {}) =
        start(Work.MOVE, null, decide, pause, watch) { Planner(this::storage, decide, it).bring(from, into, move = true) }

    fun delete(items: List<Place>, pause: Pause = Pause(), watch: Watch = Watch {}) =
        start(Work.TRASH, null, NEVER_REPLACE, pause, watch) { Planner(this::storage, NEVER_REPLACE, it).toTrash(items) }

    /** Continues an operation that was paused, interrupted or needs attention. Failed items are tried again. */
    @Synchronized
    fun resume(id: String, decide: Decide, pause: Pause = Pause(), watch: Watch = Watch {}): Report {
        val operation = load(id) ?: throw Refused(Refused.Reason.NOT_THERE)
        if (operation.end != null) return report(operation)
        // An undo never replaces anything, whoever continues it.
        val asks = operation.work == Work.COPY || operation.work == Work.MOVE
        return run(operation, if (asks) decide else NEVER_REPLACE, pause, watch, again = true)
    }

    /** Ends an unfinished operation. Every original that is still there stays, and finished copies stay too. */
    @Synchronized
    fun stop(id: String): Report {
        val operation = load(id) ?: throw Refused(Refused.Reason.NOT_THERE)
        if (operation.end != null) return report(operation)
        operation.items.forEachIndexed { i, item ->
            if (item.state != State.PUBLISHED && item.state != State.DONE) {
                val to = storages[item.to.storage] ?: return@forEachIndexed
                attempt { settleRename(operation, i, item) || settleTrash(operation, i, item) || settleCopy(operation, i, item) }
                if (item.state == State.PUBLISHED || item.state == State.DONE) return@forEachIndexed
                attempt { clearHeld(operation, i, item, to) }
                attempt { dropPart(to, item, operation.id, i) }
            }
        }
        finish(operation, Outcome.STOPPED)
        return report(operation)
    }

    /**
     * What would keep an undo from putting everything back. Empty means that nothing is in the way.
     * This and [history] can be called while another operation runs.
     */
    fun checkUndo(id: String): List<ItemReport> {
        val operation = undoable(id, repair = false)
        val problems = ArrayList<ItemReport>()
        val leaving = operation.items.filter { it.state.arrived && it.action != Action.FOLDER }.map { it.to }.toSet()
        for (item in operation.items) {
            if (!item.state.arrived || item.action == Action.FOLDER) continue
            fun problem(note: Note) { problems += ItemReport(item.to, item.from, item.state, note) }
            val at = storages[item.to.storage]
            val back = storages[item.from.storage]
            if (at == null || back == null) { problem(Note.STORAGE_ERROR); continue }
            try {
                val now = at.stat(item.to.path)
                if (now == null) problem(Note.NOT_THERE)
                else if (item.leftBehindNothing && item.from !in leaving && back.stat(item.from.path) != null) problem(Note.NAME_TAKEN)
            } catch (_: IOException) {
                problem(Note.STORAGE_ERROR)
            }
        }
        return problems
    }

    /** Puts everything back. What is in the way is never replaced: that item stays where it is and is reported. */
    @Synchronized
    fun undo(id: String, pause: Pause = Pause(), watch: Watch = Watch {}): Report {
        val operation = undoable(id)
        return start(Work.UNDO, id, NEVER_REPLACE, pause, watch) { Planner(this::storage, NEVER_REPLACE, it).back(operation) }
    }

    fun history(): List<Report> {
        val all = journal.ids().mapNotNull { id ->
            try {
                load(id, repair = false)
            } catch (_: JournalDamaged) {
                Operation(id, Work.MOVE, 0, null, emptyList(), Outcome.DAMAGED)
            }
        }
        val undone = all.filter { it.undoes != null && it.end == Outcome.DONE }.associate { it.undoes to it.id }
        return all.sortedByDescending { it.started }.map { report(it, undone[it.id]) }
    }

    /** Forgets finished operations. They can no longer be undone. Files are not touched. */
    @Synchronized
    fun forget(id: String) {
        if (load(id)?.end == null) throw Refused(Refused.Reason.NOT_FINISHED)
        journal.delete(id)
    }

    // ---- running

    @Synchronized
    private fun start(work: Work, undoes: String?, decide: Decide, pause: Pause, watch: Watch, plan: (String) -> List<Item>): Report {
        val id = newId()
        require(OperationId.matches(id))
        val operation = Operation(id, work, clock(), undoes, plan(id), null)
        if (operation.items.isEmpty()) throw Refused(if (undoes != null) Refused.Reason.NOTHING_TO_UNDO else Refused.Reason.NOTHING_CHOSEN)
        checkSpace(operation)
        journal.create(id)
        journal.add(id, listOf(line("begin", "1", work.name, operation.started.toString(), undoes ?: "")) +
            operation.items.map { line("item", *it.fields().toTypedArray()) })
        journal.add(id, listOf(line("planned", operation.items.size.toString())))
        return run(operation, decide, pause, watch, again = false)
    }

    private fun run(operation: Operation, decide: Decide, pause: Pause, watch: Watch, again: Boolean): Report {
        val run = Run(operation, decide, pause, watch)
        val outcome = try {
            operation.items.forEachIndexed { i, item -> if (!item.late) run.work(i, item, again) }
            run.saveAll()
            // One failure keeps every original where it is.
            if (operation.items.any { !it.late && it.state == State.FAILED }) Outcome.NEEDS_YOU
            else {
                run.removeOriginals()
                run.saveAll()
                operation.items.forEachIndexed { i, item -> if (item.late) run.work(i, item, again) }
                run.saveAll()
                if (operation.items.any { it.state == State.FAILED }) Outcome.NEEDS_YOU else Outcome.DONE
            }
        } catch (_: StorageGone) {
            Outcome.PAUSED
        } catch (_: Paused) {
            run.saveAll()
            Outcome.PAUSED
        }
        if (outcome == Outcome.DONE) finish(operation, outcome)
        return report(operation, outcome = outcome)
    }

    private inner class Run(val operation: Operation, val decide: Decide, val pause: Pause, val watch: Watch) {
        private val buffer = ByteArray(BLOCK)
        private var bytes = 0L
        private var told = 0L
        private val things = operation.items.count { it.action != Action.FOLDER }
        private var copied = 0
        private var checked = 0
        private var removed = 0

        init { operation.items.forEach { count(it, 1) } }

        /** Finished steps that are not on disk yet. An interruption finds them again by looking at the files. */
        private val unsaved = ArrayList<Int>()
        private val unsavedFolders = LinkedHashSet<Place>()

        /** Like [step], but saved together with others. Saving each tiny step alone makes many small files very slow. */
        private fun later(i: Int, item: Item, state: State, folder: Place, other: Place? = null) {
            item.state = state
            item.reason = null
            unsaved += i
            unsavedFolders += folder
            if (other != null) unsavedFolders += other
        }

        /** Names first, then the journal: what the journal says is always true. */
        fun saveAll() {
            if (unsaved.isEmpty()) return
            val steps = unsaved.toList()
            try {
                unsavedFolders.forEach { storage(it.storage).syncFolder(it.path) }
                journal.add(operation.id, steps.map { line("step", it.toString(), operation.items[it].state.name, "", "") })
            } catch (gone: StorageGone) {
                throw gone
            } catch (_: StorageProblem) {
                // Not certain, so these are looked at again when the operation is continued. No original goes before that.
                for (i in steps) {
                    count(operation.items[i], -1)
                    step(i, operation.items[i], State.FAILED, Note.STORAGE_ERROR)
                    count(operation.items[i], 1)
                }
            } finally {
                unsaved.clear()
                unsavedFolders.clear()
            }
        }

        private fun saveSome() { if (unsaved.size >= saveTogether) saveAll() }

        fun work(i: Int, item: Item, again: Boolean) {
            if (item.state == State.PUBLISHED || item.state == State.DONE || item.state == State.SKIPPED) return
            checkPause()
            count(item, -1)
            try {
                when (item.action) {
                    Action.COPY, Action.TRANSFER -> copyFile(i, item, again)
                    Action.RENAME -> rename(i, item, again)
                    Action.TRASH -> toTrash(i, item)
                    Action.FOLDER -> makeFolder(i, item)
                    Action.DROP_FOLDER -> dropFolder(i, item)
                    Action.LEAVE -> skip(i, item, item.note ?: Note.CANNOT_COPY_KIND)
                }
            } catch (gone: StorageGone) {
                throw gone
            } catch (problem: StorageProblem) {
                cleanUp(i, item)
                if (problem is Skipped) skip(i, item, problem.note) else step(i, item, State.FAILED, reason(problem))
            } finally {
                count(item, 1)
            }
            saveSome()
            tell()
        }

        private fun cleanUp(i: Int, item: Item) {
            val to = storage(item.to.storage)
            attempt { dropPart(to, item, operation.id, i) }
            attempt { to.clearHeldName(item.to.path, token(operation.id, i)) }
        }

        private fun copyFile(i: Int, item: Item, again: Boolean) {
            val from = storage(item.from.storage)
            val to = storage(item.to.storage)
            val part = part(item, operation.id, i)
            if (again) {
                clearHeld(operation, i, item, to)
                if (settleCopy(operation, i, item) { checkPause() }) return
                if (to.stat(part) == null) item.state = State.WAITING
                if (item.state != State.COPIED) dropPart(to, item, operation.id, i)
            }
            if (item.state != State.COPIED || sum(to, part) != item.sum) {
                dropPart(to, item, operation.id, i)
                val sum = copyToPart(item, from, to, part)
                if (sum(to, part) != sum) throw Failed(Note.COPY_DIFFERS)
                item.sum = sum
                journal.add(operation.id, listOf(
                    line("seen", i.toString(), item.size.toString(), item.modified.toString(), item.seenAt.toString()),
                    line("step", i.toString(), State.COPIED.name, "", sum)))
                item.state = State.COPIED
                item.reason = null
            }
            publish(i, item, to) { to.moveNew(part, item.to.path, token(operation.id, i)) }
            later(i, item, State.PUBLISHED, item.to.parent)
        }

        /** Returns the checksum of what was read, or fails if the original changed while it was read. */
        private fun copyToPart(item: Item, from: Storage, to: Storage, part: StoragePath): String {
            val source = item.from.path
            repeat(TRIES) {
                val seenAt = clock()
                val before = from.stat(source)?.takeIf { it.kind == Kind.FILE } ?: throw NotThere()
                val digest = MessageDigest.getInstance(CHECKSUM)
                from.read(source).use { input ->
                    to.create(part).use { output ->
                        while (true) {
                            val n = input.read(buffer)
                            if (n < 0) break
                            digest.update(buffer, 0, n)
                            output.write(buffer, 0, n)
                            bytes += n
                            if (bytes - told >= TELL_EVERY) tell()
                            checkPause()
                        }
                        output.sync()
                    }
                }
                val after = from.stat(source)
                if (after != null && after.size == before.size && after.modified == before.modified) {
                    to.setModified(part, before.modified)
                    item.seen(before.size, before.modified, seenAt)
                    return digest.digest().hex()
                }
                to.delete(part)
            }
            throw Failed(Note.CHANGED_MEANWHILE)
        }

        private fun rename(i: Int, item: Item, again: Boolean) {
            val storage = storage(item.from.storage)
            if (again && settleRename(operation, i, item)) return tidyTrash(item)
            if (storage.stat(item.from.path) == null) throw NotThere()
            publish(i, item, storage) { storage.moveNew(item.from.path, item.to.path, token(operation.id, i)) }
            // The new name first: whatever happens in between, the file has at least one name.
            if (!item.from.path.isInside(Trash.FOLDER)) return later(i, item, State.DONE, item.to.parent, item.from.parent)
            storage.syncFolder(item.to.path.parent)
            storage.syncFolder(item.from.path.parent)
            step(i, item, State.DONE)
            tidyTrash(item)
        }

        private fun tidyTrash(item: Item) {
            val from = item.from.path
            if (from.isInside(Trash.FOLDER)) attempt { trash.tidy(storage(item.from.storage), from.parent.name) }
        }

        /** Runs [move]. If the name is taken, the old item goes to Trash, a new name is used, or the item is skipped. */
        private fun publish(i: Int, item: Item, to: Storage, move: () -> Unit) {
            repeat(MAX_NAMES) {
                if (item.replace) {
                    val old = to.stat(item.to.path)
                    if (old != null) trashOld(i, item, to)
                }
                try {
                    return move()
                } catch (_: NameTaken) {
                    val existing = to.stat(item.to.path) ?: return@repeat
                    write("taken", i)
                    item.taken = true
                    when (decide.choose(Conflict(item.to, existing, item.from, Entry(item.from.path.name, item.kind, item.size, item.modified), true))) {
                        Choice.SKIP -> throw Skipped(if (decide === NEVER_REPLACE) Note.NAME_TAKEN else Note.SKIPPED_BY_CHOICE)
                        Choice.KEEP_BOTH -> {
                            item.to = Place(to.id, freeName(to, item.to.path) { false })
                            write("name", i, item.to.path.toString())
                            item.taken = false
                        }
                        Choice.REPLACE -> { item.replace = true; write("replace", i) }
                    }
                }
            }
            throw NameTaken()
        }

        private fun trashOld(i: Int, item: Item, to: Storage) {
            if (to.id == item.from.storage && to.isSame(item.to.path, item.from.path)) throw Failed(Note.SAME_ITEM)
            // An interrupted try left its place in Trash empty. It is used again.
            val last = item.trashed.size - 1
            if (last >= 0) oldKey(operation.id, i, last).let { to.clearHeldName(trash.content(it), it, interrupted = true) }
            val again = last >= 0 && item.trashed[last].path == item.to.path && to.stat(trash.content(oldKey(operation.id, i, last))) == null
            val key = oldKey(operation.id, i, if (again) last else last + 1)
            if (!again) {
                // The journal knows the place in Trash before the file goes there.
                item.trashed += Place(to.id, item.to.path)
                write("old", i, item.to.path.toString())
            }
            trash.put(to, item.to.path, key)
            item.replace = false
            write("oldgone", i)
            item.taken = false
        }

        private fun toTrash(i: Int, item: Item) {
            val storage = storage(item.from.storage)
            val key = item.to.path.parent.name
            if (settleTrash(operation, i, item)) return
            if (storage.stat(item.from.path) == null) throw NotThere()
            storage.clearHeldName(item.to.path, key, interrupted = true)
            trash.put(storage, item.from.path, key)
            step(i, item, State.DONE)
        }

        private fun makeFolder(i: Int, item: Item) {
            val to = storage(item.to.storage)
            when (to.stat(item.to.path)?.kind) {
                Kind.FOLDER -> Unit
                null -> make(i, item, to)
                else -> {
                    if (!item.replace) throw NameTaken()
                    trashOld(i, item, to)
                    make(i, item, to)
                }
            }
            step(i, item, if (item.removeFrom) State.PUBLISHED else State.DONE)
        }

        private fun make(i: Int, item: Item, to: Storage) {
            // Written first: if the folder exists after an interruption, it is ours. An undo removes it only if it is empty.
            item.made = true
            write("made", i)
            to.makeFolder(item.to.path)
            to.syncFolder(item.to.path.parent)
        }

        private fun dropFolder(i: Int, item: Item) {
            val storage = storage(item.from.storage)
            if (storage.stat(item.from.path)?.kind == Kind.FOLDER) {
                if (storage.list(item.from.path).isNotEmpty()) return skip(i, item, Note.NOT_EMPTY)
                storage.delete(item.from.path)
                storage.syncFolder(item.from.path.parent)
            }
            step(i, item, State.DONE)
        }

        /** Runs only when every copy was checked or skipped. */
        fun removeOriginals() {
            val items = operation.items
            items.forEachIndexed { i, item ->
                if (item.action == Action.TRANSFER && item.state == State.PUBLISHED) {
                    checkPause()
                    count(item, -1)
                    try { removeOriginal(i, item) } finally { count(item, 1) }
                    saveSome()
                    tell()
                }
            }
            saveAll()
            for (i in items.indices.reversed()) {
                val item = items[i]
                if (item.action != Action.FOLDER || !item.removeFrom || item.state != State.PUBLISHED) continue
                val from = storage(item.from.storage)
                if (from.stat(item.from.path)?.kind == Kind.FOLDER && from.list(item.from.path).isEmpty()) {
                    from.delete(item.from.path)
                    from.syncFolder(item.from.path.parent)
                }
                step(i, item, State.DONE)
            }
        }

        private fun removeOriginal(i: Int, item: Item) {
            val from = storage(item.from.storage)
            val to = storage(item.to.storage)
            val original = from.stat(item.from.path)
            val copy = to.stat(item.to.path)
            // Gone already means that it was removed just before an interruption.
            if (original != null) {
                val unchanged = original.kind == Kind.FILE && original.size == item.size && original.modified == item.modified
                // Someone changed the original after it was planned. It may hold something new, so it stays.
                if (!unchanged) return step(i, item, State.DONE, Note.CHANGED_MEANWHILE)
                if (copy == null || copy.kind != Kind.FILE || copy.size != original.size) return step(i, item, State.DONE, Note.UNCERTAIN)
                // Dates are too coarse to show a change right after another one, so a fresh file is read again.
                if (item.modified > item.seenAt - RECENT && sum(from, item.from.path) != item.sum) return step(i, item, State.DONE, Note.CHANGED_MEANWHILE)
                from.delete(item.from.path)
            }
            later(i, item, State.DONE, item.from.parent)
        }

        private fun skip(i: Int, item: Item, why: Note) = step(i, item, State.SKIPPED, why)

        private fun step(i: Int, item: Item, state: State, reason: Note? = null) {
            write("step", i, state.name, reason?.name ?: "", "")
            item.state = state
            item.reason = reason
        }

        private fun write(what: String, i: Int, vararg more: String) = journal.add(operation.id, listOf(line(what, i.toString(), *more)))

        private fun checkPause() { if (pause.wanted) throw Paused() }

        /** Counted along the way: counting everything again after each file would make large folders very slow. */
        private fun count(item: Item, by: Int) {
            if (item.action == Action.FOLDER) return
            if (item.state == State.COPIED || item.state.arrived) copied += by
            if (item.state.arrived) checked += by
            if (item.action == Action.TRANSFER && item.state == State.DONE) removed += by
        }

        private fun tell() {
            told = bytes
            watch.progress(Progress(things, copied, checked, removed, bytes))
        }

        private fun sum(storage: Storage, path: StoragePath) = sum(storage, path, buffer) { checkPause() }

        private fun reason(problem: StorageProblem) = when (problem) {
            is Failed -> problem.note
            is NotThere -> Note.NOT_THERE
            is NameTaken -> Note.NAME_TAKEN
            else -> Note.STORAGE_ERROR
        }
    }

    /**
     * Removes the small file that only held the final name. After an interruption it can be cut off or empty.
     * That is accepted as ours only if the move did not happen yet and the name was free before.
     */
    private fun clearHeld(operation: Operation, i: Int, item: Item, to: Storage) {
        if (item.action == Action.TRASH) return to.clearHeldName(item.to.path, item.to.path.parent.name, to.stat(item.from.path) != null)
        val waiting = if (item.action == Action.RENAME) item.from.path else part(item, operation.id, i)
        val free = !item.taken && !item.replace && (item.action == Action.RENAME || item.state == State.COPIED)
        to.clearHeldName(item.to.path, token(operation.id, i), interrupted = free && to.stat(waiting) != null)
    }

    /** True if a rename had already happened when the operation was interrupted. */
    private fun settleRename(operation: Operation, i: Int, item: Item): Boolean {
        if (item.action != Action.RENAME) return false
        val storage = storages[item.from.storage] ?: return false
        clearHeld(operation, i, item, storage)
        if (storage.stat(item.from.path) != null) return false
        val there = storage.stat(item.to.path) ?: throw NotThere()
        if (there.kind != item.kind || (item.kind == Kind.FILE && (there.size != item.size || there.modified != item.modified))) throw Failed(Note.UNCERTAIN)
        storage.syncFolder(item.to.path.parent)
        storage.syncFolder(item.from.path.parent)
        journal.add(operation.id, listOf(line("step", i.toString(), State.DONE.name, "", "")))
        item.state = State.DONE
        item.reason = null
        return true
    }

    /** True if the item had already reached Trash when the operation was interrupted. */
    private fun settleTrash(operation: Operation, i: Int, item: Item): Boolean {
        if (item.action != Action.TRASH) return false
        val storage = storages[item.from.storage] ?: return false
        if (storage.stat(item.from.path) != null || storage.stat(item.to.path) == null) return false
        journal.add(operation.id, listOf(line("step", i.toString(), State.DONE.name, "", "")))
        item.state = State.DONE
        item.reason = null
        return true
    }

    /** True if a checked copy already had its final name. Only equal contents count as proof. */
    private fun settleCopy(operation: Operation, i: Int, item: Item, each: () -> Unit = {}): Boolean {
        if ((item.action != Action.COPY && item.action != Action.TRANSFER) || item.sum == null) return false
        val to = storages[item.to.storage] ?: return false
        if (to.stat(part(item, operation.id, i)) != null || to.stat(item.to.path)?.kind != Kind.FILE) return false
        if (sum(to, item.to.path, ByteArray(BLOCK), each) != item.sum) return false
        to.syncFolder(item.to.path.parent)
        journal.add(operation.id, listOf(line("step", i.toString(), State.PUBLISHED.name, "", "")))
        item.state = State.PUBLISHED
        item.reason = null
        return true
    }

    private fun sum(storage: Storage, path: StoragePath, buffer: ByteArray, each: () -> Unit): String {
        val digest = MessageDigest.getInstance(CHECKSUM)
        storage.read(path).use { input ->
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                digest.update(buffer, 0, n)
                each()
            }
        }
        return digest.digest().hex()
    }

    private fun dropPart(to: Storage, item: Item, id: String, i: Int) {
        if (item.action != Action.COPY && item.action != Action.TRANSFER) return
        val part = part(item, id, i)
        if (to.stat(part)?.kind == Kind.FILE) to.delete(part)
    }

    private fun checkSpace(operation: Operation) {
        operation.items.filter { it.action == Action.COPY || it.action == Action.TRANSFER }.groupBy { it.to.storage }.forEach { (id, items) ->
            val free = storage(id).freeSpace() ?: return@forEach
            if (items.sumOf { it.size } > free) throw Refused(Refused.Reason.NOT_ENOUGH_SPACE)
        }
    }

    private fun finish(operation: Operation, outcome: Outcome) {
        journal.add(operation.id, listOf(line("end", outcome.name)))
        operation.end = outcome
    }

    // ---- reading the journal

    /** Null if the operation was never fully planned. Then nothing had happened yet, and its journal is removed. */
    private fun load(id: String, repair: Boolean = true): Operation? {
        if (id !in journal.ids()) return null
        val bytes = journal.read(id)
        val lines = Line.readAll(bytes)
        val planned = lines.good.any { it[0] == "planned" }
        if (!planned) {
            if (lines.damaged && lines.good.any { it[0] == "step" }) throw JournalDamaged()
            if (repair) journal.delete(id)
            return null
        }
        if (lines.damaged) throw JournalDamaged()
        if (repair && lines.goodLength < bytes.size) journal.shorten(id, lines.goodLength)
        try {
            return replay(id, lines.good)
        } catch (_: RuntimeException) {
            throw JournalDamaged()
        } catch (_: UnsafeName) {
            throw JournalDamaged()
        }
    }

    private fun replay(id: String, lines: List<List<String>>): Operation {
        val begin = lines.first()
        check(begin[0] == "begin" && begin[1] == "1")
        val items = ArrayList<Item>()
        var end: Outcome? = null
        for (line in lines.drop(1)) {
            if (line[0] == "item") { items += Item.read(line.drop(1)); continue }
            if (line[0] == "planned") { check(line[1].toInt() == items.size); continue }
            if (line[0] == "end") { end = Outcome.valueOf(line[1]); continue }
            val item = items[line[1].toInt()]
            when (line[0]) {
                "step" -> {
                    item.state = State.valueOf(line[2])
                    item.reason = line[3].ifEmpty { null }?.let(Note::valueOf)
                    if (line[4].isNotEmpty()) item.sum = line[4]
                }
                "name" -> { item.to = Place(item.to.storage, StoragePath.of(line[2])); item.taken = false }
                "taken" -> item.taken = true
                "replace" -> item.replace = true
                "old" -> item.trashed += Place(item.to.storage, StoragePath.of(line[2]))
                "oldgone" -> { item.replace = false; item.taken = false }
                "made" -> item.made = true
                "seen" -> item.seen(line[2].toLong(), line[3].toLong(), line[4].toLong())
                else -> error("unknown line")
            }
        }
        return Operation(id, Work.valueOf(begin[2]), begin[3].toLong(), begin[4].ifEmpty { null }, items, end)
    }

    private fun undoable(id: String, repair: Boolean = true): Operation {
        val operation = load(id, repair) ?: throw Refused(Refused.Reason.NOT_THERE)
        if (operation.end == null) throw Refused(Refused.Reason.NOT_FINISHED)
        if (operation.work == Work.UNDO) throw Refused(Refused.Reason.CANNOT_UNDO)
        if (history().any { it.undoes == id && it.outcome != Outcome.STOPPED }) throw Refused(Refused.Reason.ALREADY_UNDONE)
        return operation
    }

    private fun report(operation: Operation, undoneBy: String? = null, outcome: Outcome? = null) = Report(
        operation.id, operation.work, operation.started, operation.end ?: outcome ?: Outcome.UNFINISHED,
        operation.items.map { ItemReport(it.from, it.to, it.state, it.reason) }, undoneBy, operation.undoes)

    private fun storage(id: String) = storages[id] ?: throw StorageGone()

    private class Paused : RuntimeException()

    internal companion object {
        private const val TELL_EVERY = 4L * 1024 * 1024
        const val CHECKSUM = "SHA-256"
        const val BLOCK = 256 * 1024
        const val TRIES = 2
        const val MAX_NAMES = 1000
        const val RECENT = 24L * 60 * 60 * 1000
        val NEVER_REPLACE = Decide { Choice.SKIP }

        fun line(vararg fields: String) = Line.write(fields.toList())
        fun token(id: String, i: Int) = "$id-$i"

        /** A hidden name next to the final one. It holds the operation's id, so it is never someone else's file. */
        fun part(item: Item, id: String, i: Int) = item.to.path.parent.child(".gcfiles-$id-$i.part")

        fun ByteArray.hex() = joinToString("") { "%02x".format(it) }

        inline fun attempt(work: () -> Unit) { try { work() } catch (_: IOException) { } }

        /** "plan.pdf" becomes "plan (2).pdf". */
        fun freeName(storage: Storage, path: StoragePath, claimed: (StoragePath) -> Boolean): StoragePath {
            val name = path.name
            val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
            for (n in 2..MAX_NAMES) {
                val end = " ($n)" + name.substring(dot)
                var start = name.substring(0, dot)
                while (!StoragePath.isSafeName(start + end) && start.isNotEmpty()) start = start.dropLast(1)
                if (!StoragePath.isSafeName(start + end)) break
                val candidate = path.parent.child(start + end)
                if (!claimed(candidate) && storage.stat(candidate) == null) return candidate
            }
            throw NameTaken()
        }
    }
}

internal val State.arrived get() = this == State.PUBLISHED || this == State.DONE
internal val Item.leftBehindNothing get() = action == Action.RENAME || action == Action.TRASH ||
    (action == Action.TRANSFER && state == State.DONE && reason == null)

internal class Failed(val note: Note) : StorageProblem(note.name)
internal class Skipped(val note: Note) : StorageProblem(note.name)
