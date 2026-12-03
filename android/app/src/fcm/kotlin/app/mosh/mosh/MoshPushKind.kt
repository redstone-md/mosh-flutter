package app.mosh.mosh

/** What a wake push stands for (mosh-wake/README.md). An unknown kind stands
 * for a message, so no push ends without a notice. */
internal enum class MoshPushKind {
    CALL, REQUEST, MESSAGE;

    companion object {
        fun of(kind: String?): MoshPushKind = when (kind) {
            "call" -> CALL
            "request" -> REQUEST
            else -> MESSAGE
        }
    }
}
