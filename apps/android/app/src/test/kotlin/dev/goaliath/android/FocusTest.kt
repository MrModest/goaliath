package dev.goaliath.android

import java.time.Instant
import java.time.ZoneOffset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FocusTest {
    // Trimmed from a real `GET /api/focus` response; extra keys must be ignored.
    private val sample = """
        {
          "today": "2026-12-20",
          "counts": {"overdue": 1, "due_today": 1, "routines": 1, "pinned": 1},
          "due": [{
            "task": {"kind": "task", "key": "T-19", "name": "Renew passport", "status": "todo", "pinned": true,
                     "deadline": null, "labels": [], "spaces": [], "effective_spaces": [],
                     "progress": {"done": 1, "total": 3}, "step_statuses": ["todo", "wip", "done"],
                     "environment_ids": ["01940000-0000-7000-8000-0000000000e3"], "comment_count": 0, "pinned_step_count": 0, "updated_at": "2026-12-20T08:00:00Z"},
            "breadcrumb": [{"kind": "goal", "key": "G-1", "name": "Life admin"}],
            "steps": [
              {"id": "01940000-0000-7000-8000-000000000005", "task_key": "T-19", "text": "Book an appointment", "status": "todo", "due": "2026-12-17",
               "environment_ids": ["01940000-0000-7000-8000-0000000000e3"], "position": 0, "pinned": false, "pinned_at": null,
               "created_at": "2026-12-01T08:00:00Z", "updated_at": "2026-12-01T08:00:00Z", "pin_age_days": null},
              {"id": "01940000-0000-7000-8000-000000000006", "task_key": "T-19", "text": "Print the form", "status": "wip", "due": "2026-12-20",
               "environment_ids": [], "position": 1, "pinned": true, "pinned_at": "2026-12-16T08:00:00Z",
               "created_at": "2026-12-01T08:00:00Z", "updated_at": "2026-12-01T08:00:00Z", "pin_age_days": 4}
            ]
          }],
          "routines": [{
            "parent": {"kind": "project", "key": "P-2", "name": "Mobility", "status": "in_progress"},
            "breadcrumb": [{"kind": "goal", "key": "G-3", "name": "Wellbeing"}],
            "routines": [{"kind": "routine", "key": "R-7", "name": "Stretch", "labels": [], "spaces": [], "effective_spaces": [], "status": "building", "pinned": true, "schedule_text": "every day",
                          "time": "08:00", "scheduled_today": true, "streak": 5}]
          }, {
            "parent": null,
            "breadcrumb": [],
            "routines": [{"kind": "routine", "key": "R-8", "name": "Orphan", "status": "building", "pinned": true,
                          "schedule_text": "every day", "time": null, "scheduled_today": true, "streak": 0}]
          }],
          "pinned": [],
          "rail": {
            "routines": [{"kind": "routine", "key": "R-7", "name": "Stretch", "scheduled_today": true,
                          "week": [{"date": "2026-12-19", "value": "fail", "ticked_at": "2026-12-19T22:00:00Z"},
                                   {"date": "2026-12-20", "value": "success", "ticked_at": "2026-12-20T08:15:00Z"}]}],
            "coming_up": []
          }
        }
    """.trimIndent()

    @Test
    fun parsesFocus() {
        val focus = parseFocus(sample)
        assertEquals("2026-12-20", focus.today)
        val step = focus.due.single().steps.first()
        assertEquals("T-19", step.taskKey)
        assertEquals(listOf("01940000-0000-7000-8000-0000000000e3"), step.environmentIds)
        assertEquals("T-19", focus.due.single().task.key)
        assertEquals(Progress(1, 3), focus.due.single().task.progress)
        assertEquals(4, focus.due.single().steps[1].pinAgeDays)
        val (group, orphan) = focus.routines
        assertEquals("every day", group.routines.single().scheduleText)
        assertEquals(listOf("Wellbeing", "Mobility"), (group.breadcrumb + listOfNotNull(group.parent)).map { it.name })
        assertNull("a routine whose parent was removed outside the API", orphan.parent)
        assertEquals("R-8", orphan.routines.single().key)
        assertEquals("success", todayTick(focus, "R-7")?.value)
        assertEquals(2, openCount(focus.due))
    }

    @Test
    fun loadsCurrentDataWhenQuickAddHasPreUpgradeCaches() {
        val oldFocus = sample
            .replace("\"01940000-0000-7000-8000-000000000005\"", "5")
            .replace("\"key\": \"R-7\"", "\"id\": 7")
        val oldEnvironments = """[{"id": 3, "name": "Home"}]"""
        val currentEnvironments = """[{"id": "01940000-0000-7000-8000-0000000000e3", "name": "Home"}]"""

        val focus = cachedOrFetch<Focus>(oldFocus) { sample }
        val environments = cachedOrFetch<List<Environment>>(oldEnvironments) { currentEnvironments }

        assertEquals("T-19", focus.due.single().task.key)
        assertEquals(focus.due.single().steps.first().environmentIds.single(), environments.single().id)
    }

    @Test
    fun reencodedFocusParsesAgain() {
        val focus = parseFocus(sample)
        assertEquals(focus, parseFocus(json.encodeToString(Focus.serializer(), focus)))
    }

    @Test
    fun statusCycleMatchesTheWeb() {
        assertEquals("wip", nextStatus("todo"))
        assertEquals("done", nextStatus("wip"))
        assertEquals("skip", nextStatus("done"))
        assertEquals("todo", nextStatus("skip"))
    }

    @Test
    fun optimisticStepAndTickChanges() {
        val focus = parseFocus(sample)
        val stepped = focus.withStepStatus("01940000-0000-7000-8000-000000000005", "wip")
        assertEquals("wip", stepped.due.single().steps.first().status)
        assertEquals("wip", stepped.due.single().steps[1].status)

        val cleared = focus.withTodayTick("R-7", null)
        assertNull(todayTick(cleared, "R-7"))
        assertEquals(1, cleared.rail.routines.single().week.size)

        val failed = focus.withTodayTick("R-7", "fail", Instant.parse("2026-12-20T09:00:00.123Z"))
        assertEquals(Tick("2026-12-20", "fail", "2026-12-20T09:00:00Z"), todayTick(failed, "R-7"))
    }

    @Test
    fun dueAndPinLabels() {
        assertEquals("3d late", dueLabel("2026-12-17", "2026-12-20"))
        assertEquals("today", dueLabel("2026-12-20", "2026-12-20"))
        assertNull(dueLabel("2026-12-21", "2026-12-20"))
        assertNull(dueLabel(null, "2026-12-20"))
        assertEquals("1d late", dueText("2026-12-19", "2026-12-20"))
        assertEquals("new", pinAgeLabel(0))
        assertEquals("4d", pinAgeLabel(4))
        assertFalse(isOldPin(10))
        assertTrue(isOldPin(11))
        assertEquals(4, pinAgeDays("2026-12-16T23:30:00Z", "2026-12-20", ZoneOffset.UTC))
        assertEquals(3, pinAgeDays("2026-12-16T23:30:00Z", "2026-12-20", ZoneOffset.ofHours(2)))
        assertEquals("08:15", localTime("2026-12-20T08:15:00Z", ZoneOffset.UTC))
    }

    @Test
    fun normalizesBaseUrls() {
        assertEquals("http://example.test:3000", normalizeBaseUrl(" http://example.test:3000/ "))
        assertEquals("http://example.test:3000", normalizeBaseUrl("example.test:3000"))
        assertEquals("https://example.test/goaliath", normalizeBaseUrl("https://example.test/goaliath//"))
        assertNull(normalizeBaseUrl(""))
        assertNull(normalizeBaseUrl("ftp://example.test"))
        assertNull(normalizeBaseUrl("http://"))
        assertNull(normalizeBaseUrl("http://exa mple.test"))
        assertNull(normalizeBaseUrl("http://example.test/?x=1"))
        assertNull(normalizeBaseUrl("http://user@example.test"))
    }

    @Test
    fun sheetStepLogic() {
        val steps = parseFocus(sample).due.single().steps
        val task = TaskDetail("T-19", "Renew passport", steps = steps)
        assertEquals(Progress(0, 2), progressOf(task.steps))
        val done = task.withStep("01940000-0000-7000-8000-000000000005") { it.copy(status = "done") }
        assertEquals(Progress(1, 2), progressOf(done.steps))
        assertEquals("Print the form", done.steps[1].text)

        assertEquals("01940000-0000-7000-8000-000000000006", selectionAfterRemoval(steps, "01940000-0000-7000-8000-000000000005"))
        assertEquals("01940000-0000-7000-8000-000000000005", selectionAfterRemoval(steps, "01940000-0000-7000-8000-000000000006"))
        assertNull(selectionAfterRemoval(steps.take(1), "01940000-0000-7000-8000-000000000005"))
    }
}
