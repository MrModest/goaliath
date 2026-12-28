package dev.goaliath.android

import java.net.URI
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNamingStrategy

// The parts of `GET /api/focus` (docs/API.md) that the widget shows. Unknown keys are ignored.
// Tickets (tasks, routines) are named by key such as LIFE-3; steps and environments by UUID.

@Serializable
data class Focus(
    val today: String,
    val due: List<TaskGroup> = emptyList(),
    val routines: List<RoutineGroup> = emptyList(),
    val pinned: List<TaskGroup> = emptyList(),
    val rail: Rail = Rail(),
)

@Serializable
data class TaskGroup(val task: TaskSummary, val steps: List<Step>)

@Serializable
data class TaskSummary(val key: String, val name: String, val progress: Progress)

@Serializable
data class Progress(val done: Int, val total: Int)

@Serializable
data class Step(
    val id: String,
    val taskKey: String,
    val text: String,
    val status: String,
    val due: String? = null,
    val environmentIds: List<String> = emptyList(),
    val pinned: Boolean = false,
    val pinnedAt: String? = null,
    val pinAgeDays: Int? = null,
)

/** `GET /api/tickets/:key` for a task, for the step sheet. */
@Serializable
data class TaskDetail(
    val key: String,
    val name: String,
    val breadcrumb: List<Crumb> = emptyList(),
    val steps: List<Step> = emptyList(),
)

/** `GET /api/tasks/search`, for moving a step. */
@Serializable
data class TaskOption(val key: String, val name: String, val breadcrumb: List<Crumb> = emptyList())

/** [parent] is null for routines whose parent was removed outside the API. */
@Serializable
data class RoutineGroup(val parent: Crumb? = null, val breadcrumb: List<Crumb> = emptyList(), val routines: List<Routine>)

@Serializable
data class Crumb(val name: String)

@Serializable
data class Routine(val key: String, val name: String, val scheduleText: String, val streak: Int)

@Serializable
data class Rail(val routines: List<RailRoutine> = emptyList())

@Serializable
data class RailRoutine(val key: String, val week: List<Tick> = emptyList())

@Serializable
data class Tick(val date: String, val value: String, val tickedAt: String)

@Serializable
data class Environment(val id: String, val name: String, val icon: String? = null, val color: String? = null)

@OptIn(ExperimentalSerializationApi::class)
val json = Json {
    ignoreUnknownKeys = true
    namingStrategy = JsonNamingStrategy.SnakeCase
}

fun parseFocus(text: String): Focus = json.decodeFromString(text)

internal inline fun <reified T> decodeWidgetCache(text: String?): T? =
    if (text == null) null else try {
        json.decodeFromString<T>(text)
    } catch (_: SerializationException) {
        null
    }

internal inline fun <reified T> cachedOrFetch(text: String?, fetch: () -> String): T =
    decodeWidgetCache<T>(text) ?: json.decodeFromString<T>(fetch())

/** Same cycle as the web app's step circle. */
fun nextStatus(status: String): String = when (status) {
    "todo" -> "wip"
    "wip" -> "done"
    "done" -> "skip"
    else -> "todo"
}

fun isOpen(step: Step) = step.status == "todo" || step.status == "wip"

fun openCount(groups: List<TaskGroup>) = groups.sumOf { group -> group.steps.count(::isOpen) }

/** "3d late" for an overdue step, "today" for one due today, null otherwise. */
fun dueLabel(due: String?, today: String): String? {
    if (due == null) return null
    val late = ChronoUnit.DAYS.between(LocalDate.parse(due), LocalDate.parse(today))
    return when {
        late > 0 -> "${late}d late"
        late == 0L -> "today"
        else -> null
    }
}

/** Pin age as the web shows it: "new" on the day it was pinned, then "4d". */
fun pinAgeLabel(days: Int): String = if (days == 0) "new" else "${days}d"

fun isOldPin(days: Int) = days > 10

fun headerDate(today: String): String =
    LocalDate.parse(today).format(DateTimeFormatter.ofPattern("EEE d MMM"))

fun localTime(timestamp: String, zone: ZoneId = ZoneId.systemDefault()): String =
    Instant.parse(timestamp).atZone(zone).format(DateTimeFormatter.ofPattern("HH:mm"))

fun todayTick(focus: Focus, routineKey: String): Tick? =
    focus.rail.routines.firstOrNull { it.key == routineKey }?.week?.firstOrNull { it.date == focus.today }

/** Optimistic copy with one step's status changed. */
fun Focus.withStepStatus(stepId: String, status: String): Focus {
    fun List<TaskGroup>.patch() = map { group ->
        group.copy(steps = group.steps.map { if (it.id == stepId) it.copy(status = status) else it })
    }
    return copy(due = due.patch(), pinned = pinned.patch())
}

/** Optimistic copy with today's tick of one routine set, or cleared when [value] is null. */
fun Focus.withTodayTick(routineKey: String, value: String?, now: Instant = Instant.now()): Focus {
    val rest = rail.routines.filter { it.key != routineKey }
    val week = rail.routines.firstOrNull { it.key == routineKey }?.week.orEmpty().filter { it.date != today }
    val tick = value?.let { listOf(Tick(today, it, now.truncatedTo(ChronoUnit.SECONDS).toString())) }.orEmpty()
    return copy(rail = Rail(rest + RailRoutine(routineKey, week + tick)))
}

/**
 * Turns what the user typed into a base URL such as `http://host:3000`, or null when it isn't one.
 * A missing scheme means http, and trailing slashes are dropped.
 */
fun normalizeBaseUrl(input: String): String? {
    val text = input.trim()
    if (text.isEmpty() || text.any { it.isWhitespace() }) return null
    val withScheme = (if ("://" in text) text else "http://$text").trimEnd('/')
    val uri = runCatching { URI(withScheme) }.getOrNull() ?: return null
    if (uri.scheme !in setOf("http", "https") || uri.host.isNullOrEmpty()) return null
    if (uri.rawQuery != null || uri.rawFragment != null || uri.userInfo != null) return null
    return withScheme
}

/** Steps done or skipped over all steps, like task progress on the server. */
fun progressOf(steps: List<Step>) = Progress(steps.count { it.status == "done" || it.status == "skip" }, steps.size)

fun TaskDetail.withStep(id: String, change: (Step) -> Step) = copy(steps = steps.map { if (it.id == id) change(it) else it })

/** Due text in the sheet: the overdue and today chips, otherwise a short date such as "Tue 22 Dec". */
fun dueText(due: String, today: String): String =
    dueLabel(due, today) ?: LocalDate.parse(due).format(DateTimeFormatter.ofPattern("EEE d MMM"))

/** Days since a step was pinned, counted in [zone]; the server does the same in its own zone. */
fun pinAgeDays(pinnedAt: String, today: String, zone: ZoneId = ZoneId.systemDefault()): Int =
    ChronoUnit.DAYS.between(Instant.parse(pinnedAt).atZone(zone).toLocalDate(), LocalDate.parse(today)).toInt()

/** The step the sheet shows after [removed] leaves the task: the next one, else the previous one, else none. */
fun selectionAfterRemoval(steps: List<Step>, removed: String): String? {
    val index = steps.indexOfFirst { it.id == removed }
    if (index < 0) return steps.firstOrNull()?.id
    return (steps.getOrNull(index + 1) ?: steps.getOrNull(index - 1))?.id
}
