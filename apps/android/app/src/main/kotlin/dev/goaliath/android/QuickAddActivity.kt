package dev.goaliath.android

import android.content.Intent
import android.appwidget.AppWidgetManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.state.getAppWidgetState
import androidx.glance.state.PreferencesGlanceStateDefinition
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray

internal fun quickAddRealm(widgetRealm: String?, chosenRealm: String?, realms: List<RealmOption>): String? =
    widgetRealm ?: availableRealm(chosenRealm, realms)

internal fun List<RealmOption>.afterCreateFailure(prefix: String, error: ApiException): List<RealmOption> =
    if (error.missingRealm(prefix)) filterNot { it.prefix == prefix } else this

class QuickAddActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val widgetId = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        setContent { GoaliathTheme { QuickAdd(widgetId) } }
    }

    @Composable
    private fun QuickAdd(widgetId: Int) {
        val scope = rememberCoroutineScope()
        val focus = remember { FocusRequester() }
        val keyboard = LocalSoftwareKeyboardController.current
        var name by rememberSaveable { mutableStateOf("") }
        var base by remember { mutableStateOf<String?>(null) }
        var topLevel by rememberSaveable { mutableStateOf(false) }
        var realm by remember { mutableStateOf<String?>(null) }
        var chosenRealm by rememberSaveable { mutableStateOf<String?>(null) }
        var realms by remember { mutableStateOf(emptyList<RealmOption>()) }
        var task by remember { mutableStateOf<TaskOption?>(null) }
        var focusTasks by remember { mutableStateOf(emptyList<TaskOption>()) }
        var environments by remember { mutableStateOf(emptyList<Environment>()) }
        var selectedEnvironments by remember { mutableStateOf(emptyList<String>()) }
        var due by rememberSaveable { mutableStateOf<String?>(null) }
        var pinned by rememberSaveable { mutableStateOf(false) }
        var dialog by remember { mutableStateOf<String?>(null) }
        var error by remember { mutableStateOf<String?>(null) }
        var sending by remember { mutableStateOf(false) }
        var loaded by remember { mutableStateOf(false) }

        LaunchedEffect(Unit) {
            try {
                val url = loadBaseUrl(this@QuickAddActivity) ?: throw ApiException("Set the server URL in Goaliath.")
                base = url
                val id = runCatching { GlanceAppWidgetManager(this@QuickAddActivity).getGlanceIdBy(widgetId) }.getOrNull()
                val prefs = id?.let { getAppWidgetState(this@QuickAddActivity, PreferencesGlanceStateDefinition, it) }
                val matchingPrefs = prefs?.takeIf { it[WidgetKeys.baseUrl] == url }
                realms = json.decodeFromString(request(url, "GET", "/api/realms"))
                val storedRealm = matchingPrefs?.get(WidgetKeys.realm)
                realm = availableRealm(storedRealm, realms)
                if (storedRealm != null && realm == null) {
                    scheduleRefresh(this@QuickAddActivity, now = true)
                    error = "The widget’s realm is unavailable. Showing all realms."
                }
                val current = parseFocus(request(url, "GET", focusPath(matchingPrefs?.get(WidgetKeys.env), realm)))
                focusTasks = (current.due + current.pinned)
                    .filter { it.steps.isNotEmpty() }
                    .map { TaskOption(it.task.key, it.task.name) }
                    .distinctBy { it.key }
                val lastKey = loadQuickTask(this@QuickAddActivity, url)
                val lastTask = focusTasks.firstOrNull { it.key == lastKey } ?: lastKey?.takeIf { realm == null || it.substringBefore('-') == realm }?.let {
                    try {
                        val detail = json.decodeFromString<TaskDetail>(request(url, "GET", "/api/tickets/$it"))
                        TaskOption(detail.key, detail.name, detail.breadcrumb)
                    } catch (e: ApiException) {
                        if (!e.unresolvedKey(it)) throw e
                        clearQuickTask(this@QuickAddActivity, url, it)
                        invalidateFocus(this@QuickAddActivity)
                        null
                    }
                }
                task = lastTask ?: focusTasks.firstOrNull()
                environments = cachedOrFetch(matchingPrefs?.get(WidgetKeys.environments)) {
                    request(url, "GET", "/api/environments")
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = if (isLocalNetworkPermissionMissing()) LocalNetworkHint else e.message ?: e.javaClass.simpleName
            } finally {
                loaded = true
            }
        }

        LaunchedEffect(dialog) {
            if (dialog == null) {
                focus.requestFocus()
                keyboard?.show()
            }
        }

        val createRealm = quickAddRealm(realm, chosenRealm, realms)
        val canSend = loaded && !sending && name.isNotBlank() && base != null &&
            (if (topLevel) createRealm != null else task != null)
        fun submit() {
            if (!canSend || sending) return
            val url = base ?: return
            val parent = task
            val creatingTask = topLevel
            val body = buildJsonObject {
                put("text", name.trim())
                due?.let { put("due", it) }
                put("pinned", pinned)
                putJsonArray("environment_ids") { selectedEnvironments.forEach { add(it) } }
            }
            sending = true
            error = null
            scope.launch {
                try {
                    if (creatingTask) {
                        val prefix = createRealm ?: return@launch
                        request(url, "POST", "/api/tickets", newTaskBody(name, prefix, due, pinned).toString())
                    } else {
                        val key = parent?.key ?: return@launch
                        request(url, "POST", "/api/tickets/$key/steps", body.toString())
                        saveQuickTask(this@QuickAddActivity, url, key)
                    }
                    name = ""
                    scheduleRefresh(this@QuickAddActivity, now = true)
                    focus.requestFocus()
                    keyboard?.show()
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    if (!creatingTask && parent != null && e is ApiException && e.unresolvedKey(parent.key)) {
                        clearQuickTask(this@QuickAddActivity, url, parent.key)
                        focusTasks = focusTasks.filter { it.key != parent.key }
                        task = null
                        invalidateFocus(this@QuickAddActivity)
                    }
                    error = if (isLocalNetworkPermissionMissing()) LocalNetworkHint else e.message ?: e.javaClass.simpleName
                    if (creatingTask && createRealm != null && e is ApiException && e.missingRealm(createRealm)) {
                        realms = realms.afterCreateFailure(createRealm, e)
                        realm = availableRealm(realm, realms)
                        chosenRealm = null
                        error = "That realm is unavailable. Choose a realm to create the task."
                        scheduleRefresh(this@QuickAddActivity, now = true)
                        try {
                            realms = json.decodeFromString(request(url, "GET", "/api/realms"))
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (_: Exception) {
                            // Keep the last known alternatives if the list cannot be refreshed.
                        }
                    }
                } finally {
                    sending = false
                }
            }
        }

        BackHandler(enabled = dialog == null) { finish() }
        Sheet(onClose = ::finish) {
            Row {
                TextButton(onClick = { topLevel = false }, enabled = topLevel && !sending) { Text("New step") }
                TextButton(onClick = { topLevel = true }, enabled = !topLevel && !sending) { Text("New task") }
            }
            TextField(
                value = name,
                onValueChange = { name = it },
                modifier = Modifier.fillMaxWidth().focusRequester(focus),
                placeholder = { Text(if (topLevel) "Task name" else "Step name") },
                singleLine = true,
                readOnly = sending,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = { submit() }),
                colors = TextFieldDefaults.colors(
                    focusedContainerColor = Color.Transparent,
                    unfocusedContainerColor = Color.Transparent,
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                ),
            )
            error?.let {
                Text(it, color = RedColor, fontSize = 13.sp, modifier = Modifier.padding(bottom = 8.dp))
                if (it == LocalNetworkHint) {
                    TextButton(onClick = { startActivity(Intent(this@QuickAddActivity, SettingsActivity::class.java)) }) {
                        Text("Open Goaliath settings")
                    }
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    Modifier.weight(1f).horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val parent = task
                    if (topLevel) {
                        TextButton(onClick = { dialog = "realm" }, enabled = loaded && !sending && realm == null) {
                            Text(createRealm ?: "Choose realm")
                        }
                    } else {
                        Box(
                            Modifier.clip(RoundedCornerShape(10.dp)).background(MenuColor)
                                .clickable(enabled = loaded && !sending) { dialog = "task" }
                                .padding(horizontal = 10.dp, vertical = 10.dp),
                        ) {
                            Text(
                                parent?.let { "${it.key} ${it.name.take(20)}${if (it.name.length > 20) "…" else ""}" } ?: "Choose task",
                                color = InkColor,
                                fontSize = 13.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        QuickChip(R.drawable.ph_map_pin, "Environments", selectedEnvironments.isNotEmpty(), !sending) {
                            dialog = "env"
                        }
                    }
                    val dateLabel = if (topLevel) "Deadline" else "Due date"
                    QuickChip(R.drawable.ph_calendar_blank, due?.let { "$dateLabel $it" } ?: dateLabel, due != null, !sending) {
                        dialog = "due"
                    }
                    val pinTarget = if (topLevel) "Board" else "Focus"
                    QuickChip(R.drawable.ph_push_pin, if (pinned) "Unpin from $pinTarget" else "Pin to $pinTarget", pinned, !sending) {
                        pinned = !pinned
                    }
                }
                Box(
                    Modifier.size(44.dp).clip(CircleShape).background(if (canSend) LavenderColor else MenuColor)
                        .clickable(enabled = canSend, onClick = ::submit),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(painterResource(R.drawable.ph_arrow_right), if (topLevel) "Send task" else "Send step", tint = if (canSend) PageColor else MutedColor)
                }
            }
        }

        when (dialog) {
            "realm" -> AlertDialog(
                onDismissRequest = { dialog = null },
                title = { Text("Choose realm") },
                text = {
                    Column(Modifier.verticalScroll(rememberScrollState())) {
                        realms.forEach { option ->
                            PickerRow("${option.prefix} · ${option.name}", null, createRealm == option.prefix) {
                                chosenRealm = option.prefix
                                dialog = null
                            }
                        }
                    }
                },
                confirmButton = { TextButton({ dialog = null }) { Text("Cancel") } },
            )
            "task" -> TaskPickerDialog("Choose task", base, focusTasks, realm = realm, onDismiss = { dialog = null }) {
                task = it
                dialog = null
            }
            "due" -> StepDateDialog(due, onDismiss = { dialog = null }) {
                due = it
                dialog = null
            }
            "env" -> AlertDialog(
                onDismissRequest = { dialog = null },
                title = { Text("Environments") },
                text = {
                    Column(Modifier.verticalScroll(rememberScrollState())) {
                        environments.forEach { env ->
                            val checked = env.id in selectedEnvironments
                            PickerRow(env.name, envIcon(env.icon), checked, env.iconTint(MutedColor), multiSelect = true) {
                                selectedEnvironments = if (checked) selectedEnvironments - env.id else selectedEnvironments + env.id
                            }
                        }
                    }
                },
                confirmButton = { TextButton({ dialog = null }) { Text("Done") } },
            )
        }
    }
}

@Composable
private fun QuickChip(icon: Int, label: String, selected: Boolean, enabled: Boolean, onClick: () -> Unit) {
    Box(
        Modifier.size(40.dp).clip(CircleShape).background(if (selected) LavenderColor else MenuColor)
            .clickable(enabled = enabled, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(painterResource(icon), label, tint = if (selected) PageColor else InkColor, modifier = Modifier.size(19.dp))
    }
}
