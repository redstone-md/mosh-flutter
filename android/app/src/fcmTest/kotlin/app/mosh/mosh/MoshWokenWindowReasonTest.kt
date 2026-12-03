package app.mosh.mosh

import org.junit.Assert.assertEquals
import org.junit.Test

// What a wake push from mosh-wake starts (mosh-wake/README.md).
class MoshWokenWindowReasonTest {
    @Test
    fun aCallOrAMessageRequestStartsMoshByThePushKind() {
        assertEquals(MoshWokenWindow.Reason.CALL, MoshWokenWindow.Reason.of("call"))
        assertEquals(MoshWokenWindow.Reason.REQUEST, MoshWokenWindow.Reason.of("request"))
    }

    @Test
    fun anyOtherKindStandsForAMessage() {
        for (kind in listOf("message", null, "future-kind")) {
            assertEquals(kind, null, MoshWokenWindow.Reason.of(kind))
        }
    }
}
