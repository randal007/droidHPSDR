"""Host test "sound": the phone's jitter buffer for remote sound on a made-up network (sound_test.c,
built by run.sh as soundtest): an hour of listening in simulated time, good link and bad."""
import subprocess, sys
r = subprocess.run(['./soundtest'], cwd=sys.argv[1])
sys.exit(r.returncode)
