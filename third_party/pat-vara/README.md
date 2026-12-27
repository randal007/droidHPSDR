# pat-vara: how Pat talks to a VARA modem (third-party code, three things changed)

- **From:** https://github.com/n8jja/Pat-Vara v1.2.0, copied 2026-12-27 (`vara/`, `go.mod`, `go.sum`, `LICENSE`, its README as `UPSTREAM-README.md`). MIT.
  Used by `android/native/apps/winlink/mail` (its `go.mod`: `replace`); everything else of Pat comes as it is, by its version, from its makers.
- **Changed** (marked "droidHPSDR"; `vara/buffer_count.go`, `vara/conn.go`, `vara/transport.go`):
  1. How much waits in the modem. Its rule was seven times the size of each write, and a message goes in writes of 125 and of 2 bytes, so
     every now and then nothing went into the modem until all before it had been sent and answered: most turns went out nearly empty.
     Now 1 to 8 kB, after what the modem takes at a time.
  2. 4 minutes without progress before it gives up, it was 1: the modem ends a link itself when it's lost.
  3. A call that was stopped before it began isn't made, and nobody is asked about a busy channel for it: it sent CONNECT and only then DISCONNECT.
- **To update:** copy again, make the three changes, run host test `wlmail` (it says how long the message took).
