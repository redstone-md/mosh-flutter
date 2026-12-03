package app.mosh.mosh

import org.junit.Assert.assertEquals
import org.junit.Test

// What the user learns when Android refuses to start Mosh for a wake push.
class MoshWaitingServiceRefusedTest {
    @Test
    fun onlyACallThatCannotRingLeavesAMissedCall() {
        val missed = MoshWokenWindow.Reason.entries.filter { reason ->
            var shown = false
            MoshWaitingService.refused(reason) { shown = true }
            shown
        }
        assertEquals(listOf(MoshWokenWindow.Reason.CALL), missed)
    }
}
