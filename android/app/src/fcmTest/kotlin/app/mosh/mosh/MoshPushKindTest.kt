package app.mosh.mosh

import org.junit.Assert.assertEquals
import org.junit.Test

// What a wake push from mosh-wake starts (mosh-wake/README.md).
class MoshPushKindTest {
    @Test
    fun aMessageRequestHostsTheAddressInsteadOfShowingANewMessage() {
        assertEquals(MoshPushKind.REQUEST, MoshPushKind.of("request"))
    }

    @Test
    fun aCallRingsAndAnythingElseStandsForAMessage() {
        assertEquals(MoshPushKind.CALL, MoshPushKind.of("call"))
        for (kind in listOf("message", null, "future-kind")) {
            assertEquals(kind, MoshPushKind.MESSAGE, MoshPushKind.of(kind))
        }
    }
}
