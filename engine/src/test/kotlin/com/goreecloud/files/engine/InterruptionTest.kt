// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** Loses power at every single step of every operation, and then checks that nothing is lost. */
@RunWith(Parameterized::class)
class InterruptionTest(private val together: Int) {
    companion object {
        /** Finished steps are saved together. Both a small number and the real one must be safe. */
        @JvmStatic @Parameterized.Parameters(name = "saved together: {0}") fun sizes() = listOf(2, 64)
    }

    private inner class Scene(val world: World = World()) {
        val phone = FakeStorage("phone", world)
            .file("Download/plan.pdf", "new plan").file("Download/big.bin", "0123456789".repeat(60_000))
            .file("Download/trip/map.txt", "map").file("Download/trip/day/one.txt", "day one").folder("Download/trip/empty").folder("Other")
            .file("Other/plan.pdf", "third plan")
        val card = FakeStorage("card", world).file("Keep/plan.pdf", "old plan").file("Keep/trip/map.txt", "old map").file("Keep/mine.txt", "mine")
        val journal = FakeJournal(world)
        var n = 0
        fun engine() = Engine(listOf(phone, card), journal, { world.time }, { "operation${n++}" }).also { it.saveTogether = together }
        fun seen() = phone.seen() + "---" + card.seen()
        fun contents() = (phone.contents() + card.contents()).toSet()
        fun at(storage: String, path: String) = Place(storage, StoragePath.of(path))
        val everything get() = listOf(at("phone", "Download/plan.pdf"), at("phone", "Download/big.bin"), at("phone", "Download/trip"))
    }

    private val works = mapOf<String, (Scene, Engine, Decide) -> Unit>(
        "copy to card" to { s, e, d -> e.copy(s.everything, s.at("card", "Keep"), d) },
        "move to card" to { s, e, d -> e.move(s.everything, s.at("card", "Keep"), d) },
        "move on phone" to { s, e, d -> e.move(s.everything, s.at("phone", "Other"), d) },
        "copy on phone" to { s, e, d -> e.copy(s.everything, s.at("phone", "Download"), d) },
        "delete" to { s, e, _ -> e.delete(s.everything) },
    )

    private fun finish(scene: Scene, decide: Decide) {
        val engine = scene.engine()
        for (report in engine.history()) if (report.outcome == Outcome.UNFINISHED) {
            assertEquals(Outcome.DONE, engine.resume(report.id, decide).outcome)
        }
    }

    private fun everyInterruption(name: String, choice: Choice, prepare: (Scene) -> Unit, act: (Scene, Engine) -> Unit): Int {
        val decide = Decide { choice }
        val calm = Scene().also(prepare)
        val before = calm.seen()
        val contents = calm.contents()
        calm.world.restart()
        act(calm, calm.engine())
        val steps = calm.world.steps
        val after = calm.seen()
        for (at in 1..steps) for (forget in 0..4) {
            val scene = Scene().also(prepare)
            scene.world.restart()
            scene.world.losePowerAt = at
            try { act(scene, scene.engine()) } catch (_: PowerLoss) { }
            scene.phone.powerLoss(forget and 1 == 1 || forget == 4, half = forget == 4)
            scene.card.powerLoss(forget and 2 == 2 || forget == 4, half = forget == 4)
            scene.world.restart()
            val where = "$name, $choice, step $at of $steps, forgetting $forget"
            assertTrue("lost: $where", scene.contents().containsAll(contents))

            finish(scene, decide)
            assertTrue("lost after continuing: $where", scene.contents().containsAll(contents))
            assertTrue("rest: $where", scene.phone.parts().isEmpty() && scene.card.parts().isEmpty())
            assertTrue("a held name is left: $where", scene.contents().none { isHeld(it.toByteArray(), "", true) || it.startsWith("GoreeCloud Files holds") })
            val now = scene.seen()
            assertTrue("neither before nor after: $where\n$now\n$after", now == after || now == before)
        }
        return steps
    }

    @Test fun nothingIsLostAtAnyStep() {
        var steps = 0
        for ((name, work) in works) for (choice in Choice.values())
            steps += everyInterruption(name, choice, {}) { s, e -> work(s, e, Decide { choice }) }
        println("interrupted at $steps steps, five ways each")
        assertTrue(steps > 1000)
    }

    @Test fun undoCanBeInterruptedToo() {
        for ((name, work) in works) for (choice in Choice.values()) {
            val untouched = Scene().seen()
            val calm = Scene()
            work(calm, calm.engine(), Decide { choice })
            if (calm.seen() == untouched) continue // Everything was skipped.
            assertEquals("undo $name $choice", Outcome.DONE, calm.engine().undo("operation0").outcome)
            assertEquals("undo $name $choice", untouched, calm.seen())
            everyInterruption("undo $name", choice, { work(it, it.engine(), Decide { choice }) }) { _, e -> e.undo("operation0") }
        }
    }

    @Test fun stoppingAfterAnInterruptionLeavesEveryOriginal() {
        for ((name, work) in works) for (choice in Choice.values()) {
            val calm = Scene()
            val contents = calm.contents()
            work(calm, calm.engine(), Decide { choice })
            for (at in 1..calm.world.steps) {
                val scene = Scene()
                scene.world.losePowerAt = at
                try { work(scene, scene.engine(), Decide { choice }) } catch (_: PowerLoss) { }
                scene.phone.powerLoss(true); scene.card.powerLoss(true)
                scene.world.restart()
                val engine = scene.engine()
                engine.history().filter { it.outcome == Outcome.UNFINISHED }.forEach { assertEquals(Outcome.STOPPED, engine.stop(it.id).outcome) }
                assertTrue("$name $choice $at", scene.contents().containsAll(contents))
                assertTrue("rest: $name $choice $at", scene.phone.parts().isEmpty() && scene.card.parts().isEmpty())
                // What was stopped half way can still be undone completely.
                engine.history().filter { it.outcome == Outcome.STOPPED || it.outcome == Outcome.DONE }.forEach {
                    try { engine.undo(it.id) } catch (nothing: Refused) { assertEquals(Refused.Reason.NOTHING_TO_UNDO, nothing.reason) }
                }
                assertEquals("undo of stopped $name $choice $at", Scene().seen(), scene.seen())
            }
        }
    }

    @Test fun oneErrorAtAnyStepLosesNothingAndCanBeContinued() {
        for ((name, work) in works) for (choice in Choice.values()) {
            val calm = Scene()
            val contents = calm.contents()
            work(calm, calm.engine(), Decide { choice })
            for (at in 1..calm.world.steps) {
                val scene = Scene()
                scene.world.failAt = at
                try { work(scene, scene.engine(), Decide { choice }) } catch (_: StorageProblem) { } // While planning: nothing was started.
                assertTrue("$name $choice $at", scene.contents().containsAll(contents))
                scene.world.restart()
                val engine = scene.engine()
                engine.history().filter { it.outcome != Outcome.DONE }.forEach { assertEquals("$name $choice $at", Outcome.DONE, engine.resume(it.id, { choice }).outcome) }
                val now = scene.seen()
                assertTrue("$name $choice $at\n$now\n${calm.seen()}", now == calm.seen() || now == Scene().seen())
            }
        }
    }

    @Test fun aCardPulledOutAtAnyStepLosesNothing() {
        for (storage in listOf("card", "phone")) for ((name, work) in works) {
            val calm = Scene()
            val contents = calm.contents()
            work(calm, calm.engine(), Decide { Choice.REPLACE })
            for (at in 1..calm.world.steps) {
                val scene = Scene()
                scene.world.goneAt = at; scene.world.goneStorage = storage
                try { work(scene, scene.engine(), Decide { Choice.REPLACE }) } catch (_: StorageProblem) { }
                assertTrue("$name $storage $at", scene.contents().containsAll(contents))
                scene.world.restart()
                val engine = scene.engine()
                engine.history().filter { it.outcome != Outcome.DONE }.forEach { assertEquals(Outcome.DONE, engine.resume(it.id, { Choice.REPLACE }).outcome) }
                val now = scene.seen()
                assertTrue("$name $storage $at", now == calm.seen() || now == Scene().seen())
            }
        }
    }
}
