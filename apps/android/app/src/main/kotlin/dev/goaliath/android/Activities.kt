package dev.goaliath.android

import android.Manifest
import android.content.Intent
import android.provider.Settings as SystemSettings
import android.appwidget.AppWidgetManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.net.toUri
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.ui.semantics.Role
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.state.getAppWidgetState
import androidx.glance.appwidget.state.updateAppWidgetState
import androidx.glance.state.PreferencesGlanceStateDefinition
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

// Palette from docs/DEVELOPMENT.md.
val PageColor = Color(0xFF1F1F21)
val SunkenColor = Color(0xFF18191A)
val CardColor = Color(0xFF242528)
val MenuColor = Color(0xFF2B2C2F)
val InkColor = Color(0xFFE6E6E8)
val MutedColor = Color(0xFF9A9BA1)
val LavenderColor = Color(0xFFAFA0DE)
val RedColor = Color(0xFFFF8A8E)
val GreenColor = Color(0xFF6FD8A6)

@Composable
fun GoaliathTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = darkColorScheme(
            primary = LavenderColor,
            onPrimary = PageColor,
            background = PageColor,
            surface = PageColor,
            surfaceContainerHigh = MenuColor,
            onSurface = InkColor,
            onSurfaceVariant = MutedColor,
            error = RedColor,
        ),
        content = content,
    )
}

/** Launcher screen: the server URL, checked with a real request before it is saved. */
class SettingsActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent { GoaliathTheme { Settings() } }
    }

    @Composable
    private fun Settings() {
        val scope = rememberCoroutineScope()
        var url by rememberSaveable { mutableStateOf("") }
        var result by remember { mutableStateOf<Pair<Boolean, String>?>(null) }
        var busy by remember { mutableStateOf(false) }
        var showPermissionHint by remember { mutableStateOf(false) }
        var pendingBase by rememberSaveable { mutableStateOf<String?>(null) }
        LaunchedEffect(Unit) {
            if (url.isEmpty()) url = loadBaseUrl(this@SettingsActivity).orEmpty()
        }

        fun testAndSave(base: String) {
            busy = true
            scope.launch {
                result = try {
                    val focus = parseFocus(request(base, "GET", "/api/focus"))
                    saveBaseUrl(this@SettingsActivity, base)
                    url = base
                    scheduleRefresh(this@SettingsActivity, now = true)
                    true to "Connected. Saved. Focus has ${openCount(focus.due) + openCount(focus.pinned)} open steps today."
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    showPermissionHint = isLocalNetworkPermissionMissing()
                    false to "Could not reach Goaliath at $base: ${e.message ?: e.javaClass.simpleName}"
                }
                busy = false
            }
        }

        val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
            val base = pendingBase
            pendingBase = null
            if (base != null) testAndSave(base)
        }

        Column(
            Modifier.fillMaxSize().background(PageColor).safeDrawingPadding().padding(20.dp).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text("Goaliath", color = InkColor, fontSize = 24.sp)
            Text(
                "Enter the address of your Goaliath server. The widget reads Focus from it and sends your changes back.",
                color = MutedColor,
            )
            OutlinedTextField(
                value = url,
                onValueChange = {
                    url = it
                    result = null
                    showPermissionHint = false
                },
                enabled = !busy && pendingBase == null,
                label = { Text("Server URL") },
                placeholder = { Text("http://your-server:3000") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                modifier = Modifier.fillMaxWidth(),
            )
            Button(
                enabled = !busy && pendingBase == null,
                onClick = {
                    val base = normalizeBaseUrl(url)
                    if (base == null) {
                        result = false to "Enter a full address such as http://your-server:3000."
                        return@Button
                    }
                    busy = true
                    showPermissionHint = false
                    if (isLocalNetworkPermissionMissing()) {
                        pendingBase = base
                        permission.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
                    } else {
                        testAndSave(base)
                    }
                },
            ) { Text(if (busy) "Testing…" else "Test and save") }
            result?.let { (ok, message) -> Text(message, color = if (ok) GreenColor else RedColor) }
            if (showPermissionHint) {
                Text(LocalNetworkHint, color = RedColor)
                Button(onClick = {
                    startActivity(Intent(SystemSettings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:$packageName".toUri()))
                }) { Text("Open app settings") }
            }
            Text(
                "Then add the Goaliath Focus widget from your home screen's widget list.",
                color = MutedColor,
                fontSize = 13.sp,
            )
        }
    }
}

/** Sheet for choosing the filters of one widget instance. */
class EnvironmentActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val appWidgetId = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        setContent { GoaliathTheme { Picker(appWidgetId) } }
    }

    @Composable
    private fun Picker(appWidgetId: Int) {
        val scope = rememberCoroutineScope()
        var environments by remember { mutableStateOf<List<Environment>>(emptyList()) }
        var selected by remember { mutableStateOf<String?>(null) }
        var realm by remember { mutableStateOf<String?>(null) }
        var realms by remember { mutableStateOf(emptyList<RealmOption>()) }
        var realmUnavailable by remember { mutableStateOf(false) }
        LaunchedEffect(Unit) {
            val id = runCatching { GlanceAppWidgetManager(this@EnvironmentActivity).getGlanceIdBy(appWidgetId) }.getOrNull()
                ?: return@LaunchedEffect finish()
            val state = getAppWidgetState(this@EnvironmentActivity, PreferencesGlanceStateDefinition, id)
            selected = state[WidgetKeys.env]
            realm = state[WidgetKeys.realm]
            realmUnavailable = state[WidgetKeys.realmUnavailable] == true
            realms = decodeWidgetCache<List<RealmOption>>(state[WidgetKeys.realms]).orEmpty()
            environments = decodeWidgetCache<List<Environment>>(state[WidgetKeys.environments]).orEmpty()
        }

        fun choose(env: String?, prefix: String?) = scope.launch {
            val id = GlanceAppWidgetManager(this@EnvironmentActivity).getGlanceIdBy(appWidgetId)
            updateAppWidgetState(this@EnvironmentActivity, id) {
                if (env == null) it.remove(WidgetKeys.env) else it[WidgetKeys.env] = env
                it.setWidgetRealm(prefix)
                it.remove(WidgetKeys.realmUnavailable)
                it.remove(WidgetKeys.focus)
            }
            FocusWidget().update(applicationContext, id)
            scheduleRefresh(applicationContext, now = true)
            finish()
        }

        Sheet(onClose = ::finish) {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Text(
                    "SHOW STEPS FOR",
                    color = MutedColor,
                    fontSize = 11.sp,
                    modifier = Modifier.padding(start = 4.dp, bottom = 8.dp),
                )
                PickerRow("Anywhere", null, selected == null) { choose(null, realm) }
                environments.forEach { env ->
                    PickerRow(env.name, envIcon(env.icon), selected == env.id, env.iconTint(MutedColor)) { choose(env.id, realm) }
                }
                Text("REALM", color = MutedColor, fontSize = 11.sp, modifier = Modifier.padding(4.dp))
                if (realmUnavailable) Text("The previous realm is unavailable. Showing all realms.", color = MutedColor)
                PickerRow("All realms", null, realm == null) { choose(selected, null) }
                realms.forEach { option ->
                    PickerRow("${option.prefix} · ${option.name}", null, realm == option.prefix) {
                        choose(selected, option.prefix)
                    }
                }
            }
        }
    }
}

@Composable
fun PickerRow(
    label: String,
    icon: Int?,
    checked: Boolean,
    iconTint: Color = MutedColor,
    multiSelect: Boolean = false,
    onClick: () -> Unit,
) {
    val interaction = if (multiSelect) {
        Modifier.toggleable(checked, role = Role.Checkbox, onValueChange = { onClick() })
    } else {
        Modifier.clickable(onClick = onClick)
    }
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(if (checked) MenuColor else Color.Transparent)
            .then(interaction).padding(horizontal = 12.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) {
            Icon(painterResource(icon), null, tint = iconTint, modifier = Modifier.size(16.dp))
            Box(Modifier.size(10.dp))
        }
        Text(label, color = InkColor, modifier = Modifier.weight(1f))
        if (multiSelect) Checkbox(checked, onCheckedChange = null)
        else if (checked) Text("✓", color = LavenderColor)
    }
}

/** A bottom sheet over the home screen; tapping the dimmed area above closes it. */
@Composable
fun Sheet(onClose: () -> Unit, content: @Composable () -> Unit) {
    Box(
        Modifier.fillMaxSize().background(Color(0x99000000))
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClick = onClose),
        contentAlignment = Alignment.BottomCenter,
    ) {
        Column(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp)).background(PageColor)
                .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {}
                .navigationBarsPadding().imePadding().padding(16.dp),
        ) { content() }
    }
}
