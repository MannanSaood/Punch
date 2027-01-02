package io.github.mannansaood.punch

import android.content.Context
import android.content.Intent

/** This version cannot read notifications. See "Two versions for phones" in the contract. */
@Suppress("UNUSED_PARAMETER")
object Mirror {
  fun isNeeded(context: Context) = false
  fun isAllowed(context: Context) = false
  fun set(context: Context, on: Boolean) {}
  fun stayAwake(context: Context, millis: Long) {}
  fun settings(context: Context): Intent =
    throw IllegalStateException("this version of Punch cannot read notifications")
}
