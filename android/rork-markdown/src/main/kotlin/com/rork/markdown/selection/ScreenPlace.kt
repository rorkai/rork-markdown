package com.rork.markdown.selection

import android.graphics.Matrix
import android.graphics.PointF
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

private fun Matrix.map(x: Float, y: Float): PointF {
    val place = floatArrayOf(x, y).also(::mapPoints)
    return PointF(place[0], place[1])
}
