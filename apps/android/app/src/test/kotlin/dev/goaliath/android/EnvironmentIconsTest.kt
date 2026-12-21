package dev.goaliath.android

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

class EnvironmentIconsTest {
    @Test
    fun mapsTheWebCatalogue() {
        val web = generateSequence(File("").absoluteFile) { it.parentFile }
            .map { it.resolve("apps/web") }
            .first { it.resolve("package.json").isFile }
        val version = Regex(""""@phosphor-icons/react"\s*:\s*"([^"]+)"""")
            .find(web.resolve("package.json").readText())?.groupValues?.get(1)
        assertEquals("Refresh the Android vectors and catalogue after updating Phosphor", "2.1.10", version)

        // Snapshot of the pinned package lets Android CI run without installing web dependencies.
        val keys = checkNotNull(javaClass.getResourceAsStream("/web-environment-icons.txt"))
            .bufferedReader().use { it.readLines().toSet() }
        assertEquals(keys, environmentIcons.keys)
        assertEquals(keys.size, environmentIcons.values.toSet().size)
        for (key in keys) {
            assertEquals(key, environmentIcons.getValue(key), envIcon(key))
        }
        assertEquals(envIcon("MapPin"), envIcon("UnknownIcon"))
        assertEquals(envIcon("MapPin"), envIcon(null))
    }
}
