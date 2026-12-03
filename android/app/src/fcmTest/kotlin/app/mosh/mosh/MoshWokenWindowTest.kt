package app.mosh.mosh

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

// How long a wake push keeps Mosh connected, on a controlled clock.
class MoshWokenWindowTest {
    private var now = 1_000L
    private val ends = mutableListOf<Long>()
    private val window = MoshWokenWindow({ now }, { ends += it })

    @Test
    fun aCallKeepsMoshConnectedForItsRingAndARequestForTheOpenersRepeats() {
        for ((reason, length) in listOf(MoshWokenWindow.Reason.CALL to 45_000L, MoshWokenWindow.Reason.REQUEST to 90_000L)) {
            now += 1_000_000
            window.start(reason)
            now += length - 1
            assertTrue("$reason open", window.open)
            now += 1
            assertFalse("$reason closed", window.open)
        }
        assertEquals(listOf(45_000L, 90_000L), ends)
    }

    @Test
    fun aShorterWakeLeavesALongerWindowAsItIs() {
        window.start(MoshWokenWindow.Reason.REQUEST)
        now += 10_000
        window.start(MoshWokenWindow.Reason.CALL)
        now += 79_999
        assertTrue(window.open)
        assertEquals(listOf(90_000L), ends)
    }

    @Test
    fun aLongerWakeExtendsTheWindow() {
        window.start(MoshWokenWindow.Reason.CALL)
        now += 40_000
        window.start(MoshWokenWindow.Reason.REQUEST)
        now += 89_999
        assertTrue(window.open)
        assertEquals(listOf(45_000L, 90_000L), ends)
    }
}
