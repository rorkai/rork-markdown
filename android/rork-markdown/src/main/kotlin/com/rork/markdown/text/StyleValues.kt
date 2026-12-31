package com.rork.markdown.text

import com.rork.markdown.MarkdownSide
import java.util.Collections
import java.util.TreeMap
import kotlin.math.min
import kotlin.reflect.KProperty

/**
 * The values that an app set for one part of a style, by the names of their properties.
 *
 * Apps often compute a number, and the result can be negative, infinite or not a number. Every
 * number is therefore made one that the core can use when the app sets it. Two styles that look the
 * same are then also equal.
 */
internal class StyleValues {
    private val values = TreeMap<String, Any>()

    val isEmpty: Boolean
        get() = values.isEmpty()

    /** Takes over everything that another part has. */
    fun set(other: StyleValues) {
        values.clear()
        values += other.values
    }

    override fun equals(other: Any?): Boolean = other is StyleValues && other.values == values

    override fun hashCode(): Int = values.hashCode()

    override fun toString(): String = values.toString()

    /** A property that can be left out, for which it is `null`. */
    class Property<T : Any>(private val part: StyleValues, private val limit: (T) -> T?) {
        @Suppress("UNCHECKED_CAST")
        operator fun getValue(owner: Any?, property: KProperty<*>): T? =
            part.values[property.name] as T?

        operator fun setValue(owner: Any?, property: KProperty<*>, value: T?) {
            val limited = value?.let(limit)
            if (limited == null) {
                part.values -= property.name
            } else {
                part.values[property.name] = limited
            }
        }
    }

    /** Returns a property for a size of text, which nothing below or at zero can be. */
    fun size(): Property<Float> =
        Property(this) { size -> if (size > 0) min(size, LONGEST) else null }

    /** Returns a property for a distance, which is zero for all that is no distance. */
    fun distance(): Property<Float> =
        Property(this) { distance -> if (distance > 0) min(distance, LONGEST) else 0f }

    /** Returns a property for the weight of a font. */
    fun weight(): Property<Int> = Property(this) { it.coerceIn(1, 1000) }

    /** Returns a property for some sides, in a copy that neither Kotlin nor Java can change. */
    fun sides(): Property<Set<MarkdownSide>> =
        Property(this) { Collections.unmodifiableSet(it.toSet()) }

    /** Returns a property that takes every value. */
    fun <T : Any> any(): Property<T> = Property(this) { it }

    private companion object {
        /**
         * The longest distance and the largest text.
         *
         * The heights of a document add up many distances, and all of them stay finite with this
         * one.
         */
        const val LONGEST = 1_000_000f
    }
}
