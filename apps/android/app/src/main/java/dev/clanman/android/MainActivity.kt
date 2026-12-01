package dev.clanman.android

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.core.content.IntentCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import dev.clanman.android.ui.ClanmanRoot
import dev.clanman.android.ui.theme.ClanmanTheme
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        // Every Clanman theme is dark: light status / nav bar icons on a transparent bar.
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        super.onCreate(savedInstanceState)
        val app = application as ClanmanApp
        val repo = app.repository
        if (savedInstanceState == null) acceptShare(intent)
        setContent {
            val settings by repo.settings.collectAsState()
            ClanmanTheme(settings.theme) {
                ClanmanRoot(repo, app.updater)
            }
        }
        // The system's "Install update?" confirmation, launched while Clanman is in front.
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.RESUMED) {
                app.updater.confirm.collect { confirm ->
                    if (confirm != null) {
                        app.updater.confirmLaunched()
                        try {
                            startActivity(confirm)
                        } catch (_: ActivityNotFoundException) {
                            app.updater.onInstallStatus(android.content.pm.PackageInstaller.STATUS_FAILURE, "no installer found", null)
                        }
                    }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        // Back from "Install unknown apps": continue a pending update.
        (application as ClanmanApp).updater.onResume()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        acceptShare(intent)
    }

    /** Images shared into the app wait in the repository until a chat picks them up. */
    private fun acceptShare(intent: Intent?) {
        val uris = when (intent?.action) {
            Intent.ACTION_SEND -> listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
            Intent.ACTION_SEND_MULTIPLE ->
                IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
            else -> emptyList()
        }
        if (uris.isEmpty()) return
        val repo = (application as ClanmanApp).repository
        repo.shareInbox.value = (repo.shareInbox.value + uris).distinct()
    }
}
