# Research-only stop/hang triage (RM-614)

The reported symptom is an emulator stop while attempting Internet access.
Two preceding Logcat snapshots show running=true, stopped=null, increasing ISI
message counts and approximately 60 CPU cycles/s; no SPI event was captured
in either. These values cannot prove that WLAN activation occurred. No
post-symptom evidence was supplied.

## No rebuild needed to collect the actual stop

Keep the app in the foreground, begin recording before the key/menu
selection that reproduces the fault, and wait 10 seconds after the symptom
without closing, restarting or clearing the app. Note the exact guest menu
and screen/Toast wording. In PowerShell, from a terminal with the existing
ADB connected to the owner's Redmi:

```powershell
adb logcat -v threadtime -b main -b system -b crash C3EmuBoot:V C3EmuPerf:V C3EmuTrace:V C3EmuBus:V C3EmuStorage:V C3EmuClock:V AndroidRuntime:E libc:F DEBUG:F ActivityManager:I ActivityTaskManager:I '*:S' > rm614-stop.txt
```

Press Ctrl+C after recording. In a second terminal, check before and after:

```powershell
adb shell pidof org.retromobile.world
```

A normal native stop should log C3EmuBoot with the reason and final
C3EmuTrace/C3EmuBus; a host exception may instead log C3EmuBoot
`Native run-cycle failed`, C3EmuStorage, or AndroidRuntime/libc/DEBUG.
The existing Activity onPause path stops the realtime loop without a
dedicated lifecycle diagnostic. Therefore the absence of subsequent
C3Emu logs is not by itself proof of a guest stop. A missing process PID
is evidence that the app process is no longer running, not its cause.

Existing Kotlin reads the native stop reason before force-saving flash.
If that save throws, the normal final guest-stop log can be bypassed by
the storage/native-run-cycle error path. Preserve all relevant tags.

## Optional numeric fault progress extension

This patch does not modify the stable install branch. It shares the disabled
by-default feature `wlan-trace-research` with the separate passive observer.
It adds an optional `faultProgress` object to C3EmuTrace at the existing
diagnostic boundary (every two seconds or an ordinary final failure):

- source currentBoundary when a native machine still exists; otherwise
  lastAvailableBoundary from the last successful diagnostic, or null;
- guest PC/CPSR (null if unavailable), instruction count, WFI count and
  LCD write serial;
- most recent recorded exception tuple (instruction count, kind, PC), if
  available. This may be an earlier, handled exception, not the cause of stop.

The trace remains below the existing 3072-byte budget or omits this optional
object with an explicit marker. No raw guest memory, firmware, OS log,
register writes, IRQ injection, synthetic target response, extra guest
instructions, lifecycle behavior or storage changes are introduced.

If native code never returns to Kotlin, this same-owner-thread snapshot
cannot run and cannot prove the hung instruction. A process crash can
also bypass the final snapshot. Actual device logs and reproduction
remain necessary.

Host feature-enabled wrapper tests now 13/13, including numeric snapshot
read-only assertion and combined trace size with control-character stop
messages. The existing six feature-disabled tests must continue to pass.
