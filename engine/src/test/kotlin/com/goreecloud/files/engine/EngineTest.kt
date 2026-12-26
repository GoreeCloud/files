// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import com.goreecloud.files.engine.Refused.Reason
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class EngineTest {
    private val world = World()
    private val phone = FakeStorage("phone", world)
    private val card = FakeStorage("card", world)
    private val journal = FakeJournal(world)
    private var n = 0
    private val engine = newEngine()
    private fun newEngine() = Engine(listOf(phone, card), journal, { world.time }, { "operation${n++}" })
    private fun p(path: String) = Place("phone", StoragePath.of(path))
    private fun c(path: String) = Place("card", StoragePath.of(path))
    private fun text(storage: FakeStorage, path: String) = storage.nodes[path]?.let { String(it.data) }
    private fun refused(reason: Reason, act: () -> Unit) {
        val before = phone.seen() + card.seen()
        try { act(); fail("not refused") } catch (e: Refused) { assertEquals(reason, e.reason) }
        assertEquals(before, phone.seen() + card.seen())
        assertTrue(journal.all.isEmpty())
    }
    private val never = Decide { throw AssertionError("nothing to ask") }

    /** github.com/zhanghai/MaterialFiles/issues/1543: Skip deleted the file on both sides. */
    @Test fun skipDuringAMoveChangesNeitherFile() {
        phone.file("a.txt", "from the tablet").file("b.txt", "second")
        card.file("a.txt", "on the drive")
        val report = engine.move(listOf(p("a.txt"), p("b.txt")), c(""), { Choice.SKIP })
        assertEquals(Outcome.DONE, report.outcome)
        assertEquals("from the tablet", text(phone, "a.txt"))
        assertEquals("on the drive", text(card, "a.txt"))
        assertEquals("second", text(card, "b.txt"))
        assertNull(text(phone, "b.txt"))
        assertEquals(Note.SKIPPED_BY_CHOICE, report.items[0].note)
    }

    @Test fun replaceKeepsTheOldFileInTrash() {
        phone.file("a.txt", "new"); card.file("a.txt", "old")
        val report = engine.move(listOf(p("a.txt")), c(""), { Choice.REPLACE })
        assertEquals("new", text(card, "a.txt"))
        val old = engine.trash.list(card).single()
        assertEquals("a.txt", old.original.toString())
        assertEquals("old", text(card, ".goreecloud-trash/${old.key}/content"))
        assertEquals(Outcome.DONE, engine.undo(report.id).outcome)
        assertEquals("new", text(phone, "a.txt"))
        assertEquals("old", text(card, "a.txt"))
        assertTrue(engine.trash.list(card).isEmpty())
    }

    @Test fun keepBothFindsAFreeName() {
        phone.file("a.tar.gz", "1"); card.file("a.tar.gz", "2").file("a.tar (2).gz", "3")
        engine.copy(listOf(p("a.tar.gz")), c(""), { Choice.KEEP_BOTH })
        assertEquals("1", text(card, "a.tar (3).gz"))
        assertEquals("2", text(card, "a.tar.gz"))
    }

    @Test fun aLongNameStaysShortEnough() {
        val name = "ü".repeat(125) + ".txt"
        phone.file(name, "1"); card.file(name, "2")
        engine.copy(listOf(p(name)), c(""), { Choice.KEEP_BOTH })
        val made = card.nodes.keys.single { it != name }
        assertTrue(made, made.endsWith(" (2).txt") && StoragePath.isSafeName(made))
    }

    @Test fun aDamagedCopyIsFoundAndTheOriginalStays() {
        phone.file("a.txt", "precious").file("b.txt", "also")
        card.damageCopies = true
        val report = engine.move(listOf(p("a.txt"), p("b.txt")), c(""), never)
        assertEquals(Outcome.NEEDS_YOU, report.outcome)
        assertEquals(Note.COPY_DIFFERS, report.items[0].note)
        assertEquals("precious", text(phone, "a.txt"))
        assertTrue(card.nodes.isEmpty())
        card.damageCopies = false
        assertEquals(Outcome.DONE, engine.resume(report.id, never).outcome)
        assertEquals("precious", text(card, "a.txt"))
    }

    @Test fun oneFailureKeepsEveryOriginal() {
        phone.file("a.txt", "1").file("b.txt", "2").file("c.txt", "3")
        phone.onRead = { if (it == "b.txt") throw StorageProblem("cannot be read") }
        val report = engine.move(listOf(p("a.txt"), p("b.txt"), p("c.txt")), c(""), never)
        assertEquals(Outcome.NEEDS_YOU, report.outcome)
        assertEquals(setOf("1", "2", "3"), phone.contents().toSet())
        assertEquals(Outcome.STOPPED, engine.stop(report.id).outcome)
        assertEquals(setOf("1", "2", "3"), phone.contents().toSet())
        engine.undo(report.id)
        assertTrue(card.nodes.keys.none { !it.startsWith(".goreecloud-trash") })
    }

    @Test fun aFileThatChangesWhileItIsReadIsReadAgain() {
        phone.file("a.txt", "first")
        var times = 0
        phone.onRead = { if (it == "a.txt" && times++ == 0) phone.nodes["a.txt"]!!.apply { data = "second!".toByteArray(); modified++ } }
        // The first read already holds the new text here, but the engine cannot know that.
        assertEquals(Outcome.DONE, engine.move(listOf(p("a.txt")), c(""), never).outcome)
        assertEquals("second!", text(card, "a.txt"))
        assertNull(text(phone, "a.txt"))
    }

    @Test fun aFileThatNeverRestsIsLeftAlone() {
        phone.file("log.txt", "x")
        phone.onRead = { phone.nodes["log.txt"]!!.apply { modified++ } }
        val report = engine.move(listOf(p("log.txt")), c(""), never)
        assertEquals(Note.CHANGED_MEANWHILE, report.items[0].note)
        assertEquals("x", text(phone, "log.txt"))
        assertTrue(card.nodes.isEmpty())
    }

    @Test fun anOriginalThatChangedAfterItsCopyStays() {
        for ((visible, age) in listOf(true to 1000L, false to 1000L, true to 400L * 24 * 60 * 60 * 1000)) {
            phone.nodes.clear(); card.nodes.clear()
            // Invisible: the same length and the same date, as on a card that only knows even seconds.
            phone.file("a.txt", "version 1", world.time - age).file("z.txt", "last")
            phone.onRead = { if (it == "z.txt") phone.nodes["a.txt"]!!.apply { data = "version 2".toByteArray(); if (visible) modified += 5000 } }
            val report = engine.move(listOf(p("a.txt"), p("z.txt")), c(""), never)
            assertEquals(Note.CHANGED_MEANWHILE, report.items[0].note)
            assertEquals("version 2", text(phone, "a.txt"))
            assertEquals("version 1", text(card, "a.txt"))
            assertNull(text(phone, "z.txt"))
            phone.onRead = {}
        }
    }

    @Test fun aNameTakenAtTheLastMomentIsAskedAbout() {
        phone.file("a.txt", "mine")
        phone.onRead = { card.file("a.txt", "someone was faster") }
        var asked = 0
        engine.move(listOf(p("a.txt")), c(""), { asked++; Choice.KEEP_BOTH })
        assertEquals(1, asked)
        assertEquals("someone was faster", text(card, "a.txt"))
        assertEquals("mine", text(card, "a (2).txt"))
    }

    @Test fun linksStayWhereTheyAre() {
        phone.file("d/a.txt", "1").link("d/link")
        val report = engine.move(listOf(p("d")), c(""), never)
        assertEquals(Outcome.DONE, report.outcome)
        assertEquals("1", text(card, "d/a.txt"))
        assertEquals(listOf("d", "d/link"), phone.nodes.keys.toList())
        assertTrue(report.items.any { it.note == Note.CANNOT_COPY_KIND })
    }

    @Test fun aFolderCannotGoIntoItself() {
        phone.file("a/b/c.txt", "1")
        refused(Reason.INTO_ITSELF) { engine.move(listOf(p("a")), p("a/b"), never) }
        refused(Reason.INTO_ITSELF) { engine.copy(listOf(p("a")), p("a"), never) }
        refused(Reason.ALREADY_THERE) { engine.move(listOf(p("a/b")), p("a"), never) }
        refused(Reason.WHOLE_STORAGE) { engine.move(listOf(p("")), c(""), never) }
        refused(Reason.NOT_THERE) { engine.move(listOf(p("no")), c(""), never) }
        refused(Reason.NOT_A_FOLDER) { engine.move(listOf(p("a")), c("no"), never) }
        refused(Reason.NOTHING_CHOSEN) { engine.delete(emptyList()) }
    }

    @Test fun trashIsNotAnOrdinaryFolder() {
        phone.file(".goreecloud-trash/x/content", "1").file("a.txt", "2")
        refused(Reason.IN_TRASH) { engine.move(listOf(p(".goreecloud-trash/x")), c(""), never) }
        refused(Reason.IN_TRASH) { engine.delete(listOf(p(".goreecloud-trash"))) }
        refused(Reason.IN_TRASH) { engine.copy(listOf(p("a.txt")), p(".goreecloud-trash"), never) }
    }

    @Test fun notEnoughSpaceIsKnownBeforeAnythingHappens() {
        phone.file("a.txt", "12345"); card.free = 4
        refused(Reason.NOT_ENOUGH_SPACE) { engine.copy(listOf(p("a.txt")), c(""), never) }
    }

    @Test fun upperAndLowerCaseCanBeOneFile() {
        val fat = FakeStorage("fat", world, ignoreCase = true).file("Photos/A.jpg", "1").file("photos2/a.jpg", "2")
        val engine = Engine(listOf(fat), journal, { world.time }, { "operation${n++}" })
        fun f(path: String) = Place("fat", StoragePath.of(path))
        val report = engine.copy(listOf(f("Photos/A.jpg")), f("PHOTOS"), { assertFalse(it.canReplace); Choice.REPLACE })
        assertEquals(Note.SAME_ITEM, report.items[0].note)
        assertEquals("1", text(fat, "Photos/A.jpg"))
        engine.move(listOf(f("photos2/a.jpg")), f("Photos"), { Choice.KEEP_BOTH })
        assertEquals(setOf("1", "2"), fat.contents().toSet())
    }

    @Test fun twoChosenFilesWithOneNameAreBothKept() {
        phone.file("one/a.txt", "1").file("two/a.txt", "2")
        engine.move(listOf(p("one/a.txt"), p("two/a.txt")), c(""), never)
        assertEquals("1", text(card, "a.txt")); assertEquals("2", text(card, "a (2).txt"))
    }

    @Test fun aFolderIsNeverReplacedByAFile() {
        phone.file("x", "file"); card.file("x/inside.txt", "many things")
        val report = engine.move(listOf(p("x")), c(""), { assertFalse(it.canReplace); Choice.REPLACE })
        assertEquals(Note.NAME_TAKEN, report.items[0].note)
        assertEquals("file", text(phone, "x")); assertEquals("many things", text(card, "x/inside.txt"))
    }

    @Test fun aFileCanBeReplacedByAFolderAndComesBack() {
        phone.file("x/inside.txt", "1"); card.file("x", "old file")
        val before = phone.seen() + card.seen()
        val report = engine.move(listOf(p("x")), c(""), { Choice.REPLACE })
        assertEquals("1", text(card, "x/inside.txt"))
        engine.undo(report.id)
        assertEquals(before, phone.seen() + card.seen())
    }

    @Test fun aPauseKeepsEverythingAndContinues() {
        phone.file("a.bin", "x".repeat(1_000_000)).file("b.txt", "2")
        val pause = Pause()
        val report = engine.move(listOf(p("a.bin"), p("b.txt")), c(""), never, pause, { if (it.checked == 1) pause.wanted = true })
        assertEquals(Outcome.PAUSED, report.outcome)
        assertEquals(2, phone.contents().size)
        assertEquals(Outcome.DONE, newEngine().resume(report.id, never).outcome)
        assertTrue(phone.nodes.isEmpty()); assertEquals(2, card.contents().size)
    }

    @Test fun deletedFilesComeBack() {
        phone.file("d/a.txt", "1").file("b.txt", "2")
        val before = phone.seen()
        val report = engine.delete(listOf(p("d"), p("b.txt"), p("d/a.txt")))
        assertEquals(emptyList<String>(), phone.seen())
        assertEquals(listOf("b.txt", "d"), engine.trash.list(phone).map { it.original.toString() }.sorted())
        assertTrue(engine.checkUndo(report.id).isEmpty())
        val undo = engine.undo(report.id)
        assertEquals(before, phone.seen())
        assertEquals(undo.id, engine.history().single { it.id == report.id }.undoneBy)
        try { engine.undo(report.id); fail() } catch (e: Refused) { assertEquals(Reason.ALREADY_UNDONE, e.reason) }
        try { engine.undo(undo.id); fail() } catch (e: Refused) { assertEquals(Reason.CANNOT_UNDO, e.reason) }
    }

    @Test fun undoSaysWhatIsInTheWayAndNeverReplacesIt() {
        phone.file("a.txt", "1").file("b.txt", "2").file("c.txt", "3")
        val report = engine.move(listOf(p("a.txt"), p("b.txt"), p("c.txt")), c(""), never)
        phone.file("a.txt", "new one"); card.nodes.remove("b.txt")
        assertEquals(setOf(Note.NAME_TAKEN, Note.NOT_THERE), engine.checkUndo(report.id).map { it.note }.toSet())
        val undo = engine.undo(report.id)
        assertEquals(Outcome.DONE, undo.outcome)
        assertEquals("new one", text(phone, "a.txt")); assertEquals("1", text(card, "a.txt")); assertEquals("3", text(phone, "c.txt"))
        assertEquals(2, undo.count(State.SKIPPED))
    }

    @Test fun onlyOldThingsLeaveTrashForGood() {
        val day = 24L * 60 * 60 * 1000
        phone.file("old.txt", "1").file("new.txt", "2").file("odd.txt", "3").file("future.txt", "4")
        engine.delete(listOf(p("old.txt")))
        engine.delete(listOf(p("odd.txt")))
        phone.nodes[".goreecloud-trash/operation1-0/note"]!!.data = "damaged".toByteArray()
        world.time += 100 * day; engine.delete(listOf(p("future.txt"))); world.time -= 70 * day
        engine.delete(listOf(p("new.txt")))
        assertEquals(1, engine.trash.empty(phone, 30))
        assertEquals(listOf("2", "3", "4"), engine.trash.list(phone).map { text(phone, ".goreecloud-trash/${it.key}/content") }.sortedBy { it })
        assertNull(engine.trash.list(phone).single { it.key == "operation1-0" }.original)
    }

    @Test fun aDamagedJournalIsNeverActedOn() {
        phone.file("a.txt", "1")
        val id = engine.move(listOf(p("a.txt")), c(""), never).id
        val bytes = journal.all[id]!!
        bytes[bytes.size / 2] = (bytes[bytes.size / 2] + 1).toByte()
        val before = phone.seen() + card.seen()
        assertEquals(Outcome.DAMAGED, engine.history().single().outcome)
        for (act in listOf<() -> Unit>({ engine.resume(id, never) }, { engine.stop(id) }, { engine.undo(id) })) {
            try { act(); fail() } catch (_: JournalDamaged) { }
        }
        assertEquals(before, phone.seen() + card.seen())
        assertTrue(id in journal.all)
    }

    @Test fun anyNameSurvivesTheJournal() {
        val names = listOf("a|b%c", "new\nline", "tab\t", "日本語", "🎄 photos", "%0041", " ", "…", "a\\b", "-rf", "~")
        names.forEach { phone.file(it, it) }
        val before = phone.seen()
        val report = engine.move(names.map(::p), c(""), never)
        assertEquals(names.toSet(), card.nodes.keys.toSet())
        assertEquals(Outcome.DONE, newEngine().undo(report.id).outcome)
        assertEquals(before, phone.seen())
    }

    @Test fun aNameCanNeverLeadOutside() {
        for (bad in listOf("..", ".", "", "a/b", "a\u0000b", "\uD800", "x".repeat(256), "ü".repeat(128))) {
            assertFalse(StoragePath.isSafeName(bad))
            try { StoragePath.ROOT.child(bad); fail(bad) } catch (_: UnsafeName) { }
        }
        for (bad in listOf("a//b", "/a", "a/", "a/../b", "../a")) try { StoragePath.of(bad); fail(bad) } catch (_: UnsafeName) { }
    }

    @Test fun forgettingAnOperationTouchesNoFile() {
        phone.file("a.txt", "1")
        val id = engine.move(listOf(p("a.txt")), c(""), never).id
        engine.forget(id)
        assertTrue(engine.history().isEmpty()); assertEquals("1", text(card, "a.txt"))
    }

    @Test fun foldersWithoutEndAreRefused() {
        val endless = object : Storage by phone {
            override val id = "server"
            override fun stat(path: StoragePath) = Entry(if (path.isRoot) "" else path.name, Kind.FOLDER, 0, 0)
            override fun list(path: StoragePath) = listOf(Entry("again", Kind.FOLDER, 0, 0))
        }
        val engine = Engine(listOf(endless, card), journal)
        refused(Reason.TOO_LARGE) { engine.copy(listOf(Place("server", StoragePath.of("start"))), c(""), never) }
    }

    @Test fun dangerousNamesFromAServerStayThere() {
        phone.file("d/ok.txt", "1")
        val server = object : Storage by phone {
            override val id = "server"
            override fun list(path: StoragePath) = phone.list(path) + listOf("..", "../../etc/passwd", "a/b", "").map { Entry(it, Kind.FILE, 5, 0) }
        }
        val engine = Engine(listOf(server, card), journal)
        val report = engine.move(listOf(Place("server", StoragePath.of("d"))), c(""), never)
        assertEquals(setOf("d", "d/ok.txt"), card.nodes.keys.toSet())
        assertEquals(4, report.items.count { it.note == Note.UNSAFE_NAME })
        assertEquals(Outcome.DONE, report.outcome)
    }

    @Test fun progressCountsRight() {
        phone.file("d/a", "1").file("d/b", "2").file("c", "x".repeat(9_000_000))
        val seen = ArrayList<Progress>()
        engine.move(listOf(p("d"), p("c")), c(""), never, watch = { seen += it })
        assertEquals(Progress(3, 3, 3, 3, 9_000_002), seen.last())
        assertTrue(seen.any { it.checked < 3 && it.bytes in 4_000_000..8_999_999 })
        assertTrue(seen.zipWithNext().all { (a, b) -> a.bytes <= b.bytes && a.checked <= b.checked && a.removed <= b.removed })
    }

    /** Work may only grow with the number of files, and each small file may cost few slow steps. */
    @Test fun everyFileCostsTheSame() {
        val cost = listOf(200, 800).map { n ->
            phone.nodes.clear(); card.nodes.clear(); world.saves = 0
            for (i in 0 until n) phone.file("d/f$i", "x")
            assertEquals(Outcome.DONE, engine.move(listOf(p("d")), c(""), never).outcome)
            world.saves.toDouble() / n
        }
        println("waits for the disk for each small file: %.2f and %.2f".format(cost[0], cost[1]))
        assertTrue("$cost", cost[1] <= cost[0] && cost[1] < 2.5)
    }

    @Test fun choosingManyFilesIsQuick() {
        val chosen = (0 until 50_000).map { p("d/f$it") }
        phone.nodes["d"] = phone.file("x", "1").nodes["x"]!!
        val start = System.nanoTime()
        refused(Reason.NOT_THERE) { engine.delete(chosen) }
        assertTrue((System.nanoTime() - start) / 1e9 < 20)
    }

    /** The empty file of someone else has no contents to lose, but it is still not ours to delete. */
    @Test fun anEmptyFileInTheWayStaysAfterAnInterruption() {
        phone.file("a.txt", "mine").file("b.txt", "two")
        phone.onRead = { if (it == "a.txt" && card.nodes["a.txt"] == null) card.file("a.txt", "") }
        try { engine.move(listOf(p("a.txt"), p("b.txt")), c(""), { throw PowerLoss() }) } catch (_: PowerLoss) { }
        world.restart()
        val again = newEngine()
        assertEquals(Outcome.DONE, again.resume(again.history().single().id, { Choice.KEEP_BOTH }).outcome)
        assertEquals("", text(card, "a.txt")); assertEquals("mine", text(card, "a (2).txt"))
    }

    /** An empty file was moved, but the journal could not say so any more. It must not be taken for a leftover. */
    @Test fun anEmptyFileOfOnesOwnSurvivesEveryInterruption() {
        for (toCard in listOf(true, false)) for (stop in listOf(true, false)) {
            fun act() = engine.move(listOf(p("d/empty.txt"), p("d/other.txt")), if (toCard) c("") else p("x"), never)
            fun prepare() { phone.nodes.clear(); card.nodes.clear(); journal.all.clear(); phone.file("d/empty.txt", "").file("d/other.txt", "o").folder("x"); world.restart() }
            prepare(); act()
            for (at in 1..world.steps) {
                prepare(); world.losePowerAt = at
                try { act() } catch (_: PowerLoss) { }
                world.restart()
                val again = newEngine()
                for (left in again.history()) if (left.outcome == Outcome.UNFINISHED) if (stop) again.stop(left.id) else again.resume(left.id, never)
                val names = (phone.nodes + card.nodes).filter { it.value.kind == Kind.FILE }.keys.map { it.substringAfterLast('/') }
                assertTrue("$toCard $stop $at: $names", "empty.txt" in names && "other.txt" in names && names.toSet().size == 2)
            }
        }
    }
}
