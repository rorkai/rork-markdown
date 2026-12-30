package com.example.markdown.demo

import android.content.Intent
import android.view.Choreographer
import android.view.View
import android.view.ViewGroup
import androidx.activity.compose.setContent
import androidx.compose.ui.platform.AndroidUriHandler
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.UriHandler
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownView
import java.util.concurrent.CountDownLatch
import kotlin.test.Test
import kotlin.test.assertTrue

/** Runs the composable with the newest version of Compose, while its own tests use the oldest. */
internal class ComposeActivityTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    @Test
    fun theListShowsATextAndComposeHasItsUsualHandlerOfLinks() {
        val intent =
            Intent(instrumentation.targetContext, ComposeActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val activity = instrumentation.startActivitySync(intent) as ComposeActivity
        val window = activity.window.decorView
        waitUntil("The list shows no text.") { window.hasText() }

        var handler: UriHandler? = null
        instrumentation.runOnMainSync {
            activity.setContent { handler = LocalUriHandler.current }
        }
        waitUntil("Compose has no handler.") { handler != null }
        assertTrue(handler is AndroidUriHandler, "The composable takes $handler for that of an app.")
        instrumentation.runOnMainSync(activity::finish)
    }

    private fun View.hasText(): Boolean =
        when (this) {
            is MarkdownView -> document != null && height > 0
            is ViewGroup -> (0 until childCount).any { getChildAt(it).hasText() }
            else -> false
        }

    /** Returns once a condition holds after a frame, and fails if it does not after many frames. */
    private fun waitUntil(failure: String, condition: () -> Boolean) {
        repeat(MOST_FRAMES) {
            val frame = CountDownLatch(1)
            var isMet = false
            instrumentation.runOnMainSync {
                Choreographer.getInstance().postFrameCallback {
                    isMet = condition()
                    frame.countDown()
                }
            }
            frame.await()
            if (isMet) return
        }
        throw AssertionError(failure)
    }

    private companion object {
        /** The frames after which the test gives up, which take 10 seconds at 60 Hz. */
        const val MOST_FRAMES = 600
    }
}
