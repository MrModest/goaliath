package dev.goaliath.android

import android.content.Intent
import androidx.core.net.toUri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset
import java.time.temporal.ChronoUnit
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray

/**
 * The step sheet: a translucent activity drawn as a bottom sheet over the home screen, because a
 * widget can't show one itself. Every change is applied locally, sent to the server, reverted with
 * an inline message if the server refuses it, and followed by a widget refresh.
 */
class StepSheetActivity : ComponentActivity() {
    companion object {
        const val STEP = "step"
        const val TASK = "task"
        const val TODAY = "today"
        const val REALM = "realm"
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val step = intent.getStringExtra(STEP) ?: return finish()
        val task = intent.getStringExtra(TASK) ?: return finish()
        // The server's today from the widget, so chips match Focus.
        val today = intent.getStringExtra(TODAY) ?: LocalDate.now().toString()
        setContent { GoaliathTheme { StepSheet(step, task, today) } }
    }

    override fun onStop() {
        super.onStop()
        scheduleRefresh(this, now = true)
    }

    private fun open(url: String) {
        startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
    }

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun StepSheet(initialStep: String, initialTask: String, today: String) {
        val scope = rememberCoroutineScope()
        val contentScroll = rememberScrollState()
        val focusManager = LocalFocusManager.current
        var base by remember { mutableStateOf<String?>(null) }
        var taskKey by remember { mutableStateOf(initialTask) }
        var selected by remember { mutableStateOf(initialStep) }
        var task by remember { mutableStateOf<TaskDetail?>(null) }
        var environments by remember { mutableStateOf<List<Environment>>(emptyList()) }
        var message by remember { mutableStateOf<Pair<Boolean, String>?>(null) }
        var dialog by remember { mutableStateOf<String?>(null) }
        var menu by remember { mutableStateOf(false) }
        var dragged by remember { mutableFloatStateOf(0f) }

        suspend fun load() {
            val url = base ?: loadBaseUrl(this@StepSheetActivity) ?: return finish()
            base = url
            try {
                task = json.decodeFromString<TaskDetail>(request(url, "GET", "/api/tickets/$taskKey"))
                environments = json.decodeFromString(request(url, "GET", "/api/environments"))
            } catch (e: Exception) {
                if (e is ApiException && e.unresolvedKey(taskKey)) invalidateFocus(this@StepSheetActivity)
                message = false to if (isLocalNetworkPermissionMissing()) {
                    LocalNetworkHint
                } else {
                    "Could not load the step: ${e.message ?: e.javaClass.simpleName}"
                }
            }
        }
        LaunchedEffect(Unit) { load() }

        fun failed(e: Exception) {
            if (e is ApiException && e.unresolvedKey(taskKey)) scope.launch { invalidateFocus(this@StepSheetActivity) }
            message = false to (if (isLocalNetworkPermissionMissing()) LocalNetworkHint else e.message ?: e.javaClass.simpleName)
        }

        /** Sends a write; on failure restores [before] and shows the error. */
        fun send(before: TaskDetail?, call: suspend (String) -> Unit) {
            message = null
            val url = base ?: return
            scope.launch {
                try {
                    call(url)
                    scheduleRefresh(this@StepSheetActivity, now = true)
                } catch (e: Exception) {
                    task = before
                    failed(e)
                }
            }
        }

        fun patch(step: Step, body: JsonObject, local: (Step) -> Step) {
            val before = task
            task = task?.withStep(step.id, local)
            send(before) { request(it, "PATCH", "/api/steps/${step.id}", body.toString()) }
        }

        fun setStatus(step: Step, status: String) =
            patch(step, buildJsonObject { put("status", status) }) { it.copy(status = status) }

        fun setDue(step: Step, due: String?) =
            patch(step, buildJsonObject { put("due", due) }) { it.copy(due = due) }

        fun setPinned(step: Step, pinned: Boolean) =
            patch(step, buildJsonObject { put("pinned", pinned) }) {
                it.copy(pinned = pinned, pinnedAt = if (pinned) Instant.now().truncatedTo(ChronoUnit.SECONDS).toString() else null)
            }

        fun setEnvironments(step: Step, ids: List<String>) =
            patch(step, buildJsonObject { putJsonArray("environment_ids") { ids.forEach { add(it) } } }) {
                it.copy(environmentIds = ids)
            }

        val current = task?.let { detail -> detail.steps.firstOrNull { it.id == selected } }

        Box(
            Modifier.fillMaxSize().background(Color(0x99000000))
                .clickable(remember { MutableInteractionSource() }, null, onClick = ::finish),
            contentAlignment = Alignment.BottomCenter,
        ) {
            Column(
                Modifier.fillMaxWidth().fillMaxHeight(0.72f).offset { IntOffset(0, dragged.roundToInt()) }
                    .clip(RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp)).background(PageColor)
                    .clickable(remember { MutableInteractionSource() }, null) {}
                    .imePadding().navigationBarsPadding(),
            ) {
                // Handle and breadcrumb: drag down to close.
                Column(
                    Modifier.fillMaxWidth().draggable(
                        rememberDraggableState { delta -> dragged = (dragged + delta).coerceAtLeast(0f) },
                        Orientation.Vertical,
                        onDragStopped = { if (dragged > 200f) finish() else dragged = 0f },
                    ).padding(horizontal = 16.dp),
                ) {
                    Box(
                        Modifier.padding(vertical = 8.dp).size(36.dp, 4.dp).clip(CircleShape).background(MutedColor)
                            .align(Alignment.CenterHorizontally),
                    )
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        val detail = task
                        Column(
                            Modifier.weight(1f).clickable(enabled = detail != null) { open("${base}/tasks/$taskKey") },
                        ) {
                            if (detail != null) {
                                if (detail.breadcrumb.isNotEmpty()) {
                                    Text(detail.breadcrumb.joinToString(" › ") { it.name }, color = MutedColor, fontSize = 12.sp, maxLines = 1)
                                }
                                Row {
                                    Text(detail.key, color = LavenderColor, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                                    Text(
                                        " ${detail.name} ›",
                                        color = InkColor,
                                        fontWeight = FontWeight.Bold,
                                        fontSize = 14.sp,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                        Box {
                            Box(
                                Modifier.size(40.dp).clip(RoundedCornerShape(10.dp)).background(CardColor)
                                    .clickable(enabled = current != null) { menu = true },
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(painterResource(R.drawable.ph_dots_three_vertical), "Step actions", tint = InkColor, modifier = Modifier.size(20.dp))
                            }
                            DropdownMenu(expanded = menu && current != null, onDismissRequest = { menu = false }) {
                                val step = current ?: return@DropdownMenu
                                DropdownMenuItem({ Text("Skip step") }, { menu = false; setStatus(step, "skip") })
                                DropdownMenuItem(
                                    { Text(if (step.pinned) "Unpin" else "Pin to Focus") },
                                    { menu = false; setPinned(step, !step.pinned) },
                                )
                                DropdownMenuItem({ Text("Delete step", color = RedColor) }, { menu = false; dialog = "delete" })
                                DropdownMenuItem(
                                    { Text("Open in Goaliath") },
                                    { menu = false; open("$base/tasks/$taskKey#step-${step.id}") },
                                )
                            }
                        }
                    }
                }

                Column(
                    Modifier.weight(1f).verticalScroll(contentScroll).padding(16.dp, 10.dp, 16.dp, 8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    message?.let { (ok, text) ->
                        Text(text, color = if (ok) GreenColor else RedColor, fontSize = 13.sp)
                        if (text == LocalNetworkHint) {
                            TextButton(onClick = {
                                startActivity(Intent(this@StepSheetActivity, SettingsActivity::class.java))
                            }) { Text("Open Goaliath settings") }
                        }
                    }
                    val detail = task
                    if (detail == null || current == null) {
                        if (detail != null) Text("This step is no longer in ${detail.key}.", color = MutedColor)
                        return@Column
                    }
                    key(current.id) {
                        Hero(current, onCycle = { setStatus(current, nextStatus(current.status)) }) { text ->
                            patch(current, buildJsonObject { put("text", text) }) { it.copy(text = text) }
                        }
                    }
                    val stepEnvironments = environments.filter { it.id in current.environmentIds }
                    val firstEnvironment = stepEnvironments.firstOrNull()
                    Property(
                        envIcon(firstEnvironment?.icon), "Environment", onClick = { dialog = "env" },
                        iconTint = firstEnvironment.iconTint(MutedColor),
                    ) {
                        Text(
                            (stepEnvironments.joinToString(", ") { it.name }.ifEmpty { "None" }) + " ›",
                            color = if (stepEnvironments.isEmpty()) MutedColor else InkColor,
                            fontSize = 14.sp,
                        )
                    }
                    Property(R.drawable.ph_calendar_blank, "Due", onClick = { dialog = "due" }) {
                        val due = current.due
                        if (due == null) Text("Add due date", color = MutedColor, fontSize = 14.sp) else DueChip(due, today, large = true)
                    }
                    Property(R.drawable.ph_push_pin, "Focus pin", onClick = { setPinned(current, !current.pinned) }) {
                        val pinnedAt = current.pinnedAt
                        val label = when {
                            !current.pinned -> "Not pinned"
                            pinnedAt == null -> "Pinned"
                            else -> "Pinned · ${pinAgeLabel(pinAgeDays(pinnedAt, today).coerceAtLeast(0))}"
                        }
                        Text(label, color = if (current.pinned) InkColor else MutedColor, fontSize = 14.sp)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(vertical = 2.dp)) {
                        Chip("Today", accent = current.due == today) { setDue(current, today) }
                        val tomorrow = LocalDate.parse(today).plusDays(1).toString()
                        Chip("Tomorrow", accent = current.due == tomorrow) { setDue(current, tomorrow) }
                        Chip("Skip", accent = current.status == "skip") { setStatus(current, "skip") }
                        Chip("Move…") { dialog = "move" }
                    }
                    val progress = progressOf(detail.steps)
                    Text(
                        "STEPS IN ${detail.key} · ${progress.done}/${progress.total}",
                        color = MutedColor,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier.padding(start = 2.dp, top = 6.dp),
                    )
                    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(SunkenColor).padding(4.dp)) {
                        detail.steps.forEach { step ->
                            SiblingRow(step, step.id == selected, today, environments, onSelect = {
                                if (selected != step.id) {
                                    focusManager.clearFocus()
                                    selected = step.id
                                }
                            }) {
                                setStatus(step, nextStatus(step.status))
                            }
                        }
                    }
                    AddStep(contentScroll) { text ->
                        send(task) { url ->
                            val created = json.decodeFromString<Step>(
                                request(url, "POST", "/api/tickets/$taskKey/steps", buildJsonObject { put("text", text) }.toString()),
                            )
                            task = task?.let { it.copy(steps = it.steps + created) }
                        }
                    }
                }

                task?.let { detail ->
                    Composer(detail.key) { body, sent ->
                        send(task) { url ->
                            try {
                                request(url, "POST", "/api/tickets/$taskKey/comments", buildJsonObject { put("body", body) }.toString())
                                sent(true)
                                message = true to "Comment added to ${detail.key}"
                            } catch (e: Exception) {
                                sent(false)
                                throw e
                            }
                        }
                    }
                }
            }
        }

        val step = current
        when (dialog.takeIf { step != null }) {
            "delete" -> AlertDialog(
                onDismissRequest = { dialog = null },
                title = { Text("Delete step?") },
                text = { Text("\"${step!!.text}\" will be deleted from ${task?.key}.") },
                confirmButton = {
                    TextButton({
                        dialog = null
                        val before = task
                        val next = selectionAfterRemoval(before?.steps.orEmpty(), step!!.id)
                        task = before?.let { it.copy(steps = it.steps.filter { s -> s.id != step.id }) }
                        if (next != null) selected = next
                        send(before) { url ->
                            request(url, "DELETE", "/api/steps/${step.id}")
                            if (next == null) finish()
                        }
                    }) { Text("Delete", color = RedColor) }
                },
                dismissButton = { TextButton({ dialog = null }) { Text("Cancel") } },
            )
            "env" -> AlertDialog(
                onDismissRequest = { dialog = null },
                title = { Text("Environments") },
                text = {
                    Column(Modifier.verticalScroll(rememberScrollState())) {
                        environments.forEach { env ->
                            val on = env.id in step!!.environmentIds
                            PickerRow(env.name, envIcon(env.icon), on, env.iconTint(MutedColor), multiSelect = true) {
                                val next = if (on) step.environmentIds - env.id else step.environmentIds + env.id
                                // Environment list order, as the web app keeps it.
                                setEnvironments(step, environments.map { it.id }.filter { it in next })
                            }
                        }
                    }
                },
                confirmButton = { TextButton({ dialog = null }) { Text("Done") } },
            )
            "due" -> StepDateDialog(step!!.due, onDismiss = { dialog = null }) { due ->
                dialog = null
                setDue(step, due)
            }
            "move" -> TaskPickerDialog("Move to task", base, excludedTask = taskKey, realm = intent.getStringExtra(REALM), onDismiss = { dialog = null }) { target ->
                dialog = null
                send(task) { url ->
                    request(url, "PATCH", "/api/steps/${step!!.id}", buildJsonObject { put("task_key", target.key) }.toString())
                    taskKey = target.key
                    load()
                    message = true to "Moved to ${target.key}"
                }
            }
        }
    }

    @OptIn(ExperimentalLayoutApi::class)
    @Composable
    private fun Hero(step: Step, onCycle: () -> Unit, onRename: (String) -> Unit) {
        var editing by remember { mutableStateOf(false) }
        var draft by remember(step.id, step.text) { mutableStateOf(step.text) }
        val focus = remember { FocusRequester() }
        val keyboard = LocalSoftwareKeyboardController.current
        val currentImeVisible by rememberUpdatedState(WindowInsets.isImeVisible)
        var hadFocus by remember { mutableStateOf(false) }
        fun cancel() {
            editing = false
            draft = step.text
            keyboard?.hide()
        }
        BackHandler(enabled = editing) { cancel() }

        fun save() {
            if (!editing) return
            editing = false
            val text = draft.trim()
            if (text.isNotEmpty() && text != step.text) onRename(text) else draft = step.text
        }
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(CardColor).padding(14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Image(
                painterResource(stepIcon(step.status)),
                "Step status: ${step.status}",
                Modifier.size(28.dp).clip(CircleShape).clickable(onClick = onCycle),
            )
            Spacer(Modifier.width(12.dp))
            val style = TextStyle(color = InkColor, fontSize = 22.sp, fontWeight = FontWeight.Bold)
            if (editing) {
                BasicTextField(
                    draft,
                    { draft = it },
                    Modifier.weight(1f).focusRequester(focus)
                        .onPreviewKeyEvent {
                            if (it.key == Key.Escape) {
                                cancel()
                                true
                            } else {
                                false
                            }
                        }
                        .onFocusChanged {
                            if (it.isFocused) hadFocus = true else if (hadFocus) save()
                        },
                    textStyle = style,
                    cursorBrush = SolidColor(LavenderColor),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = {
                        save()
                        keyboard?.hide()
                    }),
                )
                LaunchedEffect(Unit) {
                    focus.requestFocus()
                    keyboard?.show()
                }
                LaunchedEffect(Unit) {
                    // The IME can consume Back before the activity receives it.
                    var sawIme = false
                    snapshotFlow { currentImeVisible }.collect { visible ->
                        if (!visible && sawIme) cancel()
                        sawIme = visible
                    }
                }
            } else {
                Text(step.text, style = style, modifier = Modifier.weight(1f).clickable {
                    hadFocus = false
                    editing = true
                })
            }
        }
    }

    @Composable
    private fun Property(
        icon: Int, label: String, onClick: () -> Unit, iconTint: Color = InkColor,
        value: @Composable () -> Unit,
    ) {
        Row(
            Modifier.fillMaxWidth().height(46.dp).clip(RoundedCornerShape(12.dp)).background(CardColor).clickable(onClick = onClick)
                .padding(horizontal = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(icon), null, tint = iconTint, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(12.dp))
            Text(label, color = InkColor, fontSize = 14.sp, modifier = Modifier.weight(1f))
            value()
        }
    }

    @Composable
    private fun Chip(label: String, accent: Boolean = false, onClick: () -> Unit) {
        Text(
            label,
            color = if (accent) LavenderColor else InkColor,
            fontSize = 13.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.clip(CircleShape).background(MenuColor).clickable(onClick = onClick)
                .padding(horizontal = 12.dp, vertical = 7.dp),
        )
    }

    @Composable
    private fun DueChip(due: String, today: String, large: Boolean = false) {
        val label = dueLabel(due, today)
        val size = if (large) 12.sp else 10.sp
        if (label == null) {
            Text(dueText(due, today), color = InkColor, fontSize = if (large) 14.sp else 10.sp)
            return
        }
        val late = label != "today"
        Text(
            label,
            color = if (late) RedColor else GreenColor,
            fontSize = size,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.clip(RoundedCornerShape(6.dp))
                .background(if (late) Color(0x2EE5484D) else Color(0x2E3FB27F)).padding(horizontal = 6.dp, vertical = 1.dp),
        )
    }

    @Composable
    private fun SiblingRow(
        step: Step,
        current: Boolean,
        today: String,
        environments: List<Environment>,
        onSelect: () -> Unit,
        onCycle: () -> Unit,
    ) {
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(if (current) MenuColor else Color.Transparent)
                .clickable(onClick = onSelect).padding(horizontal = 8.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Image(
                painterResource(stepIcon(step.status)),
                "Step status: ${step.status}",
                Modifier.size(18.dp).clip(CircleShape).clickable(onClick = onCycle),
            )
            Spacer(Modifier.width(10.dp))
            Text(
                step.text,
                color = if (isOpen(step)) InkColor else MutedColor,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            environments.firstOrNull { it.id in step.environmentIds }?.let {
                Spacer(Modifier.width(6.dp))
                Icon(painterResource(envIcon(it.icon)), it.name, tint = it.iconTint(MutedColor), modifier = Modifier.size(13.dp))
            }
            val due = step.due
            if (due != null && isOpen(step) && dueLabel(due, today) != null) {
                Spacer(Modifier.width(6.dp))
                DueChip(due, today)
            }
        }
    }

    @Composable
    private fun AddStep(scroll: ScrollState, onAdd: (String) -> Unit) {
        var adding by remember { mutableStateOf(false) }
        var draft by remember { mutableStateOf("") }
        val focus = remember { FocusRequester() }
        var focused by remember { mutableStateOf(false) }
        if (!adding) {
            Text(
                "+ Add step",
                color = LavenderColor,
                fontWeight = FontWeight.Bold,
                fontSize = 14.sp,
                modifier = Modifier.clip(RoundedCornerShape(8.dp)).clickable { adding = true }.padding(8.dp),
            )
            return
        }
        BasicTextField(
            draft,
            { draft = it },
            Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(CardColor).padding(12.dp)
                .focusRequester(focus).onFocusChanged { focused = it.isFocused },
            textStyle = TextStyle(color = InkColor, fontSize = 14.sp),
            cursorBrush = SolidColor(LavenderColor),
            singleLine = true,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = {
                draft.trim().takeIf { it.isNotEmpty() }?.let(onAdd)
                draft = ""
                adding = false
            }),
        )
        LaunchedEffect(Unit) { focus.requestFocus() }
        LaunchedEffect(focused) {
            if (focused) {
                // Add step is the last item. Follow the bottom as the IME shrinks the viewport.
                snapshotFlow { scroll.maxValue }.collect { scroll.scrollTo(it) }
            }
        }
    }

    @Composable
    private fun Composer(taskKey: String, onSend: (String, (Boolean) -> Unit) -> Unit) {
        var draft by remember { mutableStateOf("") }
        Row(
            Modifier.fillMaxWidth().padding(12.dp).clip(RoundedCornerShape(24.dp)).background(CardColor).padding(start = 16.dp, end = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.weight(1f).padding(vertical = 14.dp)) {
                if (draft.isEmpty()) Text("Comment on $taskKey…", color = MutedColor, fontSize = 14.sp)
                BasicTextField(
                    draft,
                    { draft = it },
                    Modifier.fillMaxWidth(),
                    textStyle = TextStyle(color = InkColor, fontSize = 14.sp),
                    cursorBrush = SolidColor(LavenderColor),
                    maxLines = 4,
                )
            }
            Box(
                Modifier.size(36.dp).clip(CircleShape).background(LavenderColor).clickable(enabled = draft.isNotBlank()) {
                    val body = draft.trim()
                    draft = ""
                    onSend(body) { ok -> if (!ok) draft = body }
                },
                contentAlignment = Alignment.Center,
            ) {
                Icon(painterResource(R.drawable.ph_arrow_right), "Send comment", tint = PageColor, modifier = Modifier.size(18.dp))
            }
        }
    }

}

@Composable
internal fun TaskPickerDialog(
    title: String,
    base: String?,
    focusTasks: List<TaskOption> = emptyList(),
    excludedTask: String? = null,
    realm: String? = null,
    onDismiss: () -> Unit,
    onPick: (TaskOption) -> Unit,
) {
    var query by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<List<TaskOption>>(emptyList()) }
    LaunchedEffect(base, query, realm) {
        delay(250)
        val url = base ?: return@LaunchedEffect
        results = runCatching {
            json.decodeFromString<List<TaskOption>>(
                request(url, "GET", taskSearchPath(query, realm)),
            ).filter { it.key != excludedTask }
        }.getOrDefault(emptyList())
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            Column {
                OutlinedTextField(query, { query = it }, placeholder = { Text("Search tasks or LIFE-12") }, singleLine = true)
                Column(Modifier.padding(top = 8.dp).height(260.dp).verticalScroll(rememberScrollState())) {
                    val matchingFocus = focusTasks.filter {
                    "${it.key} ${it.name}".contains(query.trim(), ignoreCase = true)
                }
                (matchingFocus + results).distinctBy { it.key }.forEach { option ->
                        Column(Modifier.fillMaxWidth().clickable { onPick(option) }.padding(vertical = 8.dp)) {
                            Row {
                                Text(option.key, color = LavenderColor, fontWeight = FontWeight.Bold, fontSize = 13.sp)
                                Text(" ${option.name}", color = InkColor, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            if (option.breadcrumb.isNotEmpty()) {
                                Text(option.breadcrumb.joinToString(" › ") { it.name }, color = MutedColor, fontSize = 11.sp, maxLines = 1)
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onDismiss) { Text("Cancel") } },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun StepDateDialog(due: String?, onDismiss: () -> Unit, onSet: (String?) -> Unit) {
    val state = rememberDatePickerState(
        initialSelectedDateMillis = due?.let { LocalDate.parse(it).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli() },
    )
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                onClick = {
                    state.selectedDateMillis?.let {
                        onSet(Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate().toString())
                    }
                },
                enabled = state.selectedDateMillis != null,
            ) { Text("Set") }
        },
        dismissButton = {
            Row {
                TextButton({ onSet(null) }) { Text("Clear") }
                TextButton(onDismiss) { Text("Cancel") }
            }
        },
    ) { DatePicker(state) }
}
