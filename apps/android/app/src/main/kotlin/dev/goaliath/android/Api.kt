package dev.goaliath.android

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import androidx.glance.GlanceId
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.state.getAppWidgetState
import androidx.glance.appwidget.state.updateAppWidgetState
import androidx.glance.state.PreferencesGlanceStateDefinition
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext

internal fun Context.isLocalNetworkPermissionMissing(): Boolean =
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.CINNAMON_BUN &&
        checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED

internal const val LocalNetworkHint = "A server on your local network needs the Nearby devices permission for local network access."

private val Context.settings by preferencesDataStore("settings")
private val BaseUrlKey = stringPreferencesKey("base_url")

suspend fun loadBaseUrl(context: Context): String? = context.settings.data.first()[BaseUrlKey]

suspend fun saveBaseUrl(context: Context, url: String) {
    context.settings.edit { it[BaseUrlKey] = url }
}

// New names: DataStore throws when a key is read as another type, so the old Long keys
// ("quick_task_id", "env") are left unread.
private val QuickTaskKey = stringPreferencesKey("quick_task_key")
private val QuickTaskServer = stringPreferencesKey("quick_task_server")

suspend fun loadQuickTask(context: Context, base: String): String? {
    val prefs = context.settings.data.first()
    return prefs[QuickTaskKey].takeIf { prefs[QuickTaskServer] == base }
}

suspend fun saveQuickTask(context: Context, base: String, taskKey: String) {
    context.settings.edit {
        it[QuickTaskKey] = taskKey
        it[QuickTaskServer] = base
    }
}

/** Per widget instance, in Glance's own state store. */
object WidgetKeys {
    val baseUrl = stringPreferencesKey("base_url")
    val env = stringPreferencesKey("env_id")
    val focus = stringPreferencesKey("focus")
    val environments = stringPreferencesKey("environments")
    val updatedAt = longPreferencesKey("updated_at")
    val offline = booleanPreferencesKey("offline")
    val localNetworkPermissionMissing = booleanPreferencesKey("local_network_permission_missing")
}

class ApiException(message: String) : Exception(message)

/** Plain HttpURLConnection: the server has no auth and the widget makes a handful of calls. */
suspend fun request(base: String, method: String, path: String, body: String? = null): String =
    withContext(Dispatchers.IO) {
        val connection = URL(base + path).openConnection() as HttpURLConnection
        try {
            // ponytail: short timeouts so a widget tap (action + refresh) fits the broadcast time limit.
            connection.connectTimeout = 4000
            connection.readTimeout = 4000
            connection.requestMethod = method
            connection.setRequestProperty("Accept", "application/json")
            if (body != null) {
                connection.doOutput = true
                connection.setRequestProperty("Content-Type", "application/json")
                connection.outputStream.use { it.write(body.toByteArray()) }
            }
            val code = connection.responseCode
            val stream = if (code < 400) connection.inputStream else connection.errorStream
            val text = stream?.bufferedReader()?.use { it.readText() }.orEmpty()
            if (code >= 400) throw ApiException("HTTP $code ${text.take(200)}")
            text
        } finally {
            connection.disconnect()
        }
    }

fun focusPath(env: String?) = if (env == null) "/api/focus" else "/api/focus?env=$env"

/** Fetches Focus for one widget instance and stores it; keeps the last data and marks it offline on failure. */
suspend fun refresh(context: Context, id: GlanceId) {
    val base = loadBaseUrl(context)
    val state = getAppWidgetState(context, PreferencesGlanceStateDefinition, id)
    try {
        if (base == null) throw ApiException("No server URL")
        val focus = request(base, "GET", focusPath(state[WidgetKeys.env]))
        parseFocus(focus)
        val environments = request(base, "GET", "/api/environments")
        updateAppWidgetState(context, id) {
            it[WidgetKeys.baseUrl] = base
            it[WidgetKeys.focus] = focus
            it[WidgetKeys.environments] = environments
            it[WidgetKeys.updatedAt] = System.currentTimeMillis()
            it[WidgetKeys.offline] = false
            it.remove(WidgetKeys.localNetworkPermissionMissing)
        }
    } catch (e: Exception) {
        updateAppWidgetState(context, id) {
            if (base != null) it[WidgetKeys.baseUrl] = base else it.remove(WidgetKeys.baseUrl)
            it[WidgetKeys.offline] = true
            it[WidgetKeys.localNetworkPermissionMissing] = context.isLocalNetworkPermissionMissing()
        }
    }
    FocusWidget().update(context, id)
}

suspend fun refreshAll(context: Context) {
    GlanceAppWidgetManager(context).getGlanceIds(FocusWidget::class.java).forEach { refresh(context, it) }
}

/** Applies [change] to the stored Focus and redraws, before the server call confirms it. */
suspend fun optimistic(context: Context, id: GlanceId, change: (Focus) -> Focus) {
    updateAppWidgetState(context, id) { prefs ->
        val text = prefs[WidgetKeys.focus] ?: return@updateAppWidgetState
        // A Focus cached by an older version may not parse; the refresh after the action replaces it.
        val focus = runCatching { parseFocus(text) }.getOrNull() ?: return@updateAppWidgetState
        prefs[WidgetKeys.focus] = json.encodeToString(Focus.serializer(), change(focus))
    }
    FocusWidget().update(context, id)
}
