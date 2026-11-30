package app.mosh.mosh

import io.flutter.plugin.common.FlutterException
import io.flutter.plugin.common.MethodChannel
import io.flutter.plugin.common.StandardMethodCodec
import java.nio.ByteBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

// The wake channel's replies, encoded as Flutter's engine encodes them before
// Dart reads them back.
class MoshWakeReplyTest {
    // Regression (MOSH-154): a vault write's Unit reached the codec, which
    // threw on the main thread and crashed 0.30.0 on launch.
    @Test
    fun aSavedRegistrationOrPreviewsAnswersNull() {
        assertNull(reply(Result.success(Unit)))
    }

    @Test
    fun aLoadedRegistrationReachesDartAsStored() {
        assertEquals("sealed", reply(Result.success("sealed")))
        assertNull(reply(Result.success(null)))
    }

    @Test
    fun aStorageFailureReachesDartWithoutItsDetail() {
        val failure = assertThrows(FlutterException::class.java) {
            reply(Result.failure(IllegalStateException("Keystore key 42 invalidated")))
        }
        assertEquals("WAKE_STORAGE", failure.code)
        assertEquals("Wake storage unavailable", failure.message)
        assertNull(failure.details)
    }

    private fun reply(outcome: Result<Any?>): Any? {
        val wire = Wire()
        MoshWake.reply(wire, outcome)
        return StandardMethodCodec.INSTANCE.decodeEnvelope(wire.envelope.apply { rewind() })
    }

    private class Wire : MethodChannel.Result {
        lateinit var envelope: ByteBuffer

        override fun success(result: Any?) {
            envelope = StandardMethodCodec.INSTANCE.encodeSuccessEnvelope(result)
        }

        override fun error(errorCode: String, errorMessage: String?, errorDetails: Any?) {
            envelope = StandardMethodCodec.INSTANCE.encodeErrorEnvelope(errorCode, errorMessage, errorDetails)
        }

        override fun notImplemented() = error("notImplemented", null, null)
    }
}
