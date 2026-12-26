// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

/** One item somewhere: which storage, and where in it. */
data class Place(val storage: String, val path: StoragePath) {
    internal val parent get() = Place(storage, path.parent)
}

enum class Work { COPY, MOVE, TRASH, UNDO }

/** What one step of an operation does. */
enum class Action {
    /** Copy to another name, check, publish. The original stays. */
    COPY,
    /** The same between two storages. The original is removed when every copy was checked. */
    TRANSFER,
    /** One step inside one storage. */
    RENAME,
    /** Into Trash, inside the same storage. */
    TRASH,
    /** Make a folder. In a move, the old one is removed at the end if it is empty. */
    FOLDER,
    /** Remove a folder that this app made, if it is empty. Only used to undo. */
    DROP_FOLDER,
    /** Something that cannot be copied, such as a link. It stays where it is. */
    LEAVE,
}

enum class State { WAITING, COPIED, PUBLISHED, DONE, SKIPPED, FAILED }

enum class Choice { KEEP_BOTH, REPLACE, SKIP }

class Conflict(val existing: Place, val existingEntry: Entry, val incoming: Place, val incomingEntry: Entry, val canReplace: Boolean)

/** Asked once for each name that is taken. The answer is written to the journal before anything happens. */
fun interface Decide { fun choose(conflict: Conflict): Choice }

fun interface Watch { fun progress(now: Progress) }
data class Progress(val items: Int, val copied: Int, val checked: Int, val removed: Int, val bytes: Long)

/** Stops between two blocks of data. The operation can be continued or stopped for good. */
class Pause { @Volatile var wanted = false }

enum class Outcome {
    /** Everything was done or skipped by choice. */
    DONE,
    /** Something failed. No original was removed. It can be continued or stopped. */
    NEEDS_YOU,
    /** The storage went away or a pause was asked for. It can be continued. */
    PAUSED,
    STOPPED,
    /** Interrupted, for example by a restart. */
    UNFINISHED,
    /** The journal cannot be trusted. Nothing is changed because of it. */
    DAMAGED,
}

data class ItemReport(val from: Place, val to: Place?, val state: State, val note: Note?)

data class Report(
    val id: String, val work: Work, val started: Long, val outcome: Outcome,
    val items: List<ItemReport>, val undoneBy: String?, val undoes: String?,
) {
    fun count(state: State) = items.count { it.state == state }
}

/** Why something was not done. The screen turns these into sentences. */
enum class Note {
    CANNOT_COPY_KIND, SKIPPED_BY_CHOICE, SAME_ITEM, NOT_THERE, CHANGED_MEANWHILE, COPY_DIFFERS,
    STORAGE_ERROR, NAME_TAKEN, UNSAFE_NAME, NOT_EMPTY, UNCERTAIN,
}

class Refused(val reason: Reason) : IllegalArgumentException(reason.name) {
    enum class Reason { NOTHING_CHOSEN, INTO_ITSELF, ALREADY_THERE, NOT_A_FOLDER, NOT_ENOUGH_SPACE, TOO_LARGE, NOT_FINISHED, ALREADY_UNDONE, NOTHING_TO_UNDO, CANNOT_UNDO, NOT_THERE, IN_TRASH, WHOLE_STORAGE }
}

internal class Item(
    val action: Action, val from: Place, var to: Place, val kind: Kind, size: Long, modified: Long,
    var replace: Boolean = false, val late: Boolean = false, val removeFrom: Boolean = false, val note: Note? = null,
) {
    var size = size; private set
    var modified = modified; private set
    /** When the original was last read, by our clock. */
    var seenAt = 0L; private set
    var state = State.WAITING
    var sum: String? = null
    var made = false
    /** Something of someone else has the name. The journal knows this before the person is asked. */
    var taken = false
    var reason: Note? = note
    var trashed = ArrayList<Place>()

    fun seen(size: Long, modified: Long, at: Long) { this.size = size; this.modified = modified; seenAt = at }

    fun fields() = listOf(action.name, from.storage, from.path.toString(), to.storage, to.path.toString(), kind.name,
        size.toString(), modified.toString(), flag(replace), flag(late), flag(removeFrom), note?.name ?: "")

    companion object {
        private fun flag(on: Boolean) = if (on) "1" else "0"
        fun read(f: List<String>) = Item(Action.valueOf(f[0]), Place(f[1], StoragePath.of(f[2])), Place(f[3], StoragePath.of(f[4])),
            Kind.valueOf(f[5]), f[6].toLong(), f[7].toLong(), f[8] == "1", f[9] == "1", f[10] == "1", f[11].ifEmpty { null }?.let(Note::valueOf))
    }
}

/** An operation as its journal tells it. */
internal class Operation(val id: String, val work: Work, val started: Long, val undoes: String?, val items: List<Item>, var end: Outcome?)
