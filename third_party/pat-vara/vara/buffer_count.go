package vara

import (
	"strconv"
	"strings"
	"sync"
	"time"
)

// bufferCount is a thread-safe int for keeping the buffer count state.
type bufferCount struct {
	mu sync.RWMutex
	n  int
	// droidHPSDR: how much the modem took at once, the last time it took something
	took int
}

func newBufferCount() *bufferCount { return &bufferCount{} }

// reset resets the buffer count to zero.
func (m *bufferCount) reset() { m.mu.Lock(); m.n, m.took = 0, 0; m.mu.Unlock() }

func (m *bufferCount) set(n int) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if n < m.n {
		m.took = m.n - n
	}
	m.n = n
}

// room returns whether there is room for more in the modem's buffer (droidHPSDR).
//
// The modem sends what it has when its turn comes, so what isn't there by then costs a whole turn (5 s or so). Pat-Vara's own
// rule was seven times the size of the write; a message goes in writes of 125 bytes with one of 2 between them, which then
// waited until all before it had been sent and answered. Here: four times what the modem took last (two turns, and room to go
// faster), and between 1 and 8 kB (VARA's largest turn is about 4 kB). It follows the speed, so on a slow path there's
// not much that has to go out before a goodbye.
func (m *bufferCount) room() bool {
	m.mu.RLock()
	defer m.mu.RUnlock()
	most := 4 * m.took
	if most < 1024 {
		most = 1024
	} else if most > 8192 {
		most = 8192
	}
	return m.n < most
}

// get returns the current buffer count.
func (m *bufferCount) get() int {
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.n
}

// incr increments the current buffer count, retuning the new (calculated) value.
func (m *bufferCount) incr(n int) int {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.n += n
	return m.n
}

// stalled: this long without the modem taking anything is the end (droidHPSDR: 4 minutes, it was 1). On a fading path nothing may get
// through for a minute; the modem goes on trying, and ends the link itself when it's lost.
const stalled = 4 * time.Minute

func parseBuffer(s string) int {
	n, _ := strconv.Atoi(strings.TrimPrefix(s, "BUFFER "))
	return n
}
