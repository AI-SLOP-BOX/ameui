package ui.ame

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent

/**
 * Reference Android AppWidget home-screen widget bridge for AmeUI (#2614).
 *
 * Backs key-value snapshot operations with a dedicated `SharedPreferences`
 * and triggers `AppWidgetManager.ACTION_APPWIDGET_UPDATE` on `reload`.
 * Register this bridge with `register_host_home_widget_bridge` in the host app.
 */
class AmeHomeWidgetBridge(
    context: Context,
    private val widgetClass: Class<*>? = null,
) {
    private val appContext = context.applicationContext
    private val prefs = appContext.getSharedPreferences("ame_home_widget", Context.MODE_PRIVATE)

    fun setValue(key: String, value: String): Boolean {
        if (key.isBlank() || key.length > 128 || value.toByteArray().size > 64 * 1024) return false
        prefs.edit().putString("widget.$key", value).apply()
        return true
    }

    fun getValue(key: String): String? = prefs.getString("widget.$key", null)

    fun removeValue(key: String) {
        prefs.edit().remove("widget.$key").apply()
    }

    fun reload() {
        val manager = AppWidgetManager.getInstance(appContext)
        val providers = if (widgetClass != null) {
            listOf(ComponentName(appContext, widgetClass))
        } else {
            manager.installedProviders
                .map { it.provider }
                .filter { it.packageName == appContext.packageName }
        }
        for (provider in providers) {
            val ids = manager.getAppWidgetIds(provider)
            if (ids.isEmpty()) continue
            val intent = Intent(AppWidgetManager.ACTION_APPWIDGET_UPDATE).apply {
                component = provider
                putExtra(AppWidgetManager.EXTRA_APPWIDGET_IDS, ids)
            }
            appContext.sendBroadcast(intent)
        }
    }
}
