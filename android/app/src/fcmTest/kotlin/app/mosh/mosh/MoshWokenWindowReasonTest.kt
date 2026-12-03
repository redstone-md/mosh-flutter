package app.mosh.mosh

import org.junit.Assert.assertEquals
import org.junit.Test

// What a wake push from mosh-wake starts (mosh-wake/README.md).
class MoshWokenWindowReasonTest {
    @Test
    fun aMessageRequestHostsTheAddressForLongerThanACallRings() {
        assertEquals(MoshWokenWindow.Reason.REQUEST, MoshWokenWindow.Reason.of("request"))
        assertEquals(MoshWokenWindow.Reason.CALL, MoshWokenWindow.Reason.of("call"))
        assertEquals(90_000L, MoshWokenWindow.Reason.REQUEST.lengthMs)
        assertEquals(45_000L, MoshWokenWindow.Reason.CALL.lengthMs)
    }

    @Test
    fun anyOtherKindStandsForAMessage() {
        for (kind in listOf("message", null, "future-kind")) {
            assertEquals(kind, null, MoshWokenWindow.Reason.of(kind))
        }
    }
}
