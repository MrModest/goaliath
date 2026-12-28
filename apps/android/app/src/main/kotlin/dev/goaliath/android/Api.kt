package dev.goaliath.android

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.MutablePreferences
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
import java.net.URLEncoder
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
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

suspend fun clearQuickTask(context: Context, base: String, key: String) {
    context.settings.edit {
        if (it[QuickTaskServer] == base && it[QuickTaskKey] == key) {
            it.remove(QuickTaskKey)
            it.remove(QuickTaskServer)
        }
    }
}

@Serializable
internal data class RealmOption(val prefix: String, val name: String)

internal fun availableRealm(prefix: String?, realms: List<RealmOption>): String? =
    prefix?.takeIf { selected -> realms.any { it.prefix == selected } }

internal fun MutablePreferences.setWidgetRealm(prefix: String?) {
    if (prefix == null) remove(WidgetKeys.realm) else this[WidgetKeys.realm] = prefix
}

/** Per widget instance, in Glance's own state store. */
object WidgetKeys {
    val baseUrl = stringPreferencesKey("base_url")
    val env = stringPreferencesKey("env_id")
    val realm = stringPreferencesKey("realm")
    val realms = stringPreferencesKey("realms")
    val realmUnavailable = booleanPreferencesKey("realm_unavailable")
    val focus = stringPreferencesKey("realm_focus")
    val environments = stringPreferencesKey("environments")
    val updatedAt = longPreferencesKey("updated_at")
    val offline = booleanPreferencesKey("offline")
    val localNetworkPermissionMissing = booleanPreferencesKey("local_network_permission_missing")
}

class ApiException(
    message: String,
    val status: Int? = null,
    private val error: String? = null,
) : Exception(message) {
    fun unresolvedKey(key: String): Boolean = when (status) {
        400 -> error?.let {
            it.startsWith("Invalid key '$key': ") || it.startsWith("Invalid key '$key'; ")
        } == true
        404 -> error == "${key.uppercase()} not found"
        else -> false
    }

    fun missingRealm(prefix: String): Boolean = status == 404 && error == "realm $prefix not found"
}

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
            if (code >= 400) {
                val error = runCatching { json.parseToJsonElement(text).jsonObject["error"]?.jsonPrimitive?.content }.getOrNull()
                throw ApiException("HTTP $code ${text.take(200)}", code, error)
            }
            text
        } finally {
            connection.disconnect()
        }
    }

private fun queryPath(path: String, vararg filters: Pair<String, String?>): String {
    val query = filters.mapNotNull { (name, value) ->
        value?.let { "$name=${URLEncoder.encode(it, "UTF-8")}" }
    }.joinToString("&")
    return if (query.isEmpty()) path else "$path?$query"
}

fun focusPath(env: String?, realm: String? = null) =
    queryPath("/api/focus", "env" to env, "realm" to realm)

internal fun taskSearchPath(query: String, realm: String?) =
    queryPath("/api/tasks/search", "q" to query, "realm" to realm)

internal fun newTaskBody(name: String, realm: String, due: String?, pinned: Boolean) = buildJsonObject {
    put("kind", "task")
    put("name", name.trim())
    put("realm", realm)
    due?.let { put("deadline", it) }
    put("pinned", pinned)
}

internal suspend fun invalidateFocus(context: Context) {
    GlanceAppWidgetManager(context).getGlanceIds(FocusWidget::class.java).forEach { id ->
        updateAppWidgetState(context, id) { it.remove(WidgetKeys.focus) }
        FocusWidget().update(context, id)
    }
    scheduleRefresh(context, now = true)
}

/** Fetches Focus for one widget instance and stores it; keeps the last data and marks it offline on failure. */
suspend fun refresh(context: Context, id: GlanceId) {
    val base = loadBaseUrl(context)
    val state = getAppWidgetState(context, PreferencesGlanceStateDefinition, id)
    try {
        if (base == null) throw ApiException("No server URL")
        val storedRealm = state[WidgetKeys.realm]
        val realms = request(base, "GET", "/api/realms")
        val realm = availableRealm(storedRealm, json.decodeFromString<List<RealmOption>>(realms))
        val focus = request(base, "GET", focusPath(state[WidgetKeys.env], realm))
        parseFocus(focus)
        val environments = request(base, "GET", "/api/environments")
        updateAppWidgetState(context, id) {
            if (it[WidgetKeys.realm] != storedRealm || it[WidgetKeys.env] != state[WidgetKeys.env]) {
                return@updateAppWidgetState
            }
            it[WidgetKeys.baseUrl] = base
            it[WidgetKeys.realms] = realms
            it.setWidgetRealm(realm)
            if (storedRealm != null && realm == null) it[WidgetKeys.realmUnavailable] = true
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
        // A Focus cached by an older version may not parse; the refresh after the action replaces it.
        val focus = decodeWidgetCache<Focus>(prefs[WidgetKeys.focus]) ?: return@updateAppWidgetState
        prefs[WidgetKeys.focus] = json.encodeToString(Focus.serializer(), change(focus))
    }
    FocusWidget().update(context, id)
}
