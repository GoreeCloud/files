// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestWatcher
import org.junit.runner.Description
import java.nio.file.Files
import java.nio.file.LinkOption.NOFOLLOW_LINKS
import java.nio.file.Path
import java.nio.file.Paths
import java.nio.file.attribute.FileTime
import java.util.stream.Collectors
import kotlin.random.Random

/**
 * The same rules on a real file system, and with a process that is really killed.
 *
 * `scripts/test_on_android.sh` runs this on Android and says where the phone's folder and the card are.
 */
class LocalStorageTest {
    private val home = Files.createTempDirectory("files-engine")
    private val roots = listOf("phone", "card", "outside", "journal").associateWith { name ->
        val given = System.getProperty("files.test.$name")
        if (given == null) home.resolve(name) else Files.createDirectories(Paths.get(given)).resolve("$name-${System.nanoTime()}")
    }
    private val outside = Files.createDirectory(at("outside"))
    private val phone = LocalStorage("phone", Files.createDirectory(at("phone")))
    private val card = LocalStorage("card", Files.createDirectory(at("card")))
    private val journal = FolderJournalStore(at("journal"))
    private val engine = Engine(listOf(phone, card), journal)
    private fun at(path: String): Path = roots.getValue(path.substringBefore('/')).let { if ('/' in path) it.resolve(path.substringAfter('/')) else it }

    /** On Android, the names show where a test hangs. */
    @get:Rule val names = object : TestWatcher() {
        override fun starting(test: Description) { if (System.getProperty("files.test.names") != null) println("  ${test.methodName}") }
    }

    /** In milliseconds. Android itself knows only whole seconds, and memory cards only even ones. */
    private val exactness = System.getProperty("files.test.exactness", "1").toLong()
    private fun time(path: Path) = Files.getLastModifiedTime(path).toMillis() / exactness
    private fun needLinks() = assumeTrue("this storage knows no links", try {
        Files.createSymbolicLink(at("phone/try"), outside); Files.delete(at("phone/try")); true
    } catch (_: java.io.IOException) { false } catch (_: UnsupportedOperationException) { false })
    private fun write(path: String, text: String) { Files.createDirectories(at(path).parent); Files.write(at(path), text.toByteArray()) }
    private fun place(path: String) = Place(path.substringBefore('/'), StoragePath.of(path.substringAfter('/', "")))
    private val never = Decide { throw AssertionError("nothing to ask") }

    // A Path is itself a list of names, so it has to be wrapped here. Without that, folders of those names would be deleted.
    @After fun clean() { (roots.values + listOf(home)).forEach { root -> root.toFile().walkBottomUp().forEach { Files.deleteIfExists(it.toPath()) } } }

    private fun tree(root: Path) = Files.walk(root).use { all ->
        all.filter { !root.relativize(it).toString().startsWith(".goreecloud-trash") }.map {
            root.relativize(it).toString() + if (Files.isRegularFile(it, NOFOLLOW_LINKS)) " ${String(Files.readAllBytes(it)).hashCode()} ${time(it)}" else ""
        }.sorted().collect(Collectors.toList())
    }

    @Test fun movesAndComesBack() {
        write("phone/d/a.txt", "one"); write("phone/d/e/b.txt", "two"); write("card/d/a.txt", "old")
        Files.setLastModifiedTime(at("phone/d/a.txt"), FileTime.fromMillis(1_600_000_000_123))
        val before = tree(at("phone")) + tree(at("card"))
        val report = engine.move(listOf(place("phone/d")), place("card"), { Choice.REPLACE })
        assertEquals(Outcome.DONE, report.outcome)
        assertFalse(Files.exists(at("phone/d")))
        assertEquals("one", String(Files.readAllBytes(at("card/d/a.txt"))))
        assertEquals(1_600_000_000_123 / exactness, time(at("card/d/a.txt")))
        assertEquals(Outcome.DONE, engine.undo(report.id).outcome)
        assertEquals(before, tree(at("phone")) + tree(at("card")))
    }

    @Test fun freeSpaceIsKnown() {
        for (storage in listOf(phone, card)) assertTrue(storage.freeSpace()!! > 0)
    }

    @Test fun neverReplaces() {
        write("phone/a", "1"); write("phone/b", "2"); write("phone/f/x", "3"); write("phone/g/y", "4")
        for ((from, to) in listOf("a" to "b", "a" to "f", "f" to "a", "f" to "g")) try {
            phone.moveNew(StoragePath.of(from), StoragePath.of(to), "t"); fail("$from to $to")
        } catch (_: NameTaken) { }
        try { phone.create(StoragePath.of("a")); fail() } catch (_: NameTaken) { }
        assertEquals("1", String(Files.readAllBytes(at("phone/a")))); assertEquals("2", String(Files.readAllBytes(at("phone/b"))))
        try { phone.delete(StoragePath.of("f")); fail() } catch (_: StorageProblem) { }
        assertTrue(Files.exists(at("phone/f/x")))
    }

    @Test fun onlyItsOwnHeldNameIsCleared() {
        val name = StoragePath.of("a")
        write("phone/a", "GoreeCloud Files holds this name: other\n"); phone.clearHeldName(name, "mine-")
        assertTrue(Files.exists(at("phone/a")))
        write("phone/a", ""); phone.clearHeldName(name, "mine"); assertTrue(Files.exists(at("phone/a")))
        write("phone/a", "GoreeCloud Files holds this name: mine\n"); phone.clearHeldName(name, "mine")
        assertFalse(Files.exists(at("phone/a")))
        for (rest in listOf("", "GoreeCloud Fi", "\u0000\u0000\u0000")) {
            write("phone/a", rest); phone.clearHeldName(name, "mine", interrupted = true)
            assertFalse(rest, Files.exists(at("phone/a")))
        }
        for (other in listOf("x", "GoreeCloud Files holds this name: other", "\u0000".repeat(200))) {
            write("phone/a", other); phone.clearHeldName(name, "mine", interrupted = true)
            assertTrue(other, Files.exists(at("phone/a")))
        }
    }

    @Test fun linksNeverLeadOutside() {
        needLinks()
        write("outside/secret.txt", "secret"); write("phone/a.txt", "1")
        Files.createSymbolicLink(at("phone/link"), outside)
        Files.createSymbolicLink(at("phone/file-link"), at("outside/secret.txt"))
        assertEquals(Kind.LINK, phone.stat(StoragePath.of("link"))!!.kind)
        for (act in listOf<() -> Unit>(
            { phone.read(StoragePath.of("link/secret.txt")).close() }, { phone.read(StoragePath.of("file-link")).close() },
            { phone.list(StoragePath.of("link")) }, { phone.create(StoragePath.of("link/new")).close() },
            { phone.delete(StoragePath.of("link/secret.txt")) }, { phone.moveNew(StoragePath.of("a.txt"), StoragePath.of("link/a.txt"), "t") },
        )) try { act(); fail() } catch (_: StorageProblem) { }
        val report = engine.delete(listOf(place("phone/link")))
        engine.trash.deleteForGood(phone, engine.trash.list(phone).single().key)
        assertEquals(Outcome.DONE, report.outcome)
        assertEquals("secret", String(Files.readAllBytes(at("outside/secret.txt"))))
        assertEquals(listOf("secret.txt"), Files.list(outside).use { all -> all.map { it.fileName.toString() }.collect(Collectors.toList()) })
    }

    @Test fun linksDeepInsideNeverLeadOutsideEither() {
        needLinks()
        val deep = (0 until 20).joinToString("/") { "d" }
        write("outside/$deep/secret.txt", "secret"); write("phone/$deep/a.txt", "1")
        Files.createSymbolicLink(at("phone/$deep/link"), at("outside/$deep"))
        Files.createSymbolicLink(at("phone/start"), at("outside/d"))
        for (way in listOf("$deep/link/secret.txt", "start/" + deep.substringAfter('/') + "/secret.txt")) for (act in listOf<() -> Unit>(
            { phone.read(StoragePath.of(way)).close() }, { phone.stat(StoragePath.of(way)) }, { phone.delete(StoragePath.of(way)) },
        )) try { act(); fail(way) } catch (_: StorageProblem) { }
        assertEquals("secret", String(Files.readAllBytes(at("outside/$deep/secret.txt"))))
        assertEquals(null, phone.stat(StoragePath.of("$deep/a.txt/no/no")))
        assertEquals(null, phone.stat(StoragePath.of("$deep/none/no")))
    }

    @Test fun trashThatIsALinkIsRefused() {
        needLinks()
        write("phone/a.txt", "1"); Files.createSymbolicLink(at("phone/.goreecloud-trash"), outside)
        assertEquals(Outcome.NEEDS_YOU, engine.delete(listOf(place("phone/a.txt"))).outcome)
        assertEquals("1", String(Files.readAllBytes(at("phone/a.txt"))))
        assertEquals(0L, Files.list(outside).use { it.count() })
    }

    @Test fun anErrorNeverContainsAName() {
        try { phone.read(StoragePath.of("private name.txt")); fail() } catch (e: StorageProblem) { assertFalse(e.message!!.contains("private")) }
    }

    @Test fun aMissingRootIsGoneAndNotEmpty() {
        write("phone/a.txt", "1"); Files.delete(at("card"))
        try { card.stat(StoragePath.of("a")); fail() } catch (_: StorageGone) { }
        try { engine.move(listOf(place("phone/a.txt")), place("card"), never); fail() } catch (_: StorageProblem) { }
        assertEquals("1", String(Files.readAllBytes(at("phone/a.txt"))))
    }

    @Test fun aTornJournalEndIsRepaired() {
        journal.create("operation9"); journal.add("operation9", listOf(Line.write(listOf("a", "b"))))
        Files.write(at("journal/operation9.journal"), Files.readAllBytes(at("journal/operation9.journal")) + "half a li".toByteArray())
        val lines = Line.readAll(journal.read("operation9"))
        assertEquals(1, lines.good.size); assertFalse(lines.damaged)
        journal.shorten("operation9", lines.goodLength); journal.add("operation9", listOf(Line.write(listOf("c"))))
        assertEquals(2, Line.readAll(journal.read("operation9")).good.size)
    }

    /** Android can report an error for a file that the ended process was writing. Its contents are still judged. */
    private fun read(file: java.io.File): String {
        val stream = file.inputStream()
        try { return stream.readBytes().decodeToString() } finally { try { stream.close() } catch (_: java.io.IOException) { } }
    }

    @Test fun aKilledProcessLosesNothing() {
        val random = Random(7)
        val texts = (0 until 40).associate { "f$it.bin" to "$it ".repeat(20_000) }
        texts.forEach { (name, text) -> write("phone/in/$name", text) }
        var kills = 0
        repeat(12) {
            val start = if (System.getProperty("java.vm.name") == "Dalvik") listOf("app_process", "/system/bin")
                else listOf(Paths.get(System.getProperty("java.home"), "bin", "java").toString(), "-Xshare:auto", "-cp", System.getProperty("java.class.path"))
            val process = ProcessBuilder(start + "com.goreecloud.files.engine.KilledKt" + listOf("phone", "card", "journal").map { at(it).toString() }).redirectErrorStream(true).start()
            val ready = process.inputStream.bufferedReader()
            assertEquals("ready", generateSequence { ready.readLine() }.first { it == "ready" })
            Thread.sleep(random.nextLong(5, 120))
            process.destroyForcibly().waitFor()
            kills++
            val found = listOf("phone", "card").flatMap { side -> at(side).toFile().walkBottomUp().filter { it.isFile && !it.name.endsWith(".part") }.map { read(it) } }.toSet()
            assertTrue("after kill $kills", found.containsAll(texts.values))
        }
        val engine = Engine(listOf(phone, card), journal)
        engine.history().filter { it.outcome == Outcome.UNFINISHED }.forEach { assertEquals(Outcome.DONE, engine.resume(it.id, { Choice.KEEP_BOTH }).outcome) }
        val all = listOf("phone", "card").flatMap { side -> at(side).toFile().walkBottomUp().filter { it.isFile }.map { it.name to read(it) } }
        assertEquals(texts.toList().sortedBy { it.first }, all.sortedBy { it.first })
    }

    /** The time depends on the disk and on what else it does, so it is printed and not judged. */
    @Test fun manySmallFilesArrive() {
        listOf(500, 2_000).forEach { n ->
            for (i in 0 until n) write("phone/n$n/f$i", "x")
            val start = System.nanoTime()
            assertEquals(Outcome.DONE, engine.move((0 until n).map { place("phone/n$n/f$it") }, place("card"), never).outcome)
            println("%,d small files: %.1f s".format(n, (System.nanoTime() - start) / 1e9))
            assertEquals(n, at("card").toFile().list()!!.size)
            at("card").toFile().listFiles()!!.forEach { it.deleteRecursively() }
        }
    }

    /** The phone's shared storage and memory cards see one name where Linux sees two. */
    @Test fun upperAndLowerCaseAreNeverMixedUp() {
        write("phone/Plan.txt", "phone"); write("card/plan.TXT", "card")
        engine.move(listOf(place("phone/Plan.txt")), place("card"), { Choice.KEEP_BOTH })
        val texts = at("card").toFile().listFiles()!!.filter { it.isFile }.map { it.readText() }
        assertEquals(setOf("phone", "card"), texts.toSet())
        assertEquals(2, texts.size)
    }

    @Test fun deepFoldersWork() {
        val levels = System.getProperty("files.test.levels", "400").toInt()
        val deep = (0 until levels).joinToString("/") { "d" }
        write("phone/$deep/a.txt", "1")
        val start = System.nanoTime()
        val report = engine.move(listOf(place("phone/d")), place("card"), never)
        println("$levels folders inside each other: %.1f s".format((System.nanoTime() - start) / 1e9))
        assertEquals(Outcome.DONE, report.outcome)
        assertEquals("1", String(Files.readAllBytes(at("card/$deep/a.txt"))))
        engine.trash.deleteForGood(card, engine.delete(listOf(place("card/d"))).items[0].to!!.path.parent.name)
        assertFalse(Files.exists(at("card/d")))
    }
}
