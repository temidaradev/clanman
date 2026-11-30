# kotlinx.serialization keeps its generated serializers via the bundled consumer rules.
# Termux terminal-emulator loads libtermux via JNI.
-keep class com.termux.terminal.JNI { *; }
