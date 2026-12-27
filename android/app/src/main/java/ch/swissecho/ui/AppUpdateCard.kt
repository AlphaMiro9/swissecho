package ch.swissecho.ui

import android.content.Context
import android.content.Intent
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.withStateAtLeast
import ch.swissecho.AppUpdate
import ch.swissecho.AppUpdate.State
import ch.swissecho.R

/** Eine neue Version ist da: auf Knopfdruck hier einrichten, oder in dem Store, aus dem die App stammt. */
@Composable
fun AppUpdateCard(version: String, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val store = remember { AppUpdate.store(context) }
    LifecycleResumeEffect(store) {
        if (store == null) AppUpdate.resume(context)
        onPauseOrDispose {}
    }
    val state = AppUpdate.state
    // Das Fenster des Systems öffnet sich von selbst, sobald die App vorne ist.
    val owner = LocalLifecycleOwner.current
    if (state is State.Confirm && !state.asked) LaunchedEffect(state) {
        owner.lifecycle.withStateAtLeast(Lifecycle.State.RESUMED) {
            AppUpdate.asked(state)
            context.open(state.question)
        }
    }
    val colors = MaterialTheme.colorScheme
    Surface(modifier.fillMaxWidth(), MaterialTheme.shapes.extraLarge, colors.secondaryContainer, colors.onSecondaryContainer) {
        Row(Modifier.padding(horizontal = 20.dp, vertical = 18.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Icon(painterResource(R.drawable.ic_save), null)
            Column(Modifier.animateContentSize(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.new_version, version), style = MaterialTheme.typography.titleMedium)
                if (store != null) Button({ context.open(store) }) { Text(stringResource(R.string.app_update_store, "Zapstore")) }
                else Steps(state, context)
            }
        }
    }
}

@Composable
private fun Steps(state: State, context: Context) = when (state) {
    State.Idle -> Button({ AppUpdate.start(context) }) { Text(stringResource(R.string.app_update_go)) }
    State.NeedsPermission -> {
        Text(stringResource(R.string.app_update_permission))
        Button({ context.open(AppUpdate.permission(context)) }) { Text(stringResource(R.string.allow)) }
    }
    is State.Loading -> {
        Text(stringResource(R.string.app_update_loading))
        LinearProgressIndicator({ state.part }, Modifier.fillMaxWidth(), trackColor = MaterialTheme.colorScheme.surfaceContainerLow)
        TextButton(AppUpdate::cancel) { Text(stringResource(R.string.cancel)) }
    }
    State.Installing -> {
        Text(stringResource(R.string.app_update_installing))
        LinearProgressIndicator(Modifier.fillMaxWidth(), trackColor = MaterialTheme.colorScheme.surfaceContainerLow)
    }
    is State.Confirm -> Button({ context.open(state.question) }) { Text(stringResource(R.string.app_update_go)) }
    State.Failed -> {
        Text(stringResource(R.string.app_update_failed))
        Button({ AppUpdate.start(context) }) { Text(stringResource(R.string.retry)) }
    }
}

/** Ob sich etwas geöffnet hat. */
internal fun Context.open(intent: Intent): Boolean = runCatching { startActivity(intent) }.isSuccess
