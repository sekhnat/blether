package io.github.sekhnat.Blether

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class NoticeKeysTest {
  @Test fun aKeyNamesItsConnection() {
    assertEquals("b", NoticeKeys.profile("5@b"))
    assertEquals("the profile may hold the separator", "we@ird/id", NoticeKeys.profile("7@we@ird/id"))
    assertNull("0.25.9's app-wide ids name none", NoticeKeys.profile("5"))
  }

  /** A sync clears its own connection's notifications that are not unread (those of an
   *  earlier run too), and those of an earlier version, but not another connection's. */
  @Test fun aSyncClearsOnlyItsOwnConnectionsRead() {
    val keep = setOf("5@a")
    assertFalse("still unread", NoticeKeys.clearedBySync("5@a", "a", keep))
    assertTrue("read", NoticeKeys.clearedBySync("6@a", "a", keep))
    assertFalse("another connection's", NoticeKeys.clearedBySync("6@b", "a", keep))
    assertTrue("same WeeChat id, cleared by its own connection's sync", NoticeKeys.clearedBySync("5@b", "b", setOf("6@b")))
    assertTrue("an earlier version's", NoticeKeys.clearedBySync("5", "a", keep))
  }
}
