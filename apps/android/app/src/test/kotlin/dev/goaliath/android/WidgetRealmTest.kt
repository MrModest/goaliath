package dev.goaliath.android

import androidx.datastore.preferences.core.mutablePreferencesOf
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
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

    @Test
    fun onlyErrorsAboutTheRequestedKeyInvalidateIt() {
        assertTrue(ApiException("", 400, "Invalid key 'T-12': keys start with a realm prefix such as LIFE-12; G-, T-, R- and P- keys are retired").unresolvedKey("T-12"))
        assertTrue(ApiException("", 400, "Invalid key '12'; expected a realm prefix and a number such as LIFE-12").unresolvedKey("12"))
        assertTrue(ApiException("", 404, "LIFE-12 not found").unresolvedKey("LIFE-12"))
        assertFalse(ApiException("", 404, "environment 0195 not found").unresolvedKey("LIFE-12"))
        assertFalse(ApiException("", 404, "LIFE-13 not found").unresolvedKey("LIFE-12"))
        assertFalse(ApiException("", 400, "text is required").unresolvedKey("LIFE-12"))
    }

    @Test
    fun quickAddRequiresAChoiceWhenTheWidgetRealmIsUnavailable() {
        val realms = json.decodeFromString<List<RealmOption>>(
            """[
                {"prefix":"LIFE","name":"Life","color":"lavender","position":0,"ticket_count":0},
                {"prefix":"HOME","name":"Home","color":"blue","position":1,"ticket_count":2}
            ]""",
        )
        assertEquals(listOf(RealmOption("LIFE", "Life"), RealmOption("HOME", "Home")), realms)
        assertNull(quickAddRealm(null, null, realms))
        assertEquals("HOME", quickAddRealm(null, "HOME", realms))
        assertEquals("LIFE", quickAddRealm("LIFE", "HOME", realms))

        val remaining = realms.afterCreateFailure("LIFE", ApiException("", 404, "realm LIFE not found"))
        val widgetRealm = availableRealm("LIFE", remaining)
        assertNull(quickAddRealm(widgetRealm, null, remaining))
        assertEquals("HOME", quickAddRealm(widgetRealm, "HOME", remaining))
        assertEquals(realms, realms.afterCreateFailure("LIFE", ApiException("", 404, "environment 0195 not found")))
    }
}
