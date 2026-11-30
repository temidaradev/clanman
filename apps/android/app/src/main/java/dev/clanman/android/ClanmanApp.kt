package dev.clanman.android

import android.app.Application
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import dev.clanman.android.data.repo.ClanmanRepository
import dev.clanman.android.data.repo.SettingsStore
import dev.clanman.android.data.repo.TokenVault

class ClanmanApp : Application() {
    lateinit var repository: ClanmanRepository
        private set

    override fun onCreate() {
        super.onCreate()
        repository = ClanmanRepository(SettingsStore(this), TokenVault(this))
        // Poll sessions only while the app is visible.
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) = repository.setForeground(true)
            override fun onStop(owner: LifecycleOwner) = repository.setForeground(false)
        })
    }
}
