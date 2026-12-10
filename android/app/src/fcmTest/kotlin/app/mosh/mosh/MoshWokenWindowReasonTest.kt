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

    // Regression: a connected phone dropped every push before reading its
    // kind, so one waiting without Tor never hosted its address for a request.
    @Test
    fun aRequestPushStartsMoshWhileConnectedAndACallPushDoesNot() {
        assertEquals(MoshWokenWindow.Reason.REQUEST, MoshWokenWindow.Reason.starting("request", true))
        assertEquals(null, MoshWokenWindow.Reason.starting("call", true))
        assertEquals(MoshWokenWindow.Reason.CALL, MoshWokenWindow.Reason.starting("call", false))
        assertEquals(null, MoshWokenWindow.Reason.starting("message", false))
    }

    @Test
    fun anyOtherKindStandsForAMessage() {
        for (kind in listOf("message", null, "future-kind")) {
            assertEquals(kind, null, MoshWokenWindow.Reason.of(kind))
        }
    }
}
