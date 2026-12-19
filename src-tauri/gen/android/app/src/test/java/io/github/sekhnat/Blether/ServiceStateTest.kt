package io.github.sekhnat.Blether

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ServiceStateTest {
  /** Stopped before Android delivered the start: stopping it then (before startForeground)
   *  crashed Blether, so it comes to the foreground and stops at once. */
  @Test fun aStopWhileStartingStopsOnceStarted() {
    val s = ServiceState()
    assertTrue(s.start())
    assertFalse("not stopped while starting", s.stop())
    assertTrue("stops once in the foreground", s.started())
  }

  @Test fun aStopWhenRunningStopsNow() {
    val s = ServiceState()
    s.start()
    assertFalse(s.started())
    assertFalse("running: only its text changes", s.start())
    assertTrue(s.stop())
    assertTrue("started again after a stop", s.start())
  }

  @Test fun aStartAfterAStopWhileStartingKeepsIt() {
    val s = ServiceState()
    s.start()
    s.stop()
    s.start()
    assertFalse("the later start wins", s.started())
  }

  @Test fun aRefusedStartIsNotWaitedFor() {
    val s = ServiceState()
    s.start()
    s.startFailed()
    assertTrue("nothing starting: stopped now", s.stop())
  }

  /** The old service's end comes after a new start: the new one is still waited for. */
  @Test fun theEndOfAnEarlierServiceKeepsAStartAskedSince() {
    val s = ServiceState()
    s.start()
    s.started()
    s.stop()
    s.start()
    s.destroyed()
    assertFalse(s.stop())
    assertTrue(s.started())
  }

  /** Reconnect (or the phone starting) asks for a start whatever the service does: a stop that
   *  comes before Android has started it waits for the foreground too. */
  @Test fun aStopDuringAReconnectStopsOnceStarted() {
    val s = ServiceState()
    s.starting()
    assertFalse("not stopped while starting", s.stop())
    assertTrue("stops once in the foreground", s.started())
  }
}
