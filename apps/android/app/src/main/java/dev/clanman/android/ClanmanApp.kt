package dev.clanman.android

import android.app.Application
import android.net.ConnectivityManager
import android.net.Network
import android.os.Handler
import android.os.Looper
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.repo.SettingsStore
import dev.clanman.android.data.repo.TokenVault
import dev.clanman.android.data.update.AppUpdater
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

class ClanmanApp : Application() {
    lateinit var repository: ClanmanRepository
        private set
    lateinit var updater: AppUpdater
        private set

    override fun onCreate() {
        super.onCreate()
        val store = SettingsStore(this)
        repository = ClanmanRepository(store, TokenVault(this))
        updater = AppUpdater(this, store, CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate), BuildConfig.VERSION_NAME)
        // Poll sessions only while the app is visible.
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) = repository.setForeground(true)
            override fun onStop(owner: LifecycleOwner) = repository.setForeground(false)
        })
        // Re-pick Clanman Connect routes when the phone changes network (home Wi-Fi ↔ mobile data).
        getSystemService(ConnectivityManager::class.java)?.registerDefaultNetworkCallback(
            object : ConnectivityManager.NetworkCallback() {
                private var last: Network? = null
                override fun onAvailable(network: Network) {
                    val changed = last != null && last != network
                    last = network
                    if (changed) main.post { repository.onNetworkChanged() }
                }
            },
        )
        // In the background, at most every 6 h; never blocks startup.
        updater.checkOnLaunch()
    }

    private val main by lazy { Handler(Looper.getMainLooper()) }
}
