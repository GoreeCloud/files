// SPDX-License-Identifier: Apache-2.0
package com.goreecloud.files.engine

/** A place inside one storage. It cannot point outside of it, whatever a server or an archive calls a file. */
class StoragePath private constructor(val parts: List<String>) {
    val isRoot get() = parts.isEmpty()
    val name get() = parts.last()
    val parent get() = StoragePath(parts.dropLast(1))

    fun child(name: String) = StoragePath(parts + checked(name))

    fun isInside(other: StoragePath) =
        parts.size > other.parts.size && parts.subList(0, other.parts.size) == other.parts

    override fun equals(other: Any?) = other is StoragePath && other.parts == parts
    override fun hashCode() = parts.hashCode()
    override fun toString() = parts.joinToString("/")

    companion object {
        const val MAX_NAME_BYTES = 255
        val ROOT = StoragePath(emptyList())

        /** Reads "folder/file". Every name in it is checked. */
        fun of(text: String) = if (text.isEmpty()) ROOT else StoragePath(text.split('/').map(::checked))

        fun isSafeName(name: String) = name.isNotEmpty() && name != "." && name != ".." &&
            name.none { it == '/' || it == '\u0000' } &&
            // A half character cannot be stored. Two such names could become the same name on disk.
            Charsets.UTF_8.newEncoder().canEncode(name) &&
            name.toByteArray(Charsets.UTF_8).size <= MAX_NAME_BYTES

        private fun checked(name: String): String {
            if (!isSafeName(name)) throw UnsafeName()
            return name
        }
    }
}
