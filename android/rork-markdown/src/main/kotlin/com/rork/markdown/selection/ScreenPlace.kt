package com.rork.markdown.selection

import android.graphics.Matrix
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.view.View

/** Returns the place in this view of a place on the screen, also in a view that the app scales. */
internal fun View.placeFromScreen(x: Float, y: Float): PointF {
    val toView = Matrix().also(::transformMatrixToGlobal)
    toView.invert(toView)
    return toView.map(x, y)
}

/** Returns the place in the window of a place in this view, also in a view that the app scales. */
internal fun View.placeInWindow(x: Float, y: Float): PointF {
    val place = Matrix().also(::transformMatrixToGlobal).map(x, y)
    val window = IntArray(2).also(rootView::getLocationOnScreen)
    place.offset(-window[0].toFloat(), -window[1].toFloat())
    return place
}

/**
 * Returns how much larger the screen shows a distance in this view, across and down, or `null` when
 * the view is turned or mirrored.
 */
internal fun View.scale(): PointF? {
    val values = FloatArray(9).also(Matrix().also(::transformMatrixToGlobal)::getValues)
    val isTurned = values[Matrix.MSKEW_X] != 0f || values[Matrix.MSKEW_Y] != 0f
    val scale = PointF(values[Matrix.MSCALE_X], values[Matrix.MSCALE_Y])
    return scale.takeIf { !isTurned && it.x > 0 && it.y > 0 }
}

/** Returns where the screen shows a frame of this view, also in a view that the app scales. */
internal fun View.frameOnScreen(frame: Rect): Rect {
    val shown = RectF(frame)
    Matrix().also(::transformMatrixToGlobal).mapRect(shown)
    return Rect().also(shown::roundOut)
}

private fun Matrix.map(x: Float, y: Float): PointF {
    val place = floatArrayOf(x, y).also(::mapPoints)
    return PointF(place[0], place[1])
}
