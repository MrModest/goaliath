package dev.goaliath.android

import androidx.datastore.preferences.core.mutablePreferencesOf
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class WidgetRealmTest {
    @Test
    fun realmIsStoredPerWidgetAndFallsBackWhenItsPrefixDisappears() {
        val first = mutablePreferencesOf()
        val second = mutablePreferencesOf()
        val renamed = listOf(RealmOption("HOME", "Home"))
        first.setWidgetRealm("LIFE")
        assertEquals("LIFE", availableRealm(first[WidgetKeys.realm], listOf(RealmOption("LIFE", "Life"))))
        assertNull(second[WidgetKeys.realm])
        val fallback = availableRealm(first[WidgetKeys.realm], renamed)
        assertNull(fallback)
        first.setWidgetRealm(fallback)
        assertNull(first[WidgetKeys.realm])
    }

    @Test
    fun buildsScopedAndAllRealmRequests() {
        assertEquals("/api/focus", focusPath(null))
        assertEquals("/api/focus?env=abc", focusPath("abc"))
        assertEquals("/api/focus?realm=LIFE", focusPath(null, "LIFE"))
        assertEquals("/api/focus?env=abc&realm=LIFE", focusPath("abc", "LIFE"))
        assertEquals("/api/tasks/search?q=a+%26+b", taskSearchPath("a & b", null))
        assertEquals("/api/tasks/search?q=LIFE-12&realm=LIFE", taskSearchPath("LIFE-12", "LIFE"))

        val task = newTaskBody(" New task ", "HOME", "2026-12-29", true)
        assertEquals("task", task["kind"]?.jsonPrimitive?.content)
        assertEquals("New task", task["name"]?.jsonPrimitive?.content)
        assertEquals("HOME", task["realm"]?.jsonPrimitive?.content)
        assertEquals("2026-12-29", task["deadline"]?.jsonPrimitive?.content)
        assertEquals("true", task["pinned"]?.jsonPrimitive?.content)
        assertNull(task["parent"])
    }
}
