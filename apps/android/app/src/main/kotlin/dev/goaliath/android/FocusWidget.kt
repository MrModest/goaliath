package dev.goaliath.android

import android.appwidget.AppWidgetManager
import android.content.Context
import android.content.Intent
import androidx.core.net.toUri
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.datastore.preferences.core.Preferences
import androidx.glance.ColorFilter
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.action.Action
import androidx.glance.action.ActionParameters
import androidx.glance.action.actionParametersOf
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.lazy.LazyColumn
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.color.ColorProvider
import androidx.glance.currentState
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.concurrent.TimeUnit

// Palette from docs/DEVELOPMENT.md; lavender is oklch(0.74 0.09 295) in sRGB.
private val Page = Color(0xF21F1F21)
private val Sunken = Color(0xFF18191A)
private val Menu = Color(0xFF2B2C2F)
private val Rule = Color(0xFF2A2B2E)
private val Ink = Color(0xFFE6E6E8)
private val Muted = Color(0xFF9A9BA1)
private val Lavender = Color(0xFFAFA0DE)
private val Red = Color(0xFFFF8A8E)
private val RedBg = Color(0x2EE5484D)
private val Green = Color(0xFF6FD8A6)
private val GreenBg = Color(0x2E3FB27F)
private val Flame = Color(0xFFDAB68D)

private fun color(c: Color): ColorProvider = ColorProvider(day = c, night = c)

private fun style(c: Color, size: TextUnit, bold: Boolean = false) =
    TextStyle(color = color(c), fontSize = size, fontWeight = if (bold) FontWeight.Bold else FontWeight.Normal)

// Not the old Long keys ("step", "routine"): actions still on screen from an older version are ignored.
private val StepKey = ActionParameters.Key<String>("step_id")
private val StatusKey = ActionParameters.Key<String>("status")
private val RoutineKey = ActionParameters.Key<String>("routine_key")
private val TickKey = ActionParameters.Key<String>("tick")

internal fun stepIcon(status: String) = when (status) {
    "wip" -> R.drawable.step_wip
    "done" -> R.drawable.step_done
    "skip" -> R.drawable.step_skip
    else -> R.drawable.step_todo
}

private fun openUrl(url: String): Action = actionStartActivity(Intent(Intent.ACTION_VIEW, url.toUri()))

class FocusWidget : GlanceAppWidget() {
    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val appWidgetId = GlanceAppWidgetManager(context).getAppWidgetId(id)
        provideContent { Content(currentState(), appWidgetId) }
    }
}

@Composable
private fun Content(prefs: Preferences, appWidgetId: Int) {
    val base = prefs[WidgetKeys.baseUrl]
    val focus = decodeWidgetCache<Focus>(prefs[WidgetKeys.focus])
    val environments = decodeWidgetCache<List<Environment>>(prefs[WidgetKeys.environments]).orEmpty()
    val env = prefs[WidgetKeys.env]
    val realm = prefs[WidgetKeys.realm]
    val updatedAt = prefs[WidgetKeys.updatedAt]
    val offline = prefs[WidgetKeys.offline] == true

    Column(GlanceModifier.fillMaxSize().background(Page).cornerRadius(22.dp).padding(12.dp, 12.dp, 12.dp, 10.dp)) {
        Header(focus, realm, environments.firstOrNull { it.id == env }?.name ?: "Anywhere", appWidgetId)
        Box(GlanceModifier.defaultWeight().fillMaxWidth().padding(top = 8.dp)) {
            when {
                base == null -> Message(
                    "Set the server URL in the Goaliath app.",
                    actionStartActivity(Intent().setClassName(PACKAGE, "$PACKAGE.SettingsActivity")),
                )
                focus == null -> Message(if (offline) "Can't reach the server." else "Loading…")
                else -> Feed(focus, base, environments, realm)
            }
        }
        if (prefs[WidgetKeys.realmUnavailable] == true) {
            Text("Realm unavailable · showing all realms", style = style(Muted, 11.sp))
        }
        Footer(base, updatedAt, offline, prefs[WidgetKeys.localNetworkPermissionMissing] == true, appWidgetId)
    }
}

private const val PACKAGE = "dev.goaliath.android"

@Composable
private fun Header(focus: Focus?, realm: String?, envName: String, appWidgetId: Int) {
    Row(GlanceModifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Box(GlanceModifier.size(20.dp).background(Lavender).cornerRadius(10.dp), contentAlignment = Alignment.Center) {
            Text("G", style = style(Page, 11.sp, bold = true))
        }
        Spacer(GlanceModifier.width(8.dp))
        Column(GlanceModifier.defaultWeight()) {
            Text("Focus · ${realm ?: "All realms"}", style = style(Ink, 14.sp, bold = true))
            if (focus != null) {
                val open = openCount(focus.due) + openCount(focus.pinned)
                Text("${headerDate(focus.today)} · $open open", style = style(Muted, 11.sp), maxLines = 1)
            }
        }
        val pick = actionStartActivity(
            Intent().setClassName(PACKAGE, "$PACKAGE.EnvironmentActivity")
                .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId)
                .setData("goaliath://widget/$appWidgetId".toUri()),
        )
        Box(
            GlanceModifier.height(32.dp).background(Menu).cornerRadius(16.dp).padding(horizontal = 10.dp).clickable(pick),
            contentAlignment = Alignment.Center,
        ) {
            Text("$envName ▾", style = style(Ink, 11.sp), maxLines = 1)
        }
        Spacer(GlanceModifier.width(6.dp))
        Box(
            GlanceModifier.size(34.dp).background(Menu).cornerRadius(17.dp).clickable(actionRunCallback<RefreshAction>()),
            contentAlignment = Alignment.Center,
        ) {
            Icon(R.drawable.ph_arrows_clockwise, Ink, 14.dp, "Refresh Focus")
        }
    }
}

@Composable
private fun Message(text: String, onClick: Action? = null) {
    val modifier = GlanceModifier.fillMaxSize().padding(8.dp)
    Box(if (onClick == null) modifier else modifier.clickable(onClick), contentAlignment = Alignment.Center) {
        Text(text, style = style(Muted, 13.sp))
    }
}

@Composable
private fun Icon(res: Int, tint: Color, size: Dp, description: String? = null) {
    Image(ImageProvider(res), description, GlanceModifier.size(size), colorFilter = ColorFilter.tint(color(tint)))
}

@Composable
private fun Feed(focus: Focus, base: String, environments: List<Environment>, realm: String?) {
    val dueCount = openCount(focus.due)
    val pinnedCount = openCount(focus.pinned)
    val routineCount = focus.routines.sumOf { it.routines.size }
    if (focus.due.isEmpty() && focus.pinned.isEmpty() && focus.routines.isEmpty()) {
        Message("Nothing due, pinned or scheduled today.")
        return
    }
    LazyColumn(GlanceModifier.fillMaxSize()) {
        if (focus.due.isNotEmpty()) {
            item { SectionTitle("Due · $dueCount") }
            focus.due.forEach { group -> item { TaskCard(group, focus.today, base, environments, realm, pinAge = false) } }
        }
        if (focus.routines.isNotEmpty()) {
            item { SectionTitle("Routines today · $routineCount") }
            focus.routines.forEach { group -> item { RoutineCard(group, focus) } }
        }
        if (focus.pinned.isNotEmpty()) {
            item { SectionTitle("Pinned · $pinnedCount") }
            focus.pinned.forEach { group -> item { TaskCard(group, focus.today, base, environments, realm, pinAge = true) } }
        }
    }
}

@Composable
private fun SectionTitle(text: String) {
    Text(
        text.uppercase(),
        style = style(Muted, 10.sp, bold = true),
        modifier = GlanceModifier.padding(start = 2.dp, top = 4.dp, bottom = 4.dp),
    )
}

@Composable
private fun Card(content: @Composable () -> Unit) {
    Box(GlanceModifier.fillMaxWidth().padding(bottom = 6.dp)) {
        Column(GlanceModifier.fillMaxWidth().background(Sunken).cornerRadius(14.dp).padding(horizontal = 8.dp, vertical = 6.dp)) {
            content()
        }
    }
}

@Composable
private fun RuleLine() {
    Spacer(GlanceModifier.fillMaxWidth().height(1.dp).background(Rule))
}

@Composable
private fun TaskCard(group: TaskGroup, today: String, base: String, environments: List<Environment>, realm: String?, pinAge: Boolean) {
    val task = group.task
    Card {
        Row(
            GlanceModifier.fillMaxWidth().padding(top = 2.dp, bottom = 4.dp).clickable(openUrl("$base/tasks/${task.key}")),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(task.key, style = style(Lavender, 11.sp, bold = true))
            Spacer(GlanceModifier.width(6.dp))
            Text(task.name, style = style(Ink, 12.sp, bold = true), maxLines = 1, modifier = GlanceModifier.defaultWeight())
            Text("${task.progress.done}/${task.progress.total}", style = style(Muted, 11.sp))
        }
        group.steps.forEachIndexed { index, step ->
            if (index > 0) RuleLine()
            StepRow(step, today, environments, realm, pinAge)
        }
    }
}

@Composable
private fun StepRow(step: Step, today: String, environments: List<Environment>, realm: String?, pinAge: Boolean) {
    val sheet = actionStartActivity(
        Intent().setClassName(PACKAGE, "$PACKAGE.StepSheetActivity")
            .putExtra(StepSheetActivity.STEP, step.id)
            .putExtra(StepSheetActivity.TASK, step.taskKey)
            .putExtra(StepSheetActivity.TODAY, today)
            .putExtra(StepSheetActivity.REALM, realm)
            .setData("goaliath://step/${step.id}".toUri()),
    )
    Row(GlanceModifier.fillMaxWidth().clickable(sheet), verticalAlignment = Alignment.Top) {
        Box(
            GlanceModifier.width(28.dp).height(30.dp).clickable(
                actionRunCallback<CycleStepAction>(actionParametersOf(StepKey to step.id, StatusKey to step.status)),
            ),
            contentAlignment = Alignment.CenterStart,
        ) {
            Image(ImageProvider(stepIcon(step.status)), "Step status: ${step.status}", GlanceModifier.size(18.dp))
        }
        Text(
            step.text,
            style = style(if (isOpen(step)) Ink else Muted, 13.sp),
            maxLines = 2,
            modifier = GlanceModifier.defaultWeight().padding(vertical = 6.dp),
        )
        Row(GlanceModifier.height(30.dp), verticalAlignment = Alignment.CenterVertically) {
            step.environmentIds.take(2).forEach { envId ->
                Spacer(GlanceModifier.width(6.dp))
                val environment = environments.firstOrNull { it.id == envId }
                Icon(envIcon(environment?.icon), environment.iconTint(Muted), 13.dp, environment?.name)
            }
            val due = if (pinAge) null else dueLabel(step.due, today)
            val age = step.pinAgeDays
            if (due != null) {
                Spacer(GlanceModifier.width(6.dp))
                val late = due != "today"
                Box(GlanceModifier.background(if (late) RedBg else GreenBg).cornerRadius(6.dp).padding(horizontal = 6.dp, vertical = 1.dp)) {
                    Text(due, style = style(if (late) Red else Green, 10.sp, bold = true))
                }
            } else if (pinAge && age != null) {
                Spacer(GlanceModifier.width(6.dp))
                Text(pinAgeLabel(age), style = style(if (isOldPin(age)) Red else Muted, 10.sp))
            }
        }
    }
}

@Composable
private fun RoutineCard(group: RoutineGroup, focus: Focus) {
    Card {
        Text(
            (group.breadcrumb + listOfNotNull(group.parent)).joinToString(" › ") { it.name }.ifEmpty { "No parent" },
            style = style(Muted, 11.sp),
            maxLines = 1,
            modifier = GlanceModifier.padding(top = 2.dp, bottom = 4.dp),
        )
        group.routines.forEachIndexed { index, routine ->
            if (index > 0) RuleLine()
            RoutineRow(routine, todayTick(focus, routine.key))
        }
    }
}

private fun tickAction(routine: Routine, value: String) =
    actionRunCallback<TickAction>(actionParametersOf(RoutineKey to routine.key, TickKey to value))

@Composable
private fun RoutineRow(routine: Routine, tick: Tick?) {
    Row(GlanceModifier.fillMaxWidth().height(40.dp), verticalAlignment = Alignment.CenterVertically) {
        val check = GlanceModifier.size(28.dp)
        Box(if (tick == null) check.clickable(tickAction(routine, "success")) else check, contentAlignment = Alignment.CenterStart) {
            val icon = when (tick?.value) {
                "success" -> R.drawable.step_done
                "fail" -> R.drawable.routine_failed
                else -> R.drawable.step_todo
            }
            Image(ImageProvider(icon), if (tick == null) "Mark today done" else "Today: ${tick.value}", GlanceModifier.size(18.dp))
        }
        Column(GlanceModifier.defaultWeight()) {
            Text(routine.name, style = style(if (tick == null) Ink else Muted, 13.sp), maxLines = 1)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(routine.scheduleText, style = style(Muted, 10.sp), maxLines = 1)
                Spacer(GlanceModifier.width(7.dp))
                Icon(R.drawable.ph_fire, Flame, 11.dp)
                Text(" ${routine.streak}", style = style(Flame, 10.sp))
            }
        }
        if (tick == null) {
            Box(GlanceModifier.size(30.dp).clickable(tickAction(routine, "fail")), contentAlignment = Alignment.Center) {
                Icon(R.drawable.ph_x, Muted, 15.dp, "Mark today failed")
            }
        } else {
            val label = if (tick.value == "success") localTime(tick.tickedAt) else "failed"
            Box(GlanceModifier.height(30.dp).clickable(tickAction(routine, "clear")), contentAlignment = Alignment.CenterEnd) {
                Text("$label · undo", style = style(if (tick.value == "success") Green else Red, 10.sp))
            }
        }
    }
}

@Composable
private fun Footer(base: String?, updatedAt: Long?, offline: Boolean, permissionMissing: Boolean, appWidgetId: Int) {
    Row(GlanceModifier.fillMaxWidth().padding(top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        val time = updatedAt?.let {
            Instant.ofEpochMilli(it).atZone(ZoneId.systemDefault()).format(DateTimeFormatter.ofPattern("HH:mm"))
        }
        val status = when {
            permissionMissing && base != null -> "Allow local network access in the app"
            offline && time != null -> "Offline · updated $time"
            offline -> "Offline"
            time != null -> "Updated $time"
            else -> ""
        }
        val statusModifier = GlanceModifier.defaultWeight()
        Text(
            status,
            style = style(if (offline) Red else Muted, 11.sp),
            modifier = if (permissionMissing && base != null) {
                statusModifier.clickable(actionStartActivity(Intent().setClassName(PACKAGE, "$PACKAGE.SettingsActivity")))
            } else {
                statusModifier
            },
        )
        if (base != null) {
            Box(
                GlanceModifier.height(32.dp).background(Lavender).cornerRadius(16.dp).padding(horizontal = 12.dp)
                    .clickable(actionStartActivity(
                        Intent().setClassName(PACKAGE, "$PACKAGE.QuickAddActivity")
                            .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId)
                            .setData("goaliath://quick-add/$appWidgetId".toUri()),
                    )),
                contentAlignment = Alignment.Center,
            ) {
                Text("+ Add", style = style(Page, 11.sp, bold = true))
            }
        }
    }
}

class RefreshAction : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        refresh(context, glanceId)
    }
}

class CycleStepAction : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val step = parameters[StepKey] ?: return
        val next = nextStatus(parameters[StatusKey] ?: return)
        optimistic(context, glanceId) { it.withStepStatus(step, next) }
        runCatching { loadBaseUrl(context)?.let { request(it, "PATCH", "/api/steps/$step", """{"status":"$next"}""") } }
        refresh(context, glanceId)
    }
}

class TickAction : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val routine = parameters[RoutineKey] ?: return
        val value = (parameters[TickKey] ?: return).takeIf { it != "clear" }
        var today: String? = null
        optimistic(context, glanceId) { focus -> today = focus.today; focus.withTodayTick(routine, value) }
        // The server's date, not the phone's: ticks belong to the server-local day (docs/API.md).
        val date = today ?: return refresh(context, glanceId)
        try {
            val base = loadBaseUrl(context) ?: return
            val path = "/api/tickets/$routine/ticks/$date"
            if (value == null) request(base, "DELETE", path) else request(base, "PUT", path, """{"value":"$value"}""")
        } catch (e: ApiException) {
            if (e.unresolvedKey) {
                invalidateFocus(context)
                return
            }
        } catch (_: java.io.IOException) {
            // Refresh marks the widget offline if the server is still unreachable.
        }
        refresh(context, glanceId)
    }
}

class RefreshWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        refreshAll(applicationContext)
        return Result.success()
    }
}

/**
 * Keeps a periodic refresh scheduled and optionally runs one now. The periodic work also stops
 * WorkManager from toggling its receiver, which would otherwise re-trigger widget updates in a loop.
 */
fun scheduleRefresh(context: Context, now: Boolean) {
    val work = WorkManager.getInstance(context)
    work.enqueueUniquePeriodicWork(
        "focus-periodic",
        ExistingPeriodicWorkPolicy.KEEP,
        PeriodicWorkRequestBuilder<RefreshWorker>(30, TimeUnit.MINUTES).build(),
    )
    if (now) work.enqueueUniqueWork("focus-now", ExistingWorkPolicy.REPLACE, OneTimeWorkRequestBuilder<RefreshWorker>().build())
}

class FocusWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = FocusWidget()

    override fun onUpdate(context: Context, appWidgetManager: AppWidgetManager, appWidgetIds: IntArray) {
        super.onUpdate(context, appWidgetManager, appWidgetIds)
        scheduleRefresh(context, now = true)
    }

    override fun onDisabled(context: Context) {
        super.onDisabled(context)
        WorkManager.getInstance(context).cancelUniqueWork("focus-periodic")
    }
}
