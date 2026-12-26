// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

import java.nio.file.Paths

/** Moves a folder back and forth until it is killed. Started by [LocalStorageTest]. */
fun main(args: Array<String>) {
    val temp = Paths.get(args[0])
    val engine = Engine(listOf(LocalStorage("phone", temp.resolve("phone")), LocalStorage("card", temp.resolve("card"))), FolderJournalStore(temp.resolve("journal")))
    println("ready")
    val keep = Decide { Choice.KEEP_BOTH }
    engine.history().filter { it.outcome == Outcome.UNFINISHED }.forEach { engine.resume(it.id, keep) }
    val folder = StoragePath.of("in")
    while (true) for ((from, to) in listOf("phone" to "card", "card" to "phone")) {
        try {
            engine.move(listOf(Place(from, folder)), Place(to, StoragePath.ROOT), keep)
        } catch (_: Refused) {
        }
    }
}
