package com.rork.markdown

/**
 * Marks what only the artifacts of this library share, such as the one for Jetpack Compose.
 *
 * It can change or go in every version, so an app does not use it. Code that does so without
 * opting in fails to compile.
 *
 * @suppress
 */
@RequiresOptIn(
    message = "Only the artifacts of this library use this. It can change or go in every version.",
    level = RequiresOptIn.Level.ERROR,
)
@Retention(AnnotationRetention.BINARY)
@Target(AnnotationTarget.CLASS, AnnotationTarget.FUNCTION, AnnotationTarget.PROPERTY)
public annotation class InternalMarkdownApi
