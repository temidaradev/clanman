package dev.clanman.android.ui.screens.akort

import androidx.compose.runtime.Composable
import dev.clanman.android.data.repo.ClanmanRepository

/**
 * Akort tab: hosts the full Akort interface compiled from the `third_party/akort` submodule
 * (`:akort-ui`), wired to this computer's akortd through clanmand's REST bridge.
 */
@Composable
fun AkortScreen(repo: ClanmanRepository) {
    AkortInterfaceScreen(repo)
}
