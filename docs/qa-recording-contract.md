# Shared QA recording and transcript artifact contract

Freight Fate keeps its own `--agent-server` (`crates/freight-fate/src/agent_server/`)
and `ff-tools` (`cargo tools agent-script`) rather than Hearken's app shell, so
live smoke sessions are driven through `freightfate --agent-server` and verified
against Hearken's shared recording artifact contract (`hearken qa verify-recording`).

## Artifact pair

Every audio QA capture produces a sibling pair with the same stem:

- `<stem>.wav` — stereo (2-channel) uncompressed PCM or 32-bit float WAV from
  the real mixer output.
- `<stem>.log` — timed UTF-8 event log with `said:` speech lines and `sound:`
  cue lines.

## Mechanical verification

Validate a capture pair with `hearken-cli`:

```bash
hearken qa verify-recording path/to/capture.wav \
  --min-rms=0.0005 \
  --min-seconds=0.25 \
  --min-spoken=1 \
  --min-channels=2
```

This checks that the WAV is non-silent stereo above the RMS and duration floor
and that the paired `.log` contains spoken output.

## Real listening and live UI testing

- Mechanical WAV/log checks do not replace listening. Audio changes must be
  judged by ear on the exported `<stem>.wav` before merge.
- Live UI, iOS, and desktop verification runs through the Devin testing
  workflow first, with recordings and screenshots attached to the PR.
